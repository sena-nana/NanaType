//! SAPI 5 (`ISpVoice`) synthesized synchronously into an `ISpMemoryStream` on the
//! TTS synthesis thread, producing `Pcm` and word-boundary timestamps for the unified
//! `Bus::Speech` audio queue.
use std::ffi::c_void;
use std::time::Duration;

use nanatype_audio::Pcm;
use windows::Win32::Globalization::LCIDToLocaleName;
use windows::Win32::Media::Audio::WAVEFORMATEX;
use windows::Win32::Media::Speech::{
    IEnumSpObjectTokens, ISpObjectToken, ISpObjectTokenCategory, ISpStreamFormat, ISpVoice,
    SPCAT_VOICES, SPEI_END_INPUT_STREAM, SPEI_START_INPUT_STREAM, SPEI_WORD_BOUNDARY, SPEVENT,
    SPF_IS_NOT_XML, SpMemoryStream, SpObjectTokenCategory, SpVoice,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, CoCreateInstance, CoTaskMemFree, STATFLAG_NONAME, STATSTG, STREAM_SEEK_SET,
};
use windows::core::{GUID, PCWSTR, PWSTR, w};

use crate::timed::Word;
use crate::{Utterance, Voice, utf16_range};

const WAVE_FORMAT_PCM_TAG: u16 = 1;
const WAVE_FORMAT_IEEE_FLOAT_TAG: u16 = 3;
const WAVE_FORMAT_EXTENSIBLE_TAG: u16 = 0xFFFE;
const MAX_SECONDS: u32 = 600;

/// `SPFEI(id)` (`SPFEI_FLAGCHECK` bits 30 and 33) for word-boundary, stream-start, and stream-end events.
const INTEREST: u64 = (1 << SPEI_START_INPUT_STREAM.0)
    | (1 << SPEI_END_INPUT_STREAM.0)
    | (1 << SPEI_WORD_BOUNDARY.0)
    | (1 << 30)
    | (1 << 33);

pub(crate) struct SynthesizedSapi {
    pub pcm: Pcm,
    pub words: Vec<Word>,
}

pub(crate) struct Sapi {
    voice: ISpVoice,
}

impl Sapi {
    pub fn new() -> Option<Self> {
        let voice = unsafe {
            CoCreateInstance::<_, ISpVoice>(&SpVoice, None, CLSCTX_ALL)
                .and_then(|v| v.SetInterest(INTEREST, INTEREST).map(|()| v))
        }
        .ok()?;
        Some(Self { voice })
    }

    pub fn voices(&self) -> Vec<Voice> {
        let mut voices: Vec<Voice> = tokens()
            .iter()
            .filter_map(|t| {
                let id = token_id(t)?;
                let name = unsafe { t.GetStringValue(PCWSTR::null()).ok().map(|p| take(p)) }
                    .unwrap_or_else(|| id.rsplit('\\').next().unwrap_or_default().to_owned());
                Some(Voice {
                    id,
                    name,
                    language: language(t),
                })
            })
            .collect();
        voices.sort_by(|a, b| (&a.language, &a.name).cmp(&(&b.language, &b.name)));
        voices
    }

    /// Synthesize `u` synchronously to an in-memory `SpMemoryStream`, collecting
    /// `SPEI_WORD_BOUNDARY` timestamps and decoded `Pcm`.
    pub fn synthesize(&self, u: &Utterance) -> Result<SynthesizedSapi, String> {
        unsafe {
            let token = u.voice.as_deref().and_then(|id| {
                tokens()
                    .into_iter()
                    .find(|t| token_id(t).as_deref() == Some(id))
            });
            // An unknown voice falls back to the default one.
            let _ = self.voice.SetVoice(token.as_ref());
            let _ = self.voice.SetRate(sapi_rate(u.rate));
            let _ = self.voice.SetVolume(100);

            let stream: ISpStreamFormat = CoCreateInstance(&SpMemoryStream, None, CLSCTX_ALL)
                .map_err(|e| format!("SAPI SpMemoryStream failed: {e}"))?;

            // Drain any stale queued events before synthesizing.
            drain_events(&self.voice, &u.text, 1);

            self.voice
                .SetOutput(&stream, true)
                .map_err(|e| format!("SAPI SetOutput failed: {e}"))?;

            let text = wide(&u.text);
            let speak_res = self
                .voice
                .Speak(PCWSTR(text.as_ptr()), SPF_IS_NOT_XML.0 as u32, None);

            // Detach the memory stream from ISpVoice even if Speak failed.
            let _ = self.voice.SetOutput(None::<&windows::core::IUnknown>, true);
            speak_res.map_err(|e| format!("SAPI Speak failed: {e}"))?;

            let fmt_ptr = {
                let mut fmt_id = GUID::zeroed();
                stream
                    .GetFormat(&mut fmt_id as *mut GUID as *const GUID)
                    .map_err(|e| format!("SAPI GetFormat failed: {e}"))?
            };
            if fmt_ptr.is_null() {
                return Err("SAPI GetFormat returned null WAVEFORMATEX".into());
            }
            let wfx = *fmt_ptr;
            // Read WAVEFORMATEXTENSIBLE::SubFormat (at offset 24) before freeing if extensible.
            let subformat_tag = if wfx.wFormatTag == WAVE_FORMAT_EXTENSIBLE_TAG && wfx.cbSize >= 22
            {
                let base = fmt_ptr as *const u8;
                let data1 = std::ptr::read_unaligned(base.add(24) as *const u32);
                (data1 & 0xFFFF) as u16
            } else {
                wfx.wFormatTag
            };
            CoTaskMemFree(Some(fmt_ptr as *const c_void));

            let avg_bytes_per_sec = wfx.nAvgBytesPerSec.max(
                wfx.nSamplesPerSec
                    .saturating_mul(u32::from(wfx.nBlockAlign.max(1))),
            );
            let words = drain_events(&self.voice, &u.text, avg_bytes_per_sec);

            let raw = read_stream_all(&stream)?;
            let pcm = pcm_from_wave(&wfx, subformat_tag, &raw)?;
            Ok(SynthesizedSapi { pcm, words })
        }
    }
}

unsafe fn drain_events(voice: &ISpVoice, text: &str, avg_bytes_per_sec: u32) -> Vec<Word> {
    let mut words = Vec::new();
    let rate_bytes = f64::from(avg_bytes_per_sec.max(1));
    loop {
        let mut event = SPEVENT::default();
        let mut fetched = 0u32;
        if unsafe { voice.GetEvents(1, &mut event, &mut fetched) }.is_err() || fetched == 0 {
            break;
        }
        let kind = event._bitfield & 0xffff;
        if kind == SPEI_WORD_BOUNDARY.0 {
            let (start, len) = utf16_range(text, event.lParam.0 as usize, event.wParam.0);
            let secs = (event.ullAudioStreamOffset as f64) / rate_bytes;
            if secs.is_finite() && secs >= 0.0 {
                words.push(Word {
                    at: Duration::from_secs_f64(secs),
                    start,
                    len,
                });
            }
        }
    }
    words.sort_by_key(|w| w.at);
    words
}

unsafe fn read_stream_all(stream: &ISpStreamFormat) -> Result<Vec<u8>, String> {
    unsafe {
        stream
            .Seek(0, STREAM_SEEK_SET, None)
            .map_err(|e| format!("SAPI stream Seek failed: {e}"))?;
        let mut stat = STATSTG::default();
        let hinted = stream
            .Stat(&mut stat, STATFLAG_NONAME)
            .ok()
            .and_then(|()| usize::try_from(stat.cbSize).ok())
            .unwrap_or(0);
        let mut out = Vec::with_capacity(hinted.min(64 * 1024 * 1024));
        let mut buf = [0u8; 16 * 1024];
        loop {
            let mut read = 0u32;
            let hr = stream.Read(
                buf.as_mut_ptr() as *mut c_void,
                buf.len() as u32,
                Some(&mut read),
            );
            if hr.is_err() {
                return Err(format!("SAPI stream Read failed: {hr:?}"));
            }
            if read == 0 {
                break;
            }
            out.extend_from_slice(&buf[..read as usize]);
        }
        Ok(out)
    }
}

fn pcm_from_wave(wfx: &WAVEFORMATEX, format_tag: u16, bytes: &[u8]) -> Result<Pcm, String> {
    let rate = wfx.nSamplesPerSec.max(1);
    let src_channels = usize::from(wfx.nChannels.max(1));
    let bits = wfx.wBitsPerSample;
    let block = usize::from(wfx.nBlockAlign.max(1));
    let max_frames = (rate as usize).saturating_mul(MAX_SECONDS as usize);
    let frame_count = (bytes.len() / block).min(max_frames);
    let out_channels: u16 = if src_channels == 1 { 1 } else { 2 };
    let mut samples = Vec::with_capacity(frame_count * usize::from(out_channels));

    let bytes_per_sample = usize::from(bits / 8).max(1);
    for frame in 0..frame_count {
        let base = frame * block;
        for ch in 0..usize::from(out_channels) {
            let offset = base + ch * bytes_per_sample;
            let sample = match (format_tag, bits) {
                (WAVE_FORMAT_PCM_TAG, 16) => {
                    let s = i16::from_le_bytes([bytes[offset], bytes[offset + 1]]);
                    f32::from(s) / 32768.0
                }
                (WAVE_FORMAT_PCM_TAG, 8) => (f32::from(bytes[offset]) - 128.0) / 128.0,
                (WAVE_FORMAT_PCM_TAG, 24) => {
                    let b0 = i32::from(bytes[offset]);
                    let b1 = i32::from(bytes[offset + 1]) << 8;
                    let b2 = i32::from(bytes[offset + 2] as i8) << 16;
                    ((b0 | b1 | b2) as f32) / 8_388_608.0
                }
                (WAVE_FORMAT_PCM_TAG, 32) => {
                    let s = i32::from_le_bytes([
                        bytes[offset],
                        bytes[offset + 1],
                        bytes[offset + 2],
                        bytes[offset + 3],
                    ]);
                    (s as f32) / 2_147_483_648.0
                }
                (WAVE_FORMAT_IEEE_FLOAT_TAG, 32) => f32::from_le_bytes([
                    bytes[offset],
                    bytes[offset + 1],
                    bytes[offset + 2],
                    bytes[offset + 3],
                ]),
                _ => {
                    return Err(format!(
                        "Unsupported SAPI WAVE format tag={format_tag} bits={bits}"
                    ));
                }
            };
            samples.push(sample);
        }
    }

    Ok(Pcm {
        rate,
        channels: out_channels,
        samples,
    })
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// A string SAPI allocated, freed after reading.
unsafe fn take(p: PWSTR) -> String {
    let s = unsafe { p.to_string() }.unwrap_or_default();
    unsafe { CoTaskMemFree(Some(p.0 as *const _)) };
    s
}

fn tokens() -> Vec<ISpObjectToken> {
    unsafe {
        let Ok(category) =
            CoCreateInstance::<_, ISpObjectTokenCategory>(&SpObjectTokenCategory, None, CLSCTX_ALL)
        else {
            return Vec::new();
        };
        if category.SetId(SPCAT_VOICES, false).is_err() {
            return Vec::new();
        }
        let Ok(list): windows::core::Result<IEnumSpObjectTokens> =
            category.EnumTokens(PCWSTR::null(), PCWSTR::null())
        else {
            return Vec::new();
        };
        let mut count = 0u32;
        if list.GetCount(&mut count).is_err() {
            return Vec::new();
        }
        (0..count).filter_map(|i| list.Item(i).ok()).collect()
    }
}

fn token_id(token: &ISpObjectToken) -> Option<String> {
    unsafe { token.GetId().ok().map(|p| take(p)) }
}

/// The first LCID of the token's `Language` attribute ("409;9") as a tag.
fn language(token: &ISpObjectToken) -> String {
    unsafe {
        let Ok(attributes) = token.OpenKey(w!("Attributes")) else {
            return String::new();
        };
        let Ok(value) = attributes.GetStringValue(w!("Language")) else {
            return String::new();
        };
        let value = take(value);
        let Some(lcid) = value
            .split(';')
            .next()
            .and_then(|v| u32::from_str_radix(v.trim(), 16).ok())
        else {
            return String::new();
        };
        let mut name = [0u16; 85];
        let n = LCIDToLocaleName(lcid, Some(&mut name), 0);
        if n <= 1 {
            return String::new();
        }
        String::from_utf16_lossy(&name[..n as usize - 1])
    }
}

/// A multiple of the normal pace as SAPI's -10..10, where 10 is three times as fast.
fn sapi_rate(rate: f32) -> i32 {
    (10.0 * rate.max(0.01).ln() / 3f32.ln())
        .round()
        .clamp(-10.0, 10.0) as i32
}

#[cfg(test)]
mod tests {
    use super::*;
    use nanatype_platform::com::ComGuard;

    #[test]
    fn sapi_memory_stream_synthesizes_pcm_and_word_boundaries() {
        let _com = ComGuard::init_mta().ok();
        let Some(sapi) = Sapi::new() else {
            return;
        };
        let voices = sapi.voices();
        if voices.is_empty() {
            return;
        }
        let u = Utterance {
            id: 1,
            text: "Hello from NanaType speech test.".into(),
            voice: voices.first().map(|v| v.id.clone()),
            rate: 1.0,
            volume: 0.8,
        };
        let res = sapi
            .synthesize(&u)
            .expect("SAPI ISpMemoryStream synthesize");
        assert!(res.pcm.frames() > 0, "expected non-empty SAPI PCM");
        assert!(
            !res.words.is_empty(),
            "expected SPEI_WORD_BOUNDARY events from ISpMemoryStream"
        );
    }
}
