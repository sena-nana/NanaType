#[cfg(not(windows))]
use crate::Error;
use crate::Result;
#[cfg(not(windows))]
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use crossbeam_channel::Receiver;
#[cfg(not(windows))]
use crossbeam_channel::{Sender, bounded};
#[cfg(not(windows))]
use std::sync::atomic::Ordering;
use std::sync::{Arc, atomic::AtomicBool};
use std::time::Instant;

#[cfg(windows)]
#[path = "capture_wasapi.rs"]
mod wasapi;

type Samples = (Vec<f32>, Instant);

#[cfg(windows)]
pub fn devices() -> (Vec<String>, usize) {
    wasapi::devices()
}

#[cfg(not(windows))]
pub fn devices() -> (Vec<String>, usize) {
    let devices = match cpal::default_host().input_devices() {
        Ok(devices) => devices,
        Err(e) => {
            nanatype_diag::report!(crate::diag::INVENTORY_FAILED; "{e}");
            return (Vec::new(), 0);
        }
    };
    let mut names = Vec::new();
    let mut skipped = 0usize;
    let mut first_error = None;
    for device in devices {
        match device.description() {
            Ok(desc) => names.push(desc.name().to_owned()),
            Err(e) => {
                skipped += 1;
                first_error.get_or_insert_with(|| e.to_string());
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

#[cfg(windows)]
pub struct Capture {
    pub samples: Receiver<Samples>,
    pub errors: Receiver<String>,
    pub rate: u32,
    _inner: wasapi::Capture,
}

#[cfg(windows)]
impl Capture {
    pub fn open(name: Option<&str>, overflow: Arc<AtomicBool>) -> Result<Self> {
        let inner = wasapi::Capture::open(name, overflow)?;
        Ok(Self {
            samples: inner.samples.clone(),
            errors: inner.errors.clone(),
            rate: inner.rate,
            _inner: inner,
        })
    }
}

#[cfg(not(windows))]
pub struct Capture {
    pub samples: Receiver<Samples>,
    pub errors: Receiver<String>,
    pub rate: u32,
    _stream: cpal::Stream,
}

#[cfg(not(windows))]
impl Capture {
    pub fn open(name: Option<&str>, overflow: Arc<AtomicBool>) -> Result<Self> {
        let host = cpal::default_host();
        let device = if let Some(name) = name {
            host.input_devices()
                .map_err(|e| Error::detail("speech-device-error", e))?
                .find(|d| d.description().is_ok_and(|d| d.name() == name))
                .ok_or_else(|| {
                    Error::detail("speech-device-error", "selected input device not found")
                })?
        } else {
            match host.default_input_device() {
                Some(device) => device,
                None => host
                    .input_devices()
                    .ok()
                    .and_then(|mut devices| devices.next())
                    .ok_or_else(|| {
                        Error::detail("speech-device-error", "no default input device")
                    })?,
            }
        };
        let config = device
            .default_input_config()
            .map_err(|e| Error::detail("speech-device-error", e))?;
        let sample_rate = config.sample_rate();
        let channels = usize::from(config.channels());
        if channels == 0 || channels > 32 || !(50..=384000).contains(&sample_rate) {
            return Err(Error::detail(
                "speech-device-error",
                format!("unsupported input config: {sample_rate} Hz, {channels} ch"),
            ));
        }
        let sample_format = config.sample_format();
        let (tx, samples) = bounded(64);
        let (error_tx, errors) = bounded(1);
        let stream_config: cpal::StreamConfig = config.into();
        let build_fn = match sample_format {
            cpal::SampleFormat::F32 => build::<f32>,
            cpal::SampleFormat::F64 => build::<f64>,
            cpal::SampleFormat::I8 => build::<i8>,
            cpal::SampleFormat::I16 => build::<i16>,
            cpal::SampleFormat::I24 => build::<cpal::I24>,
            cpal::SampleFormat::I32 => build::<i32>,
            cpal::SampleFormat::I64 => build::<i64>,
            cpal::SampleFormat::U8 => build::<u8>,
            cpal::SampleFormat::U16 => build::<u16>,
            cpal::SampleFormat::U24 => build::<cpal::U24>,
            cpal::SampleFormat::U32 => build::<u32>,
            cpal::SampleFormat::U64 => build::<u64>,
            other => {
                return Err(Error::detail(
                    "speech-device-error",
                    format!("unsupported sample format: {other}"),
                ));
            }
        };
        let stream = build_fn(&device, &stream_config, tx, overflow, error_tx)
            .map_err(|e| Error::detail("speech-device-error", e))?;
        stream
            .play()
            .map_err(|e| Error::detail("speech-device-error", e))?;
        nanatype_diag::event!(
            crate::diag::CAPTURE_OPENED,
            rate = u64::from(sample_rate),
            channels = channels as u64,
            default_device = name.is_none()
        );
        Ok(Self {
            samples,
            errors,
            rate: sample_rate,
            _stream: stream,
        })
    }
}

#[cfg_attr(windows, allow(dead_code))]
fn is_recoverable_error(e: &cpal::Error) -> bool {
    matches!(
        e.kind(),
        cpal::ErrorKind::Xrun | cpal::ErrorKind::RealtimeDenied | cpal::ErrorKind::DeviceChanged
    )
}

#[cfg_attr(windows, allow(dead_code))]
fn downmix_to_mono<T: cpal::Sample + Copy>(values: &[T], channels: usize) -> Vec<f32>
where
    f32: cpal::FromSample<T>,
{
    if channels == 0 {
        return Vec::new();
    }
    values
        .chunks_exact(channels)
        .map(|frame| frame.iter().map(|v| v.to_sample::<f32>()).sum::<f32>() / channels as f32)
        .collect()
}

#[cfg(not(windows))]
fn build<T: cpal::SizedSample + Copy>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    tx: Sender<Samples>,
    overflow: Arc<AtomicBool>,
    error_tx: Sender<String>,
) -> std::result::Result<cpal::Stream, cpal::Error>
where
    f32: cpal::FromSample<T>,
{
    let channels = usize::from(config.channels);
    device.build_input_stream(
        *config,
        move |values: &[T], _| {
            // Convert and downmix in one pass; the audio callback never blocks.
            if values.len() > 192000 {
                overflow.store(true, Ordering::Release);
                return;
            }
            let mono = downmix_to_mono(values, channels);
            if tx.try_send((mono, Instant::now())).is_err() {
                overflow.store(true, Ordering::Release);
            }
        },
        move |e| {
            if !is_recoverable_error(&e) {
                let _ = error_tx.try_send(e.to_string());
            }
        },
        None,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recoverable_errors_do_not_abort_capture() {
        for kind in [
            cpal::ErrorKind::Xrun,
            cpal::ErrorKind::RealtimeDenied,
            cpal::ErrorKind::DeviceChanged,
        ] {
            assert!(is_recoverable_error(&cpal::Error::new(kind)), "{kind:?}");
        }
        for kind in [
            cpal::ErrorKind::DeviceNotAvailable,
            cpal::ErrorKind::StreamInvalidated,
            cpal::ErrorKind::BackendError,
            cpal::ErrorKind::PermissionDenied,
        ] {
            assert!(!is_recoverable_error(&cpal::Error::new(kind)), "{kind:?}");
        }
    }

    #[test]
    fn downmix_handles_i24_and_i16_stereo() {
        let half_i24 = cpal::I24::new(1 << 22).unwrap();
        let zero_i24 = cpal::I24::new(0).unwrap();
        let mono_i24 = downmix_to_mono(&[half_i24, zero_i24], 2);
        assert_eq!(mono_i24.len(), 1);
        assert!((mono_i24[0] - 0.25).abs() < 1e-5, "{}", mono_i24[0]);

        let mono_i16 = downmix_to_mono(&[i16::MAX, 0], 2);
        assert_eq!(mono_i16.len(), 1);
        assert!((mono_i16[0] - 0.5).abs() < 1e-3, "{}", mono_i16[0]);
    }
}
