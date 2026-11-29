use crate::{Error, Result};
use crossbeam_channel::{Receiver, Sender, bounded};
use std::ptr;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::thread::{self, JoinHandle};
use std::time::Instant;
use windows::Win32::Devices::Properties::{DEVPKEY_Device_DeviceDesc, DEVPKEY_Device_FriendlyName};
use windows::Win32::Foundation::{
    CloseHandle, HANDLE, PROPERTYKEY, RPC_E_CHANGED_MODE, WAIT_FAILED, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows::Win32::Media::Audio::{
    AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_S_BUFFER_EMPTY, AUDCLNT_SHAREMODE_SHARED,
    AUDCLNT_STREAMFLAGS_EVENTCALLBACK, DEVICE_STATE_ACTIVE, IAudioCaptureClient, IAudioClient,
    IMMDevice, IMMDeviceCollection, IMMDeviceEnumerator, MMDeviceEnumerator, WAVE_FORMAT_PCM,
    WAVEFORMATEX, WAVEFORMATEXTENSIBLE, eCapture, eConsole,
};
use windows::Win32::Media::KernelStreaming::{KSDATAFORMAT_SUBTYPE_PCM, WAVE_FORMAT_EXTENSIBLE};
use windows::Win32::Media::Multimedia::{KSDATAFORMAT_SUBTYPE_IEEE_FLOAT, WAVE_FORMAT_IEEE_FLOAT};
use windows::Win32::System::Com::StructuredStorage::{PROPVARIANT, PropVariantClear};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
    CoUninitialize, STGM_READ,
};
use windows::Win32::System::Threading::{CreateEventW, SetEvent, WaitForMultipleObjects};
use windows::Win32::System::Variant::VT_LPWSTR;
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
use windows::core::GUID;

pub type Samples = (Vec<f32>, Instant);

const MAX_STRING_LEN: usize = 32_768;
const MAX_PACKET_SAMPLES: usize = 192_000;
const WAIT_POLL_MS: u32 = 100;

#[derive(Clone, Copy)]
struct SendHandle(HANDLE);

// SAFETY: Win32 Event HANDLEs are thread-safe kernel synchronization objects.
unsafe impl Send for SendHandle {}

struct HandleGuard(HANDLE);

impl Drop for HandleGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() && !self.0.0.is_null() {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

struct ComGuard {
    should_uninit: bool,
}

impl ComGuard {
    fn init_mta() -> std::result::Result<Self, String> {
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if hr.is_ok() {
            Ok(Self {
                should_uninit: true,
            })
        } else if hr == RPC_E_CHANGED_MODE {
            Ok(Self {
                should_uninit: false,
            })
        } else {
            Err(windows::core::Error::from(hr).to_string())
        }
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            unsafe { CoUninitialize() };
        }
    }
}

struct PropVariantGuard(PROPVARIANT);

impl Drop for PropVariantGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = PropVariantClear(&mut self.0);
        }
    }
}

struct WaveFormatGuard(*mut WAVEFORMATEX);

impl Drop for WaveFormatGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { CoTaskMemFree(Some(self.0.cast())) };
        }
    }
}

fn read_property_string(
    store: &IPropertyStore,
    key: *const PROPERTYKEY,
) -> Option<String> {
    let raw = unsafe { store.GetValue(key) }.ok()?;
    let guard = PropVariantGuard(raw);
    unsafe {
        let variant = &guard.0.Anonymous.Anonymous;
        if variant.vt != VT_LPWSTR {
            return None;
        }
        let ptr = variant.Anonymous.pwszVal.0;
        if ptr.is_null() {
            return None;
        }
        let mut len = 0usize;
        while len < MAX_STRING_LEN && *ptr.add(len) != 0 {
            len += 1;
        }
        if len >= MAX_STRING_LEN {
            return None;
        }
        let slice = std::slice::from_raw_parts(ptr, len);
        Some(String::from_utf16_lossy(slice))
    }
}

fn read_device_name(device: &IMMDevice) -> std::result::Result<String, String> {
    let store = unsafe { device.OpenPropertyStore(STGM_READ) }.map_err(|e| e.to_string())?;
    let friendly_key = PROPERTYKEY {
        fmtid: DEVPKEY_Device_FriendlyName.fmtid,
        pid: DEVPKEY_Device_FriendlyName.pid,
    };
    let friendly = read_property_string(&store, &raw const friendly_key);
    let desc = if friendly.is_some() {
        None
    } else {
        let desc_key = PROPERTYKEY {
            fmtid: DEVPKEY_Device_DeviceDesc.fmtid,
            pid: DEVPKEY_Device_DeviceDesc.pid,
        };
        read_property_string(&store, &raw const desc_key)
    };
    friendly
        .or(desc)
        .filter(|name| !name.is_empty())
        .ok_or_else(|| "missing audio device name".to_owned())
}

fn enumerate_active_capture() -> std::result::Result<IMMDeviceCollection, String> {
    let enumerator: IMMDeviceEnumerator =
        unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
            .map_err(|e| e.to_string())?;
    unsafe { enumerator.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE) }
        .map_err(|e| e.to_string())
}

pub fn devices() -> (Vec<String>, usize) {
    let _com = match ComGuard::init_mta() {
        Ok(guard) => guard,
        Err(e) => {
            nanatype_diag::report!(crate::diag::INVENTORY_FAILED; "{e}");
            return (Vec::new(), 0);
        }
    };
    let collection = match enumerate_active_capture() {
        Ok(collection) => collection,
        Err(e) => {
            nanatype_diag::report!(crate::diag::INVENTORY_FAILED; "{e}");
            return (Vec::new(), 0);
        }
    };
    let count = match unsafe { collection.GetCount() } {
        Ok(count) => count,
        Err(e) => {
            nanatype_diag::report!(crate::diag::INVENTORY_FAILED; "{e}");
            return (Vec::new(), 0);
        }
    };
    let mut names = Vec::new();
    let mut skipped = 0usize;
    let mut first_error = None;
    for index in 0..count {
        let device = match unsafe { collection.Item(index) } {
            Ok(device) => device,
            Err(e) => {
                skipped += 1;
                first_error.get_or_insert_with(|| e.to_string());
                continue;
            }
        };
        match read_device_name(&device) {
            Ok(name) => names.push(name),
            Err(e) => {
                skipped += 1;
                first_error.get_or_insert(e);
            }
        }
    }
    if skipped > 0 {
        nanatype_diag::report!(
            crate::diag::INVENTORY_FAILED;
            "skipped {skipped} input device(s): {}",
            first_error.unwrap_or_default()
        );
    }
    (names, skipped)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WireFormat {
    F32,
    F64,
    U8,
    I16,
    I24Packed,
    I24In32,
    I32,
}

impl WireFormat {
    const fn sample_bytes(self) -> usize {
        match self {
            Self::U8 => 1,
            Self::I16 => 2,
            Self::I24Packed => 3,
            Self::F32 | Self::I24In32 | Self::I32 => 4,
            Self::F64 => 8,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct MixInfo {
    pub rate: u32,
    pub channels: usize,
    pub block_align: usize,
    pub format: WireFormat,
}

fn guid_eq(a: &GUID, b: &GUID) -> bool {
    (a.data1, a.data2, a.data3, a.data4) == (b.data1, b.data2, b.data3, b.data4)
}

unsafe fn parse_mix_format(wfx: *const WAVEFORMATEX) -> std::result::Result<MixInfo, String> {
    if wfx.is_null() {
        return Err("WASAPI returned a null mix format".to_owned());
    }
    // WAVEFORMATEX/WAVEFORMATEXTENSIBLE are packed in windows-rs; read unaligned copies.
    let base = unsafe { ptr::read_unaligned(wfx) };
    let channels = usize::from(base.nChannels);
    let rate = base.nSamplesPerSec;
    let block_align = usize::from(base.nBlockAlign);
    let bits = base.wBitsPerSample;
    let tag = u32::from(base.wFormatTag);

    if channels == 0 || channels > 32 || !(50..=384_000).contains(&rate) {
        return Err(format!("unsupported input config: {rate} Hz, {channels} ch"));
    }

    let format = match (bits, tag) {
        (8, WAVE_FORMAT_PCM) => WireFormat::U8,
        (16, WAVE_FORMAT_PCM) => WireFormat::I16,
        (24, WAVE_FORMAT_PCM) => WireFormat::I24Packed,
        (32, WAVE_FORMAT_PCM) => WireFormat::I32,
        (32, WAVE_FORMAT_IEEE_FLOAT) => WireFormat::F32,
        (64, WAVE_FORMAT_IEEE_FLOAT) => WireFormat::F64,
        (_, WAVE_FORMAT_EXTENSIBLE) => {
            let cb_size = base.cbSize;
            if usize::from(cb_size) < 22 {
                return Err(format!(
                    "truncated WAVEFORMATEXTENSIBLE header (cbSize={cb_size})"
                ));
            }
            let ext = unsafe { ptr::read_unaligned(wfx.cast::<WAVEFORMATEXTENSIBLE>()) };
            let sub = ext.SubFormat;
            let valid_bits = unsafe { ext.Samples.wValidBitsPerSample };
            if guid_eq(&sub, &KSDATAFORMAT_SUBTYPE_IEEE_FLOAT) {
                match bits {
                    32 => WireFormat::F32,
                    64 => WireFormat::F64,
                    _ => return Err(format!("unsupported float bit depth: {bits}")),
                }
            } else if guid_eq(&sub, &KSDATAFORMAT_SUBTYPE_PCM) {
                match bits {
                    8 => WireFormat::U8,
                    16 => WireFormat::I16,
                    24 => WireFormat::I24Packed,
                    32 if valid_bits == 24 => WireFormat::I24In32,
                    32 if valid_bits == 0 || valid_bits == 32 => WireFormat::I32,
                    _ => {
                        return Err(format!(
                            "unsupported PCM format: {bits} bits (valid {valid_bits})"
                        ));
                    }
                }
            } else {
                return Err("unsupported WAVEFORMATEXTENSIBLE SubFormat".to_owned());
            }
        }
        _ => return Err(format!("unsupported sample format: tag=0x{tag:X}, bits={bits}")),
    };

    let min_align = channels.saturating_mul(format.sample_bytes());
    if block_align < min_align {
        return Err(format!(
            "invalid block alignment {block_align} for {channels} ch {bits}-bit audio"
        ));
    }

    Ok(MixInfo {
        rate,
        channels,
        block_align,
        format,
    })
}

pub(crate) fn decode_packet_to_mono(
    bytes: Option<&[u8]>,
    frames: usize,
    channels: usize,
    block_align: usize,
    format: WireFormat,
) -> Vec<f32> {
    if channels == 0 || frames == 0 {
        return Vec::new();
    }
    let Some(bytes) = bytes else {
        return vec![0.0; frames];
    };
    if block_align == 0 {
        return Vec::new();
    }
    let frame_count = frames.min(bytes.len() / block_align);
    let sample_bytes = format.sample_bytes();
    let inv_channels = 1.0 / channels as f32;
    let mut out = Vec::with_capacity(frame_count);

    for frame_idx in 0..frame_count {
        let frame_start = frame_idx * block_align;
        let mut sum = 0.0f32;
        for ch in 0..channels {
            let offset = frame_start + ch * sample_bytes;
            let s = &bytes[offset..offset + sample_bytes];
            let sample = match format {
                WireFormat::F32 => f32::from_le_bytes([s[0], s[1], s[2], s[3]]),
                WireFormat::F64 => f64::from_le_bytes([
                    s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7],
                ]) as f32,
                WireFormat::U8 => (f32::from(s[0]) - 128.0) / 128.0,
                WireFormat::I16 => f32::from(i16::from_le_bytes([s[0], s[1]])) / 32_768.0,
                WireFormat::I24Packed => {
                    let signed = i32::from_le_bytes([0, s[0], s[1], s[2]]) >> 8;
                    signed as f32 / 8_388_608.0
                }
                WireFormat::I24In32 => {
                    let signed = i32::from_le_bytes([s[0], s[1], s[2], s[3]]) >> 8;
                    signed as f32 / 8_388_608.0
                }
                WireFormat::I32 => {
                    (i32::from_le_bytes([s[0], s[1], s[2], s[3]]) as f64 / 2_147_483_648.0) as f32
                }
            };
            sum += if sample.is_finite() { sample } else { 0.0 };
        }
        out.push(sum * inv_channels);
    }
    out
}

fn resolve_device(name: Option<&str>) -> Result<IMMDevice> {
    let enumerator: IMMDeviceEnumerator =
        unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
            .map_err(|e| Error::detail("speech-device-error", e))?;
    if let Some(target_name) = name {
        let collection = unsafe { enumerator.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE) }
            .map_err(|e| Error::detail("speech-device-error", e))?;
        let count = unsafe { collection.GetCount() }
            .map_err(|e| Error::detail("speech-device-error", e))?;
        for index in 0..count {
            if let Ok(device) = unsafe { collection.Item(index) }
                && read_device_name(&device).is_ok_and(|n| n == target_name)
            {
                return Ok(device);
            }
        }
        return Err(Error::detail(
            "speech-device-error",
            "selected input device not found",
        ));
    }

    if let Ok(device) = unsafe { enumerator.GetDefaultAudioEndpoint(eCapture, eConsole) } {
        return Ok(device);
    }
    let collection = unsafe { enumerator.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE) }
        .map_err(|e| Error::detail("speech-device-error", e))?;
    let count =
        unsafe { collection.GetCount() }.map_err(|e| Error::detail("speech-device-error", e))?;
    for index in 0..count {
        if let Ok(device) = unsafe { collection.Item(index) } {
            return Ok(device);
        }
    }
    Err(Error::detail(
        "speech-device-error",
        "no default input device",
    ))
}

struct OpenedStream {
    audio_client: IAudioClient,
    capture_client: IAudioCaptureClient,
    _audio_event_guard: HandleGuard,
    audio_event: HANDLE,
    mix: MixInfo,
}

fn open_wasapi_stream(name: Option<&str>) -> Result<OpenedStream> {
    let device = resolve_device(name)?;
    let audio_client: IAudioClient = unsafe { device.Activate(CLSCTX_ALL, None) }
        .map_err(|e| Error::detail("speech-device-error", e))?;
    let raw_mix = unsafe { audio_client.GetMixFormat() }
        .map_err(|e| Error::detail("speech-device-error", e))?;
    let _mix_guard = WaveFormatGuard(raw_mix);
    let mix = unsafe { parse_mix_format(raw_mix) }
        .map_err(|e| Error::detail("speech-device-error", e))?;

    unsafe {
        audio_client
            .Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
                0,
                0,
                raw_mix,
                None,
            )
            .map_err(|e| Error::detail("speech-device-error", e))?;
    }

    let audio_event = unsafe { CreateEventW(None, false, false, None) }
        .map_err(|e| Error::detail("speech-device-error", e))?;
    let audio_event_guard = HandleGuard(audio_event);
    unsafe {
        audio_client
            .SetEventHandle(audio_event)
            .map_err(|e| Error::detail("speech-device-error", e))?;
    }

    let capture_client: IAudioCaptureClient = unsafe { audio_client.GetService() }
        .map_err(|e| Error::detail("speech-device-error", e))?;
    unsafe {
        audio_client
            .Start()
            .map_err(|e| Error::detail("speech-device-error", e))?;
    }

    Ok(OpenedStream {
        audio_client,
        capture_client,
        _audio_event_guard: audio_event_guard,
        audio_event,
        mix,
    })
}

fn drain_packets(
    capture_client: &IAudioCaptureClient,
    mix: MixInfo,
    samples_tx: &Sender<Samples>,
    overflow: &AtomicBool,
) -> std::result::Result<(), String> {
    loop {
        let packet_frames = unsafe { capture_client.GetNextPacketSize() }
            .map_err(|e| e.to_string())?;
        if packet_frames == 0 {
            return Ok(());
        }

        let mut data_ptr: *mut u8 = ptr::null_mut();
        let mut frames: u32 = 0;
        let mut flags: u32 = 0;
        match unsafe {
            capture_client.GetBuffer(
                &mut data_ptr,
                &mut frames,
                &mut flags,
                None,
                None,
            )
        } {
            Ok(()) => {}
            Err(e) if e.code() == AUDCLNT_S_BUFFER_EMPTY => return Ok(()),
            Err(e) => return Err(e.to_string()),
        }

        let frames_usize = frames as usize;
        if frames_usize == 0 {
            unsafe { capture_client.ReleaseBuffer(0) }.map_err(|e| e.to_string())?;
            continue;
        }

        let total_samples = frames_usize.checked_mul(mix.channels);
        let byte_count = frames_usize.checked_mul(mix.block_align);
        let silent = (flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32) != 0 || data_ptr.is_null();

        if total_samples.is_none_or(|n| n > MAX_PACKET_SAMPLES)
            || (!silent && byte_count.is_none())
        {
            unsafe { capture_client.ReleaseBuffer(frames) }.map_err(|e| e.to_string())?;
            overflow.store(true, Ordering::Release);
            continue;
        }

        let mono = if silent {
            decode_packet_to_mono(None, frames_usize, mix.channels, mix.block_align, mix.format)
        } else {
            // SAFETY: WASAPI guarantees `data_ptr` stays valid for `frames * block_align` bytes
            // until `ReleaseBuffer(frames)` is called.
            let slice = unsafe { std::slice::from_raw_parts(data_ptr, byte_count.unwrap()) };
            decode_packet_to_mono(
                Some(slice),
                frames_usize,
                mix.channels,
                mix.block_align,
                mix.format,
            )
        };

        unsafe { capture_client.ReleaseBuffer(frames) }.map_err(|e| e.to_string())?;

        if samples_tx.try_send((mono, Instant::now())).is_err() {
            overflow.store(true, Ordering::Release);
        }
    }
}

fn capture_thread_main(
    name: Option<String>,
    stop_event: SendHandle,
    samples_tx: Sender<Samples>,
    error_tx: Sender<String>,
    overflow: Arc<AtomicBool>,
    ready_tx: Sender<Result<MixInfo>>,
) {
    let _com = match ComGuard::init_mta() {
        Ok(guard) => guard,
        Err(e) => {
            let _ = ready_tx.send(Err(Error::detail("speech-device-error", e)));
            return;
        }
    };

    let opened = match open_wasapi_stream(name.as_deref()) {
        Ok(opened) => opened,
        Err(err) => {
            let _ = ready_tx.send(Err(err));
            return;
        }
    };

    let mix = opened.mix;
    if ready_tx.send(Ok(mix)).is_err() {
        unsafe {
            let _ = opened.audio_client.Stop();
        }
        return;
    }

    let handles = [stop_event.0, opened.audio_event];
    loop {
        let wait = unsafe { WaitForMultipleObjects(&handles, false, WAIT_POLL_MS) };
        if wait == WAIT_OBJECT_0 {
            break;
        }
        if wait == WAIT_FAILED {
            let err = windows::core::Error::from_thread().to_string();
            let _ = error_tx.try_send(err);
            break;
        }
        let audio_ready = wait.0 == WAIT_OBJECT_0.0 + 1;
        if (audio_ready || wait == WAIT_TIMEOUT)
            && let Err(err) =
                drain_packets(&opened.capture_client, mix, &samples_tx, &overflow)
        {
            let _ = error_tx.try_send(err);
            break;
        }
    }

    unsafe {
        let _ = opened.audio_client.Stop();
    }
}

pub struct Capture {
    pub samples: Receiver<Samples>,
    pub errors: Receiver<String>,
    pub rate: u32,
    stop_event: SendHandle,
    thread: Option<JoinHandle<()>>,
}

impl Capture {
    pub fn open(name: Option<&str>, overflow: Arc<AtomicBool>) -> Result<Self> {
        let stop_handle = unsafe { CreateEventW(None, true, false, None) }
            .map_err(|e| Error::detail("speech-device-error", e))?;
        let stop_guard = HandleGuard(stop_handle);
        let stop_event = SendHandle(stop_handle);

        let (samples_tx, samples) = bounded(64);
        let (error_tx, errors) = bounded(1);
        let (ready_tx, ready_rx) = bounded(1);
        let owned_name = name.map(ToOwned::to_owned);

        let thread = thread::Builder::new()
            .name("nanatype-speech-capture".into())
            .spawn(move || {
                capture_thread_main(
                    owned_name,
                    stop_event,
                    samples_tx,
                    error_tx,
                    overflow,
                    ready_tx,
                );
            })
            .map_err(|e| Error::detail("speech-device-error", e))?;

        let mix = match ready_rx.recv() {
            Ok(Ok(mix)) => mix,
            Ok(Err(err)) => {
                unsafe {
                    let _ = SetEvent(stop_handle);
                }
                let _ = thread.join();
                return Err(err);
            }
            Err(_) => {
                unsafe {
                    let _ = SetEvent(stop_handle);
                }
                let _ = thread.join();
                return Err(Error::detail(
                    "speech-device-error",
                    "capture thread exited during startup",
                ));
            }
        };

        // Ownership of `stop_handle` transfers to `Capture`, which closes it after joining.
        std::mem::forget(stop_guard);

        nanatype_diag::event!(
            crate::diag::CAPTURE_OPENED,
            rate = u64::from(mix.rate),
            channels = mix.channels as u64,
            default_device = name.is_none()
        );

        Ok(Self {
            samples,
            errors,
            rate: mix.rate,
            stop_event,
            thread: Some(thread),
        })
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        unsafe {
            let _ = SetEvent(self.stop_event.0);
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        let _guard = HandleGuard(self.stop_event.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn silent_and_null_packets_produce_zero_samples_without_dereferencing() {
        let mono = decode_packet_to_mono(None, 480, 2, 8, WireFormat::F32);
        assert_eq!(mono.len(), 480);
        assert!(mono.iter().all(|&s| s == 0.0));
    }

    #[test]
    fn decodes_packed_i24_and_in32_i24_and_i16_stereo() {
        // Packed 24-bit: ch0 = +0.5 (0x400000), ch1 = 0 -> mono = 0.25
        let packed = [0x00, 0x00, 0x40, 0x00, 0x00, 0x00];
        let mono_packed = decode_packet_to_mono(Some(&packed), 1, 2, 6, WireFormat::I24Packed);
        assert_eq!(mono_packed.len(), 1);
        assert!((mono_packed[0] - 0.25).abs() < 1e-5, "{}", mono_packed[0]);

        // 24-in-32: upper 24 bits in little-endian i32 (0x40000000), ch1 = 0 -> mono = 0.25
        let in32 = [0x00, 0x00, 0x00, 0x40, 0x00, 0x00, 0x00, 0x00];
        let mono_in32 = decode_packet_to_mono(Some(&in32), 1, 2, 8, WireFormat::I24In32);
        assert_eq!(mono_in32.len(), 1);
        assert!((mono_in32[0] - 0.25).abs() < 1e-5, "{}", mono_in32[0]);

        // i16 stereo
        let i16_bytes = [0xFF, 0x7F, 0x00, 0x00];
        let mono_i16 = decode_packet_to_mono(Some(&i16_bytes), 1, 2, 4, WireFormat::I16);
        assert_eq!(mono_i16.len(), 1);
        assert!((mono_i16[0] - 0.5).abs() < 1e-3, "{}", mono_i16[0]);
    }

    #[test]
    fn parse_mix_format_rejects_null_and_accepts_extensible_packed_24bit() {
        assert!(unsafe { parse_mix_format(ptr::null()) }.is_err());

        let ext = WAVEFORMATEXTENSIBLE {
            Format: WAVEFORMATEX {
                wFormatTag: WAVE_FORMAT_EXTENSIBLE as u16,
                nChannels: 2,
                nSamplesPerSec: 48_000,
                nAvgBytesPerSec: 48_000 * 6,
                nBlockAlign: 6,
                wBitsPerSample: 24,
                cbSize: 22,
            },
            Samples: windows::Win32::Media::Audio::WAVEFORMATEXTENSIBLE_0 {
                wValidBitsPerSample: 24,
            },
            dwChannelMask: 0x3,
            SubFormat: KSDATAFORMAT_SUBTYPE_PCM,
        };
        let info = unsafe { parse_mix_format((&raw const ext).cast::<WAVEFORMATEX>()) }.unwrap();
        assert_eq!(
            info,
            MixInfo {
                rate: 48_000,
                channels: 2,
                block_align: 6,
                format: WireFormat::I24Packed,
            }
        );
    }

    #[test]
    #[ignore = "live Windows WASAPI hardware smoke test"]
    fn live_wasapi_smoke_test() {
        let (names, skipped) = devices();
        println!("devices={names:?}, skipped={skipped}");
        let overflow = Arc::new(AtomicBool::new(false));
        let capture = Capture::open(None, overflow).unwrap();
        println!("opened default capture at {} Hz", capture.rate);
        let (samples, _) = capture
            .samples
            .recv_timeout(std::time::Duration::from_secs(2))
            .unwrap();
        println!("received {} mono samples", samples.len());
        drop(capture);
        if let Some(first) = names.first() {
            let overflow = Arc::new(AtomicBool::new(false));
            let capture = Capture::open(Some(first), overflow).unwrap();
            println!("opened {first:?} at {} Hz", capture.rate);
            drop(capture);
        }
    }
}
