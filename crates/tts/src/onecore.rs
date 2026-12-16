//! Windows: OneCore voices (WinRT `SpeechSynthesizer`) and SAPI 5 voices
//! synthesized on a dedicated background thread into `nanatype-audio` (`Bus::Speech`)
//! and played sequentially through one unified `Timed` word-boundary queue.
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, unbounded};
use nanatype_audio::{AudioHandle, Bus, Pcm, Voice as AudioVoice};
use windows::Media::Core::SpeechCue;
use windows::Media::SpeechSynthesis::{SpeechSynthesizer, VoiceInformation};
use windows::Storage::Streams::DataReader;
use windows::core::{HSTRING, Interface};

use crate::sapi::Sapi;
use crate::timed::{Clip, Timed, Word};
use crate::{Engine, Event, Utterance, Voice, merge_voices, utf16_range};

/// What a OneCore voice id starts with, to tell it from a SAPI token.
const PREFIX: &str = "onecore:";
/// Longest line read, in seconds of sound.
const MAX_SECONDS: u32 = 600;
/// Long timeout when only synthesis is in flight (`wake` delivers results immediately).
const SYNTH_WAIT: Duration = Duration::from_secs(10);

enum SynthReq {
    Speak { epoch: u64, utterance: Utterance },
    Voices(Sender<Vec<Voice>>),
}

enum SynthRes {
    Ready {
        epoch: u64,
        id: u64,
        pcm: Pcm,
        gain: f32,
        words: Vec<Word>,
    },
    Failed {
        epoch: u64,
        id: u64,
        message: String,
    },
}

/// Unified Windows TTS engine: synthesis runs on `nanatype-tts-synth`, playback
/// and word-boundary scheduling run through one `Timed` queue + `AudioHandle`.
pub(crate) struct System {
    audio: Option<AudioHandle>,
    timed: Timed,
    failed: Vec<(u64, String)>,
    in_flight: usize,
    generation: Arc<AtomicU64>,
    synth_tx: Sender<SynthReq>,
    res_rx: Receiver<SynthRes>,
}

impl System {
    pub fn new(audio: Option<AudioHandle>, wake: Sender<()>) -> Option<Self> {
        let (synth_tx, synth_rx) = unbounded();
        let (res_tx, res_rx) = unbounded();
        let generation = Arc::new(AtomicU64::new(0));
        let (init_tx, init_rx) = crossbeam_channel::bounded::<bool>(1);
        let worker_gen = Arc::clone(&generation);

        std::thread::Builder::new()
            .name("nanatype-tts-synth".into())
            .spawn(move || {
                let _com = nanatype_platform::com::ComGuard::init_mta().ok();
                let sapi = Sapi::new();
                let onecore = OneCore::new();
                let ok = sapi.is_some() || onecore.is_some();
                let _ = init_tx.send(ok);
                if !ok {
                    return;
                }
                run_synth_worker(synth_rx, res_tx, wake, worker_gen, sapi, onecore);
            })
            .ok()?;

        if !init_rx.recv().unwrap_or(false) {
            return None;
        }

        Some(Self {
            audio,
            timed: Timed::default(),
            failed: Vec::new(),
            in_flight: 0,
            generation,
            synth_tx,
            res_rx,
        })
    }

    fn drain_synth_results(&mut self) {
        let cur_gen = self.generation.load(Ordering::Acquire);
        while let Ok(res) = self.res_rx.try_recv() {
            match res {
                SynthRes::Ready {
                    epoch,
                    id,
                    pcm,
                    gain,
                    words,
                } => {
                    if epoch != cur_gen {
                        continue;
                    }
                    self.in_flight = self.in_flight.saturating_sub(1);
                    let sound: nanatype_audio::SoundId = format!("tts:{id}").into();
                    let length = length(&pcm);
                    if let Some(audio) = &self.audio {
                        audio.load(sound.clone(), Arc::new(pcm));
                    }
                    self.timed.push(Clip {
                        id,
                        sound,
                        gain,
                        length,
                        words,
                    });
                }
                SynthRes::Failed { epoch, id, message } => {
                    if epoch != cur_gen {
                        continue;
                    }
                    self.in_flight = self.in_flight.saturating_sub(1);
                    self.failed.push((id, message));
                }
            }
        }
    }
}

fn run_synth_worker(
    rx: Receiver<SynthReq>,
    res_tx: Sender<SynthRes>,
    wake: Sender<()>,
    generation: Arc<AtomicU64>,
    sapi: Option<Sapi>,
    mut onecore: Option<OneCore>,
) {
    while let Ok(req) = rx.recv() {
        match req {
            SynthReq::Voices(reply) => {
                let onecore_voices = onecore.as_ref().map(OneCore::voices).unwrap_or_default();
                let sapi_voices = sapi.as_ref().map(Sapi::voices).unwrap_or_default();
                let _ = reply.send(merge_voices(onecore_voices, sapi_voices));
            }
            SynthReq::Speak { epoch, utterance } => {
                if epoch != generation.load(Ordering::Acquire) {
                    continue;
                }
                let id = utterance.id;
                let gain = utterance.volume;
                let wants_onecore = utterance
                    .voice
                    .as_deref()
                    .is_some_and(|v| v.starts_with(PREFIX));

                let synth = match (wants_onecore, onecore.as_mut(), sapi.as_ref()) {
                    (true, Some(one), _) => one.synthesize(&utterance),
                    (false, _, Some(sp)) => sp.synthesize(&utterance).map(|s| (s.pcm, s.words)),
                    (true, None, Some(sp)) => sp
                        .synthesize(&Utterance {
                            voice: None,
                            ..utterance
                        })
                        .map(|s| (s.pcm, s.words)),
                    (false, Some(one), None) => one.synthesize(&Utterance {
                        voice: None,
                        ..utterance
                    }),
                    (_, None, None) => Err("No TTS synthesizer available".into()),
                };

                if epoch != generation.load(Ordering::Acquire) {
                    continue;
                }
                let msg = match synth {
                    Ok((pcm, words)) => SynthRes::Ready {
                        epoch,
                        id,
                        pcm,
                        gain,
                        words,
                    },
                    Err(message) => SynthRes::Failed { epoch, id, message },
                };
                if res_tx.send(msg).is_ok() {
                    let _ = wake.try_send(());
                }
            }
        }
    }
}

impl Engine for System {
    fn speak(&mut self, u: Utterance) {
        let epoch = self.generation.load(Ordering::Acquire);
        let id = u.id;
        if self
            .synth_tx
            .send(SynthReq::Speak {
                epoch,
                utterance: u,
            })
            .is_ok()
        {
            self.in_flight += 1;
        } else {
            self.failed
                .push((id, "TTS synthesis worker unavailable".into()));
        }
    }

    fn stop(&mut self) {
        self.generation.fetch_add(1, Ordering::AcqRel);
        self.in_flight = 0;
        self.failed.clear();
        while self.res_rx.try_recv().is_ok() {}
        let audio = self.audio.as_ref();
        self.timed.stop(&mut |clip| {
            if let Some(audio) = audio {
                audio.silence(clip.sound.clone());
            }
        });
    }

    fn voices(&mut self) -> Vec<Voice> {
        let (tx, rx) = crossbeam_channel::bounded(1);
        if self.synth_tx.send(SynthReq::Voices(tx)).is_err() {
            return Vec::new();
        }
        rx.recv_timeout(Duration::from_secs(2)).unwrap_or_default()
    }

    fn poll(&mut self, out: &mut dyn FnMut(Event)) {
        self.drain_synth_results();
        for (id, message) in self.failed.drain(..) {
            out(Event::Error { id, message });
            out(Event::Finished(id));
        }
        let audio = self.audio.as_ref();
        self.timed.poll(
            Instant::now(),
            &mut |clip| {
                if let Some(audio) = audio {
                    audio.play(AudioVoice {
                        sound: clip.sound.clone(),
                        bus: Bus::Speech,
                        gain: clip.gain,
                        pitch: 1.0,
                    });
                }
            },
            &mut |clip| {
                if let Some(audio) = audio {
                    audio.unload(clip.sound.clone());
                }
            },
            out,
        );
    }

    fn busy(&self) -> bool {
        self.timed.busy() || self.in_flight > 0 || !self.failed.is_empty()
    }

    fn next_poll(&self, now: Instant) -> Option<Duration> {
        if !self.failed.is_empty() {
            return Some(Duration::ZERO);
        }
        if let Some(at) = self.timed.next_deadline() {
            return Some(at.saturating_duration_since(now));
        }
        (self.in_flight > 0).then_some(SYNTH_WAIT)
    }
}

impl Drop for System {
    fn drop(&mut self) {
        self.stop();
    }
}

struct OneCore {
    synth: SpeechSynthesizer,
}

impl OneCore {
    fn new() -> Option<Self> {
        let synth = SpeechSynthesizer::new()
            .and_then(|s| {
                s.Options()?.SetIncludeWordBoundaryMetadata(true)?;
                Ok(s)
            })
            .ok()?;
        Some(Self { synth })
    }

    fn installed() -> Vec<VoiceInformation> {
        SpeechSynthesizer::AllVoices()
            .map(|all| all.into_iter().collect())
            .unwrap_or_default()
    }

    fn voices(&self) -> Vec<Voice> {
        Self::installed()
            .into_iter()
            .filter_map(|v| {
                Some(Voice {
                    id: format!("{PREFIX}{}", v.Id().ok()?),
                    name: v.DisplayName().ok()?.to_string(),
                    language: v.Language().map(|l| l.to_string()).unwrap_or_default(),
                })
            })
            .collect()
    }

    fn synthesize(&mut self, u: &Utterance) -> Result<(Pcm, Vec<Word>), String> {
        self.synthesize_winrt(u).map_err(|e| e.to_string())
    }

    fn synthesize_winrt(&mut self, u: &Utterance) -> windows::core::Result<(Pcm, Vec<Word>)> {
        let wanted = u.voice.as_deref().and_then(|v| v.strip_prefix(PREFIX));
        let voice = match wanted {
            Some(id) => Self::installed()
                .into_iter()
                .find(|v| v.Id().is_ok_and(|i| i == id)),
            None => None,
        };
        // An unknown voice falls back to the default one.
        let voice = match voice {
            Some(v) => v,
            None => SpeechSynthesizer::DefaultVoice()?,
        };
        self.synth.SetVoice(&voice)?;
        let options = self.synth.Options()?;
        // OneCore's 1.0 is the voice's own pace, as ours is.
        options.SetSpeakingRate(f64::from(u.rate))?;
        options.SetAudioVolume(1.0)?;
        let stream = self
            .synth
            .SynthesizeTextToStreamAsync(&HSTRING::from(u.text.as_str()))?
            .join()?;
        let words = words(&stream, &u.text);
        let size = stream.Size()? as u32;
        let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0)?)?;
        reader.LoadAsync(size)?.join()?;
        let mut bytes = vec![0u8; size as usize];
        reader.ReadBytes(&mut bytes)?;
        let pcm = nanatype_audio::decode_up_to(bytes, Some("wav"), MAX_SECONDS)
            .map_err(|_| windows::core::Error::from(windows::Win32::Foundation::E_FAIL))?;
        Ok((pcm, words))
    }
}

/// How long `pcm` plays.
fn length(pcm: &Pcm) -> Duration {
    Duration::from_secs_f64(pcm.frames() as f64 / f64::from(pcm.rate.max(1)))
}

/// The word boundaries of a synthesized stream, as byte ranges of `text`.
fn words(stream: &windows::Media::SpeechSynthesis::SpeechSynthesisStream, text: &str) -> Vec<Word> {
    let mut out = Vec::new();
    let Ok(tracks) = stream.TimedMetadataTracks() else {
        return out;
    };
    for track in tracks {
        if !track.Id().is_ok_and(|id| id == "SpeechWord") {
            continue;
        }
        let Ok(cues) = track.Cues() else {
            continue;
        };
        for cue in cues {
            let Ok(cue) = cue.cast::<SpeechCue>() else {
                continue;
            };
            let (Ok(at), Ok(start), Ok(end)) = (
                cue.StartTime(),
                cue.StartPositionInInput().and_then(|p| p.Value()),
                cue.EndPositionInInput().and_then(|p| p.Value()),
            ) else {
                continue;
            };
            // Positions count UTF-16 units; the end is the word's last one.
            let (start, len) = utf16_range(
                text,
                start.max(0) as usize,
                (end - start + 1).max(0) as usize,
            );
            out.push(Word {
                at: Duration::from_nanos(at.Duration.max(0) as u64 * 100),
                start,
                len,
            });
        }
    }
    out.sort_by_key(|w| w.at);
    out
}
