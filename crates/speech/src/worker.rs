use crate::{
    Activity, Backend, Deliver, Error, Event, Result,
    capture::Capture,
    catalog::{self, ModelStatus},
    download,
    engine::{EngineSpec, LocalRecognizer},
    native::{self, Native, NativeEvent, NativeEventKind},
    perf,
    style::SpeechStyleProfile,
    types::SAMPLE_RATE as RATE,
    vad::LiveVad,
    web_bridge,
};
use crossbeam_channel::{Receiver, Sender, TrySendError, after, bounded, select};
use nanatype_settings::{SpeechBackend, SpeechSettings, SpeechStyleSettings};
use rubato::{FftFixedInOut, Resampler};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{
    Arc, Mutex, RwLock,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, Instant};

struct Chunk {
    id: u64,
    audio: Vec<f32>,
    finalized: bool,
}

struct LocalWorker {
    tx: Sender<Chunk>,
    queued: Receiver<Chunk>,
}

impl LocalWorker {
    fn submit(&self, chunk: Chunk) -> Result<()> {
        let finalized = chunk.finalized;
        match self.tx.try_send(chunk) {
            Ok(()) => Ok(()),
            Err(TrySendError::Full(_)) if !finalized => Ok(()),
            Err(TrySendError::Full(chunk)) => {
                if let Ok(old) = self.queued.try_recv()
                    && old.finalized
                {
                    return Err(Error::key("speech-overloaded"));
                }
                self.tx
                    .try_send(chunk)
                    .map_err(|_| Error::key("speech-overloaded"))
            }
            Err(TrySendError::Disconnected(_)) => Err(Error::key("speech-system-error")),
        }
    }
}

fn local_worker(
    spec: EngineSpec,
    style_settings: SpeechStyleSettings,
    style: Arc<RwLock<SpeechStyleProfile>>,
    cancel: Arc<AtomicBool>,
    results: Sender<NativeEvent>,
) -> Result<LocalWorker> {
    let recognizer = LocalRecognizer::load(&spec)?;
    let (tx, rx) = bounded::<Chunk>(1);
    let queued = rx.clone();
    std::thread::Builder::new()
        .name("nanatype-speech-inference".into())
        .spawn(move || {
            perf::lower_current_thread_priority();
            let current_id = std::sync::atomic::AtomicU64::new(0);
            let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                while let Ok(chunk) = rx.recv() {
                    current_id.store(chunk.id, Ordering::Relaxed);
                    if cancel.load(Ordering::Acquire) {
                        break;
                    }
                    let hotwords = style
                        .read()
                        .unwrap_or_else(|e| e.into_inner())
                        .build_hotwords(&style_settings, None);
                    let result = recognizer.transcribe_chunk(
                        &chunk.audio,
                        0,
                        hotwords.as_deref(),
                        false,
                        &cancel,
                    );
                    if cancel.load(Ordering::Acquire) {
                        break;
                    }
                    let event = match result {
                        Ok(output) => NativeEvent {
                            id: chunk.id,
                            kind: if chunk.finalized {
                                NativeEventKind::Final
                            } else {
                                NativeEventKind::Partial
                            },
                            text: output.text,
                        },
                        Err(_) => NativeEvent {
                            id: chunk.id,
                            kind: NativeEventKind::Error,
                            text: String::new(),
                        },
                    };
                    if results.send(event).is_err() {
                        break;
                    }
                }
            }))
            .is_err();
            if panicked {
                let id = current_id.load(Ordering::Relaxed);
                if id != 0 {
                    let _ = results.send(NativeEvent {
                        id,
                        kind: NativeEventKind::Error,
                        text: String::new(),
                    });
                }
            }
        })
        .map_err(|e| Error::detail("speech-system-error", e))?;
    Ok(LocalWorker { tx, queued })
}

pub(crate) struct RunContext<'a> {
    pub settings: SpeechSettings,
    pub fallback_proxy: String,
    pub language: String,
    pub data_dir: PathBuf,
    pub style: Arc<RwLock<SpeechStyleProfile>>,
    pub generation: u64,
    pub cancel: &'a Arc<AtomicBool>,
    pub activity: &'a Arc<Mutex<Activity>>,
    pub web_wake: &'a Arc<Mutex<Option<SocketAddr>>>,
    pub deliver: &'a Deliver,
}

pub(crate) fn run(ctx: RunContext<'_>) -> Result<()> {
    let RunContext {
        settings,
        fallback_proxy,
        language,
        data_dir,
        style,
        generation,
        cancel,
        activity,
        web_wake,
        deliver,
    } = ctx;
    if cancel.load(Ordering::Acquire) {
        return Ok(());
    }
    if settings.backend == SpeechBackend::Web {
        return web_bridge::run(
            &language,
            settings.style,
            style,
            generation,
            cancel,
            activity,
            web_wake,
            deliver,
        );
    }
    let preset_ready = settings.backend == SpeechBackend::Auto
        && matches!(
            catalog::preset_status(&data_dir, settings.preset),
            ModelStatus::Ready(_)
        );
    let system_language = if language.contains('-') {
        language.clone()
    } else {
        native::languages()
            .into_iter()
            .find(|tag| tag.split('-').next() == Some(language.as_str()))
            .unwrap_or_else(|| language.clone())
    };
    let system_permission =
        if !preset_ready && language != "auto" && settings.backend != SpeechBackend::Local {
            native::system_permission()
        } else {
            Err(Error::key("speech-system-unavailable"))
        };
    let system = !preset_ready && system_permission.is_ok() && native::available(&system_language);
    let backend = if system {
        Backend::System
    } else {
        if settings.backend == SpeechBackend::System {
            return Err(system_permission
                .err()
                .unwrap_or_else(|| Error::key("speech-system-unavailable")));
        }
        Backend::Local
    };

    let (result_tx, results) = bounded::<NativeEvent>(64);
    let style_for_drain = style.clone();
    let style_settings_for_drain = settings.style.clone();
    let local = if backend == Backend::Local {
        let threads = perf::inference_threads(settings.preset);
        let initial_hotwords = style
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .build_hotwords(&settings.style, None);
        let dl_opts = download::DownloadOptions {
            source: settings.download_source,
            proxy_or_mirror: settings.download_proxy.clone(),
            fallback_proxy,
        };
        let paths = match catalog::preset_status(&data_dir, settings.preset) {
            ModelStatus::Ready(paths) => paths,
            ModelStatus::Missing => download::ensure_preset_downloaded(
                &data_dir,
                settings.preset,
                &dl_opts,
                cancel,
                |prog| deliver(generation, Event::Downloading(prog)),
            )?,
        };
        if cancel.load(Ordering::Acquire) {
            return Ok(());
        }
        let spec = EngineSpec {
            paths,
            language: language.clone(),
            threads,
            initial_hotwords,
        };
        Some(local_worker(
            spec,
            settings.style,
            style,
            cancel.clone(),
            result_tx.clone(),
        )?)
    } else {
        None
    };

    if cancel.load(Ordering::Acquire) {
        return Ok(());
    }
    native::microphone_permission()?;
    if cancel.load(Ordering::Acquire) {
        return Ok(());
    }

    let silero_path =
        catalog::silero_vad_ready(&data_dir).then(|| catalog::silero_vad_path(&data_dir));
    let mut vad = LiveVad::new(silero_path.as_deref(), 20.0);
    let provisional_policy = perf::provisional_policy(settings.preset, settings.load_profile);

    let overflow = Arc::new(AtomicBool::new(false));
    let capture = Capture::open(settings.device.as_deref(), overflow.clone())?;
    let mut overload_grace_until = Instant::now() + Duration::from_secs(1);
    let mut resampler =
        FftFixedInOut::<f32>::new(capture.rate as usize, RATE, (capture.rate / 50) as usize, 1)
            .map_err(|e| Error::detail("speech-device-error", e))?;
    let mut raw = VecDeque::<f32>::new();
    let mut normalized = VecDeque::<f32>::new();
    let mut resampler_in = vec![0.0f32; resampler.input_frames_max()];
    let mut resampler_out = vec![vec![0.0f32; resampler.output_frames_max()]];

    let mut native_tasks = BTreeMap::<u64, (Native, Option<Instant>)>::new();
    let mut current_id: Option<u64> = None;
    let mut pending = BTreeSet::new();
    let mut next = 1u64;
    let mut last_provisional = Instant::now();
    let mut last_capture = Instant::now();

    deliver(generation, Event::Ready(backend));
    while !cancel.load(Ordering::Acquire) {
        if let Ok(detail) = capture.errors.try_recv() {
            return Err(Error::detail("speech-device-error", detail));
        }
        if last_capture.elapsed() > Duration::from_secs(5) {
            return Err(Error::detail(
                "speech-device-error",
                "no audio samples received",
            ));
        }
        if overflow.load(Ordering::Acquire) {
            return Err(Error::key("speech-overloaded"));
        }
        for (task, ended) in native_tasks.values() {
            task.poll();
            if ended.is_some_and(|at| at.elapsed() > Duration::from_secs(15)) {
                return Err(Error::key("speech-recognition-timeout"));
            }
        }
        let drain_result = |event: NativeEvent,
                            pending: &mut BTreeSet<u64>,
                            current_id: &mut Option<u64>,
                            native_tasks: &mut BTreeMap<u64, (Native, Option<Instant>)>|
         -> Result<()> {
            if !pending.contains(&event.id) {
                return Ok(());
            }
            match event.kind {
                NativeEventKind::Partial => {
                    deliver(generation, Event::Partial(event.id, event.text));
                    return Ok(());
                }
                NativeEventKind::Error => {
                    return Err(Error::key("speech-system-error"));
                }
                NativeEventKind::Final => {}
            }
            pending.remove(&event.id);
            if *current_id == Some(event.id) {
                *current_id = None;
            }
            native_tasks.remove(&event.id);
            {
                let mut a = activity.lock().unwrap_or_else(|e| e.into_inner());
                a.pending = a.pending.saturating_sub(1);
            }
            let text = style_for_drain
                .read()
                .unwrap_or_else(|e| e.into_inner())
                .post_process(&event.text, &style_settings_for_drain);
            deliver(generation, Event::Final(event.id, text));
            Ok(())
        };
        while let Ok(event) = results.try_recv() {
            drain_result(event, &mut pending, &mut current_id, &mut native_tasks)?;
        }
        let watchdog = if native_tasks.is_empty() {
            Duration::from_millis(250)
        } else {
            Duration::from_millis(50)
        };
        let (samples, captured_at) = select! {
            recv(results) -> res => {
                if let Ok(event) = res {
                    drain_result(event, &mut pending, &mut current_id, &mut native_tasks)?;
                }
                continue;
            }
            recv(capture.errors) -> res => match res {
                Ok(detail) => return Err(Error::detail("speech-device-error", detail)),
                Err(_) => return Err(Error::detail("speech-device-error", "capture stream closed")),
            },
            recv(capture.samples) -> res => match res {
                Ok(samples) => samples,
                Err(_) => return Err(Error::detail("speech-device-error", "capture stream closed")),
            },
            recv(after(watchdog)) -> _ => continue,
        };
        last_capture = captured_at;
        if Instant::now() >= overload_grace_until
            && captured_at.elapsed() > Duration::from_millis(250)
        {
            return Err(Error::key("speech-overloaded"));
        }
        raw.extend(samples);
        while raw.len() >= resampler.input_frames_next() {
            let needed = resampler.input_frames_next();
            if needed > resampler_in.len() {
                resampler_in.resize(needed, 0.0);
            }
            for (dst, src) in resampler_in[..needed].iter_mut().zip(raw.drain(..needed)) {
                *dst = src;
            }
            let out_needed = resampler.output_frames_next();
            if out_needed > resampler_out[0].len() {
                resampler_out[0].resize(out_needed, 0.0);
            }
            let (_, out_len) = resampler
                .process_into_buffer(&[&resampler_in[..needed]], &mut resampler_out, None)
                .map_err(|e| Error::detail("speech-device-error", e))?;
            normalized.extend(&resampler_out[0][..out_len]);
        }

        if normalized.is_empty() {
            continue;
        }
        let slice = normalized.make_contiguous();
        let update = vad.accept(slice)?;

        {
            let mut a = activity.lock().unwrap_or_else(|e| e.into_inner());
            if update.speaking || !update.finalized.is_empty() {
                a.last_voice = Some(captured_at);
            }
            a.speaking = update.speaking;
        }

        if current_id.is_none() && (update.started || update.speaking) {
            if native_tasks.len() >= 3 {
                return Err(Error::key("speech-overloaded"));
            }
            let id = next;
            next += 1;
            activity.lock().unwrap_or_else(|e| e.into_inner()).pending += 1;
            pending.insert(id);
            deliver(generation, Event::Pending(id));
            last_provisional = Instant::now();
            if backend == Backend::System {
                let task = Native::new(&system_language, id, result_tx.clone(), overflow.clone())?;
                overload_grace_until = Instant::now() + Duration::from_millis(1500);
                let seed = vad.live_audio().unwrap_or(slice);
                task.append(seed)?;
                native_tasks.insert(id, (task, None));
            }
            current_id = Some(id);
        } else if let Some(id) = current_id
            && let Some((task, _)) = native_tasks.get(&id)
        {
            task.append(slice)?;
        }
        normalized.clear();

        for audio in update.finalized {
            if let Some(local) = &local {
                let id = match current_id.take() {
                    Some(id) => id,
                    None => {
                        let id = next;
                        next += 1;
                        activity.lock().unwrap_or_else(|e| e.into_inner()).pending += 1;
                        pending.insert(id);
                        deliver(generation, Event::Pending(id));
                        id
                    }
                };
                local.submit(Chunk {
                    id,
                    audio,
                    finalized: true,
                })?;
            } else if let Some(id) = current_id.take()
                && let Some((task, ended)) = native_tasks.get_mut(&id)
            {
                task.end();
                *ended = Some(Instant::now());
            }
        }

        if let Some(id) = current_id
            && let Some(policy) = provisional_policy
            && last_provisional.elapsed() >= Duration::from_millis(policy.interval_ms)
            && let Some(local) = &local
            && let Some(live) = vad.live_audio()
        {
            // Re-decoding the whole utterance grows with its length: only
            // mid-length utterances get a provisional pass.
            let live_ms = ((live.len() as u128 * 1000) / RATE as u128) as u64;
            if live_ms >= policy.min_audio_ms && live_ms <= policy.max_audio_ms {
                local.submit(Chunk {
                    id,
                    audio: live.to_vec(),
                    finalized: false,
                })?;
                last_provisional = Instant::now();
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn final_jobs_replace_provisional_jobs_and_never_silently_drop_final_audio() {
        let (tx, rx) = bounded(1);
        let worker = LocalWorker {
            tx,
            queued: rx.clone(),
        };
        worker
            .submit(Chunk {
                id: 1,
                audio: vec![0.0],
                finalized: false,
            })
            .unwrap();
        worker
            .submit(Chunk {
                id: 1,
                audio: vec![1.0],
                finalized: false,
            })
            .unwrap();
        worker
            .submit(Chunk {
                id: 1,
                audio: vec![2.0],
                finalized: true,
            })
            .unwrap();
        let final_job = rx.recv().unwrap();
        assert!(final_job.finalized);
        assert_eq!(final_job.audio, [2.0]);
        worker
            .submit(Chunk {
                id: 2,
                audio: vec![],
                finalized: true,
            })
            .unwrap();
        assert!(
            worker
                .submit(Chunk {
                    id: 3,
                    audio: vec![],
                    finalized: true
                })
                .is_err()
        );
    }

    /// Opt-in, real model test. Fixtures and model are deliberately not shipped.
    /// `NANATYPE_SPEECH_FIXTURES=<data_dir>` containing downloaded SenseVoice models + WAV fixtures.
    #[test]
    #[ignore = "requires SenseVoice ONNX files and 16 kHz mono PCM16 en/zh/ja WAV fixtures"]
    fn offline_fixtures() {
        let directory = std::path::PathBuf::from(
            std::env::var_os("NANATYPE_SPEECH_FIXTURES").expect("fixture directory"),
        );
        let paths = match catalog::preset_status(
            &directory,
            nanatype_settings::SpeechModelPreset::SenseVoiceInt8,
        ) {
            ModelStatus::Ready(p) => p,
            ModelStatus::Missing => {
                panic!("SenseVoice INT8 not found under {}", directory.display())
            }
        };
        for (file, language) in [
            ("jfk.wav", "en-US"),
            ("zh.wav", "zh-CN"),
            ("ja.wav", "ja-JP"),
        ] {
            let wav = std::fs::read(directory.join(file)).unwrap();
            let audio = pcm16_wave(&wav);
            let duration = audio.len() as f64 / RATE as f64;
            let cancel = Arc::new(AtomicBool::new(false));
            let (tx, rx) = bounded(2);
            let load = Instant::now();
            let spec = EngineSpec {
                paths: paths.clone(),
                language: language.to_owned(),
                threads: 2,
                initial_hotwords: None,
            };
            let worker = local_worker(
                spec,
                SpeechStyleSettings::default(),
                Arc::new(RwLock::new(SpeechStyleProfile::default())),
                cancel,
                tx,
            )
            .unwrap();
            let load_ms = load.elapsed().as_secs_f64() * 1000.0;
            let provisional = Instant::now();
            worker
                .submit(Chunk {
                    id: 1,
                    audio: audio.clone(),
                    finalized: false,
                })
                .unwrap();
            let partial = rx.recv_timeout(Duration::from_secs(60)).unwrap();
            assert_eq!(partial.kind, NativeEventKind::Partial);
            let partial_seconds = provisional.elapsed().as_secs_f64();
            let inference = Instant::now();
            worker
                .submit(Chunk {
                    id: 1,
                    audio,
                    finalized: true,
                })
                .unwrap();
            let result = rx.recv_timeout(Duration::from_secs(60)).unwrap();
            let elapsed = inference.elapsed().as_secs_f64();
            assert_eq!(result.kind, NativeEventKind::Final);
            assert!(!result.text.trim().is_empty(), "{language}");
            println!(
                "{language}: audio={duration:.2}s load={load_ms:.0}ms provisional={partial_seconds:.2}s inference={elapsed:.2}s rtf={:.3} text={}",
                elapsed / duration,
                result.text
            );
            drop(worker);
        }
    }

    fn pcm16_wave(wav: &[u8]) -> Vec<f32> {
        assert_eq!(&wav[..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        let mut offset = 12;
        while offset + 8 <= wav.len() {
            let length =
                u32::from_le_bytes(wav[offset + 4..offset + 8].try_into().unwrap()) as usize;
            let data = &wav[offset + 8..offset + 8 + length];
            match &wav[offset..offset + 4] {
                b"fmt " => {
                    assert_eq!(u16::from_le_bytes(data[..2].try_into().unwrap()), 1);
                    assert_eq!(u16::from_le_bytes(data[2..4].try_into().unwrap()), 1);
                    assert_eq!(
                        u32::from_le_bytes(data[4..8].try_into().unwrap()),
                        RATE as u32
                    );
                    assert_eq!(u16::from_le_bytes(data[14..16].try_into().unwrap()), 16);
                }
                b"data" => {
                    return data
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .map(|s| i16::from_le_bytes([s[0], s[1]]) as f32 / 32768.0)
                        .collect();
                }
                _ => {}
            }
            offset += 8 + length + length % 2;
        }
        panic!("no WAV data");
    }
}
