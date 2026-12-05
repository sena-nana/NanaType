//! Unified Voice Activity Detection: Silero VAD v5 (via `sherpa-onnx`) with
//! automatic WebRTC-VAD fallback when the Silero ONNX model is absent.

use std::collections::VecDeque;
use std::path::Path;

use sherpa_onnx::{SileroVadModelConfig, VadModelConfig, VoiceActivityDetector};

pub use crate::types::SAMPLE_RATE;
use crate::{Error, Result, types::VadChunk};

const WEBRTC_FRAME: usize = 320; // 20 ms @ 16 kHz
const SILERO_WINDOW: i32 = 512; // 32 ms @ 16 kHz
const PREROLL_SAMPLES: usize = SAMPLE_RATE / 5; // 200 ms
const OFFLINE_PREROLL_FRAMES: usize = 5; // 100 ms lead-in

pub struct VadUpdate {
    pub speaking: bool,
    pub started: bool,
    pub finalized: Vec<Vec<f32>>,
}

enum LiveImpl {
    Silero {
        detector: VoiceActivityDetector,
        was_speaking: bool,
        live_audio: Vec<f32>,
        preroll: VecDeque<f32>,
    },
    WebRtc {
        vad: webrtc_vad::Vad,
        buf: Vec<f32>,
        preroll: VecDeque<f32>,
        active: Option<Vec<f32>>,
        voiced: usize,
        quiet: usize,
        max_samples: usize,
        min_silence_frames: usize,
    },
}

pub struct LiveVad {
    inner: LiveImpl,
}

impl LiveVad {
    pub fn new(silero_model: Option<&Path>, max_speech_secs: f32) -> Self {
        if let Some(path) = silero_model
            && path.is_file()
            && let Some(detector) = create_silero(path, 0.5, max_speech_secs)
        {
            return Self {
                inner: LiveImpl::Silero {
                    detector,
                    was_speaking: false,
                    live_audio: Vec::new(),
                    preroll: VecDeque::with_capacity(PREROLL_SAMPLES),
                },
            };
        }

        let vad = webrtc_vad::Vad::new_with_rate_and_mode(
            webrtc_vad::SampleRate::Rate16kHz,
            webrtc_vad::VadMode::Aggressive,
        );
        Self {
            inner: LiveImpl::WebRtc {
                vad,
                buf: Vec::new(),
                preroll: VecDeque::with_capacity(PREROLL_SAMPLES),
                active: None,
                voiced: 0,
                quiet: 0,
                max_samples: ((max_speech_secs.max(1.0) as usize) * SAMPLE_RATE),
                min_silence_frames: 25, // 500 ms
            },
        }
    }

    pub fn is_silero(&self) -> bool {
        matches!(self.inner, LiveImpl::Silero { .. })
    }

    /// Feed normalized 16 kHz mono PCM samples and collect speech start/end transitions.
    pub fn accept(&mut self, samples: &[f32]) -> Result<VadUpdate> {
        match &mut self.inner {
            LiveImpl::Silero {
                detector,
                was_speaking,
                live_audio,
                preroll,
            } => {
                detector.accept_waveform(samples);
                let speaking = detector.detected();

                let mut finalized = Vec::new();
                while !detector.is_empty() {
                    if let Some(seg) = detector.front() {
                        let audio = seg.samples().to_vec();
                        if !audio.is_empty() {
                            finalized.push(audio);
                        }
                    }
                    detector.pop();
                }
                if !finalized.is_empty() {
                    // Always reset live_audio on finalized split, including max-duration cuts while speaking.
                    live_audio.clear();
                }

                let started = speaking && (!*was_speaking || !finalized.is_empty());
                if speaking && !*was_speaking {
                    live_audio.clear();
                    live_audio.extend(preroll.drain(..));
                }
                if speaking {
                    live_audio.extend_from_slice(samples);
                } else {
                    for &s in samples {
                        preroll.push_back(s);
                        while preroll.len() > PREROLL_SAMPLES {
                            preroll.pop_front();
                        }
                    }
                }
                *was_speaking = speaking;

                Ok(VadUpdate {
                    speaking,
                    started,
                    finalized,
                })
            }
            LiveImpl::WebRtc {
                vad,
                buf,
                preroll,
                active,
                voiced,
                quiet,
                max_samples,
                min_silence_frames,
            } => {
                buf.extend_from_slice(samples);
                let mut started = false;
                let mut finalized = Vec::new();

                let mut consumed = 0usize;
                while buf.len() - consumed >= WEBRTC_FRAME {
                    let frame = &buf[consumed..consumed + WEBRTC_FRAME];
                    consumed += WEBRTC_FRAME;
                    let mut pcm = [0i16; WEBRTC_FRAME];
                    for (dst, &v) in pcm.iter_mut().zip(frame.iter()) {
                        *dst = (v.clamp(-1.0, 1.0) * 32767.0) as i16;
                    }
                    let voice = vad
                        .is_voice_segment(&pcm)
                        .map_err(|_| Error::key("speech-device-error"))?;
                    if voice {
                        *voiced += 1;
                        *quiet = 0;
                    } else {
                        *voiced = 0;
                        *quiet += 1;
                    }

                    if active.is_none() && *voiced >= 3 {
                        let mut audio: Vec<f32> = preroll.drain(..).collect();
                        audio.reserve(SAMPLE_RATE * 4);
                        *active = Some(audio);
                        started = true;
                    }
                    if let Some(audio) = active.as_mut() {
                        audio.extend_from_slice(frame);
                        if *quiet >= *min_silence_frames || audio.len() >= *max_samples {
                            if let Some(taken) = active.take() {
                                finalized.push(taken);
                            }
                            *voiced = 0;
                            *quiet = 0;
                        }
                    } else {
                        for &s in frame {
                            preroll.push_back(s);
                            while preroll.len() > PREROLL_SAMPLES {
                                preroll.pop_front();
                            }
                        }
                    }
                }
                if consumed > 0 {
                    buf.drain(..consumed);
                }

                let speaking = active.is_some() && *quiet == 0;
                Ok(VadUpdate {
                    speaking,
                    started,
                    finalized,
                })
            }
        }
    }

    /// Borrow currently accumulated live speech audio for provisional decoding.
    pub fn live_audio(&self) -> Option<&[f32]> {
        match &self.inner {
            LiveImpl::Silero {
                was_speaking,
                live_audio,
                ..
            } => (*was_speaking && !live_audio.is_empty()).then_some(live_audio.as_slice()),
            LiveImpl::WebRtc { active, .. } => active.as_deref(),
        }
    }

    pub fn reset(&mut self) {
        match &mut self.inner {
            LiveImpl::Silero {
                detector,
                was_speaking,
                live_audio,
                preroll,
            } => {
                detector.reset();
                *was_speaking = false;
                live_audio.clear();
                preroll.clear();
            }
            LiveImpl::WebRtc {
                buf,
                preroll,
                active,
                voiced,
                quiet,
                ..
            } => {
                buf.clear();
                preroll.clear();
                *active = None;
                *voiced = 0;
                *quiet = 0;
            }
        }
    }
}

/// Partition 16 kHz mono PCM into speech chunks using WebRTC-VAD, bounding
/// each chunk to `max_segment_ms` while preserving exact global `offset_ms`.
pub fn segment_pcm_with_vad(
    pcm_16k: &[f32],
    min_silence_ms: u64,
    max_segment_ms: u64,
) -> Vec<VadChunk> {
    if pcm_16k.is_empty() {
        return Vec::new();
    }
    let min_silence_frames = (min_silence_ms / 20).max(4) as usize;
    let max_samples = ((max_segment_ms.max(1_000) as usize) * SAMPLE_RATE) / 1000;

    let mut vad = webrtc_vad::Vad::new_with_rate_and_mode(
        webrtc_vad::SampleRate::Rate16kHz,
        webrtc_vad::VadMode::Aggressive,
    );
    let mut chunks = Vec::new();
    let mut active: Option<(usize, Vec<f32>)> = None;
    let mut quiet_frames = 0usize;
    let mut voiced_streak = 0usize;

    for (frame_idx, frame) in pcm_16k.chunks(WEBRTC_FRAME).enumerate() {
        let mut i16_buf = [0i16; WEBRTC_FRAME];
        for (dst, &v) in i16_buf.iter_mut().zip(frame.iter()) {
            *dst = (v.clamp(-1.0, 1.0) * 32767.0) as i16;
        }
        let is_voice = if frame.len() == WEBRTC_FRAME {
            vad.is_voice_segment(&i16_buf).unwrap_or(false)
        } else {
            frame.iter().any(|v| v.abs() > 0.02)
        };

        if is_voice {
            voiced_streak += 1;
            quiet_frames = 0;
        } else {
            voiced_streak = 0;
            quiet_frames += 1;
        }

        if active.is_none() && voiced_streak >= 2 {
            let start_frame = frame_idx.saturating_sub(OFFLINE_PREROLL_FRAMES);
            let start_sample = start_frame * WEBRTC_FRAME;
            let pre = pcm_16k[start_sample..frame_idx * WEBRTC_FRAME].to_vec();
            active = Some((start_sample, pre));
        }

        if let Some((start_sample, buf)) = &mut active {
            buf.extend_from_slice(frame);
            if quiet_frames >= min_silence_frames || buf.len() >= max_samples {
                let offset_ms = ((*start_sample as u128 * 1000) / SAMPLE_RATE as u128) as u64;
                let taken = active.take().unwrap().1;
                chunks.push(VadChunk {
                    offset_ms,
                    samples: taken,
                });
                voiced_streak = 0;
                quiet_frames = 0;
            }
        }
    }

    if let Some((start_sample, samples)) = active
        && samples.len() >= WEBRTC_FRAME * 4
    {
        let offset_ms = ((start_sample as u128 * 1000) / SAMPLE_RATE as u128) as u64;
        chunks.push(VadChunk { offset_ms, samples });
    }
    chunks
}

/// Partition pre-recorded 16 kHz mono PCM into speech chunks using Silero VAD
/// when available, falling back to WebRTC-VAD.
pub fn segment_pcm(
    pcm_16k: &[f32],
    silero_model: Option<&Path>,
    min_silence_ms: u64,
    max_segment_ms: u64,
) -> Vec<VadChunk> {
    if pcm_16k.is_empty() {
        return Vec::new();
    }
    if let Some(path) = silero_model
        && path.is_file()
        && let Some(detector) = create_silero(
            path,
            (min_silence_ms as f32 / 1000.0).max(0.15),
            (max_segment_ms as f32 / 1000.0).max(1.0),
        )
    {
        return segment_with_silero(&detector, pcm_16k);
    }
    segment_pcm_with_vad(pcm_16k, min_silence_ms, max_segment_ms)
}

fn segment_with_silero(detector: &VoiceActivityDetector, pcm_16k: &[f32]) -> Vec<VadChunk> {
    let mut chunks = Vec::new();
    for frame in pcm_16k.chunks(SILERO_WINDOW as usize) {
        detector.accept_waveform(frame);
        drain_silero_segments(detector, &mut chunks);
    }
    detector.flush();
    drain_silero_segments(detector, &mut chunks);
    chunks
}

fn drain_silero_segments(detector: &VoiceActivityDetector, chunks: &mut Vec<VadChunk>) {
    while !detector.is_empty() {
        if let Some(seg) = detector.front() {
            let offset_ms = ((seg.start().max(0) as u128 * 1000) / SAMPLE_RATE as u128) as u64;
            let samples = seg.samples().to_vec();
            if !samples.is_empty() {
                chunks.push(VadChunk { offset_ms, samples });
            }
        }
        detector.pop();
    }
}

fn create_silero(
    model_path: &Path,
    min_silence_duration: f32,
    max_speech_duration: f32,
) -> Option<VoiceActivityDetector> {
    let config = VadModelConfig {
        silero_vad: SileroVadModelConfig {
            model: Some(model_path.to_string_lossy().into_owned()),
            threshold: 0.5,
            min_silence_duration,
            min_speech_duration: 0.25,
            window_size: SILERO_WINDOW,
            max_speech_duration,
        },
        sample_rate: SAMPLE_RATE as i32,
        num_threads: 1,
        provider: Some("cpu".into()),
        debug: false,
        ..Default::default()
    };
    VoiceActivityDetector::create(&config, max_speech_duration.max(30.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn voiced_frame(seed_frame: usize) -> Vec<f32> {
        let mut out = vec![0.0f32; WEBRTC_FRAME];
        for (i, sample) in out.iter_mut().enumerate() {
            let t = (seed_frame * WEBRTC_FRAME + i) as f32 / SAMPLE_RATE as f32;
            *sample = 0.4 * (t * 220.0 * std::f32::consts::TAU).sin()
                + 0.25 * (t * 440.0 * std::f32::consts::TAU).sin()
                + 0.15 * (t * 880.0 * std::f32::consts::TAU).sin();
        }
        out
    }

    #[test]
    fn live_vad_falls_back_to_webrtc_when_silero_missing() {
        let mut vad = LiveVad::new(None, 20.0);
        assert!(!vad.is_silero());
        let silence = vec![0.0f32; WEBRTC_FRAME * 10];
        let u = vad.accept(&silence).unwrap();
        assert!(!u.started);
        assert!(u.finalized.is_empty());
        vad.reset();
        assert!(vad.live_audio().is_none());
    }

    #[test]
    fn webrtc_ignores_single_and_double_noisy_frames_without_setting_speaking() {
        let mut vad1 = LiveVad::new(None, 20.0);
        let _ = vad1.accept(&vec![0.0f32; WEBRTC_FRAME * 5]).unwrap();
        let u1 = vad1.accept(&voiced_frame(10)).unwrap();
        assert!(!u1.started);
        assert!(!u1.speaking);
        assert!(u1.finalized.is_empty());
        assert!(vad1.live_audio().is_none());

        let mut vad2 = LiveVad::new(None, 20.0);
        let _ = vad2.accept(&vec![0.0f32; WEBRTC_FRAME * 5]).unwrap();
        let mut two_frames = voiced_frame(20);
        two_frames.extend(voiced_frame(21));
        let u2 = vad2.accept(&two_frames).unwrap();
        assert!(!u2.started);
        assert!(!u2.speaking);
        assert!(u2.finalized.is_empty());
        assert!(vad2.live_audio().is_none());
    }

    #[test]
    fn webrtc_starts_after_debounce_and_finalizes_on_silence() {
        let mut vad = LiveVad::new(None, 20.0);
        let _ = vad.accept(&vec![0.0f32; WEBRTC_FRAME * 5]).unwrap();

        let mut speech = Vec::new();
        for idx in 10..20 {
            speech.extend(voiced_frame(idx));
        }
        let u_start = vad.accept(&speech).unwrap();
        assert!(u_start.started);
        assert!(u_start.speaking);
        assert!(u_start.finalized.is_empty());
        assert!(vad.live_audio().is_some());

        // Exceeds libfvad internal hangover plus 25 quiet frames (500 ms).
        let trailing_silence = vec![0.0f32; WEBRTC_FRAME * 50];
        let u_end = vad.accept(&trailing_silence).unwrap();
        assert!(!u_end.speaking);
        assert_eq!(u_end.finalized.len(), 1);
        assert!(vad.live_audio().is_none());
    }

    #[test]
    fn vad_segmentation_splits_speech_bursts_with_offsets() {
        // 3s silence + 1s tone + 1s silence + 1s tone
        let mut pcm = vec![0.0f32; SAMPLE_RATE * 6];
        for (offset, sample) in pcm[16_000..32_000].iter_mut().enumerate() {
            let t = (16_000 + offset) as f32 / SAMPLE_RATE as f32;
            *sample = 0.4 * (t * 220.0 * std::f32::consts::TAU).sin()
                + 0.25 * (t * 440.0 * std::f32::consts::TAU).sin()
                + 0.15 * (t * 880.0 * std::f32::consts::TAU).sin();
        }
        for (offset, sample) in pcm[48_000..64_000].iter_mut().enumerate() {
            let t = (48_000 + offset) as f32 / SAMPLE_RATE as f32;
            *sample = 0.4 * (t * 240.0 * std::f32::consts::TAU).sin()
                + 0.25 * (t * 480.0 * std::f32::consts::TAU).sin()
                + 0.15 * (t * 960.0 * std::f32::consts::TAU).sin();
        }
        let chunks = segment_pcm_with_vad(&pcm, 480, 25_000);
        assert!(segment_pcm_with_vad(&[], 480, 25_000).is_empty());
        assert!(!chunks.is_empty());
        for c in &chunks {
            assert!(c.samples.len() <= SAMPLE_RATE * 25 + WEBRTC_FRAME);
        }
    }
}
