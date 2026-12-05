//! Unified local ASR engine wrapping SenseVoice (INT8), Whisper Base (INT8),
//! and Qwen3-ASR (0.6B INT8) behind a single CPU-bounded interface.

use std::path::Path;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use sherpa_onnx::{
    OfflineModelConfig, OfflineQwen3ASRModelConfig, OfflineRecognizer, OfflineRecognizerConfig,
    OfflineSenseVoiceModelConfig, OfflineWhisperModelConfig,
};

pub use crate::types::SAMPLE_RATE;
use crate::{
    Error, Result,
    catalog::ModelPaths,
    types::{TimedSegment, TimedWord, is_punct, merge_token_spans},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecognitionOutput {
    pub text: String,
    pub segments: Vec<TimedSegment>,
}

#[derive(Debug, Clone)]
pub struct EngineSpec {
    pub paths: ModelPaths,
    pub language: String,
    pub threads: i32,
    pub initial_hotwords: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelKind {
    SenseVoice,
    Whisper,
    Qwen3Asr,
}

pub struct LocalRecognizer {
    kind: ModelKind,
    recognizer: OfflineRecognizer,
}

impl LocalRecognizer {
    pub fn kind(&self) -> ModelKind {
        self.kind
    }

    pub fn load(spec: &EngineSpec) -> Result<Self> {
        match &spec.paths {
            ModelPaths::SenseVoice { model, tokens } => {
                let sv_lang = map_sense_voice_language(&spec.language);
                let config = OfflineRecognizerConfig {
                    model_config: OfflineModelConfig {
                        sense_voice: OfflineSenseVoiceModelConfig {
                            model: Some(path_str(model)),
                            language: Some(sv_lang.to_owned()),
                            use_itn: true,
                        },
                        tokens: Some(path_str(tokens)),
                        num_threads: spec.threads.max(1),
                        provider: Some("cpu".into()),
                        debug: false,
                        ..Default::default()
                    },
                    ..Default::default()
                };
                let recognizer = OfflineRecognizer::create(&config)
                    .ok_or_else(|| Error::key("speech-model-invalid"))?;
                Ok(Self {
                    kind: ModelKind::SenseVoice,
                    recognizer,
                })
            }
            ModelPaths::Whisper {
                encoder,
                decoder,
                tokens,
            } => {
                let whisper_lang = map_whisper_language(&spec.language);
                let config = OfflineRecognizerConfig {
                    model_config: OfflineModelConfig {
                        whisper: OfflineWhisperModelConfig {
                            encoder: Some(path_str(encoder)),
                            decoder: Some(path_str(decoder)),
                            language: (!whisper_lang.is_empty()).then_some(whisper_lang),
                            task: Some("transcribe".into()),
                            ..Default::default()
                        },
                        tokens: Some(path_str(tokens)),
                        num_threads: spec.threads.max(1),
                        provider: Some("cpu".into()),
                        debug: false,
                        ..Default::default()
                    },
                    ..Default::default()
                };
                let recognizer = OfflineRecognizer::create(&config)
                    .ok_or_else(|| Error::key("speech-model-invalid"))?;
                Ok(Self {
                    kind: ModelKind::Whisper,
                    recognizer,
                })
            }
            ModelPaths::Qwen3Asr {
                conv_frontend,
                encoder,
                decoder,
                tokenizer,
            } => {
                let config = OfflineRecognizerConfig {
                    model_config: OfflineModelConfig {
                        qwen3_asr: OfflineQwen3ASRModelConfig {
                            conv_frontend: Some(path_str(conv_frontend)),
                            encoder: Some(path_str(encoder)),
                            decoder: Some(path_str(decoder)),
                            tokenizer: Some(path_str(tokenizer)),
                            hotwords: spec.initial_hotwords.clone(),
                            ..Default::default()
                        },
                        num_threads: spec.threads.max(1),
                        provider: Some("cpu".into()),
                        debug: false,
                        ..Default::default()
                    },
                    ..Default::default()
                };
                let recognizer = OfflineRecognizer::create(&config)
                    .ok_or_else(|| Error::key("speech-model-invalid"))?;
                Ok(Self {
                    kind: ModelKind::Qwen3Asr,
                    recognizer,
                })
            }
        }
    }

    pub fn transcribe_chunk(
        &self,
        pcm_16k: &[f32],
        offset_ms: u64,
        hotwords_or_prompt: Option<&str>,
        with_timestamps: bool,
        cancel: &Arc<AtomicBool>,
    ) -> Result<RecognitionOutput> {
        if cancel.load(Ordering::Acquire) {
            return Ok(RecognitionOutput {
                text: String::new(),
                segments: Vec::new(),
            });
        }
        let duration_ms = ((pcm_16k.len() as u128 * 1000) / SAMPLE_RATE as u128).max(120) as u64;
        let mut audio = pcm_16k.to_vec();
        if audio.len() < SAMPLE_RATE / 2 {
            audio.resize(SAMPLE_RATE / 2, 0.0);
        }
        let stream = self.recognizer.create_stream();
        if self.kind == ModelKind::Qwen3Asr
            && let Some(hw) = hotwords_or_prompt.filter(|s| !s.trim().is_empty())
        {
            stream.set_option("hotwords", hw);
        }
        stream.accept_waveform(SAMPLE_RATE as i32, &audio);
        self.recognizer.decode(&stream);
        let Some(res) = stream.get_result() else {
            return Ok(RecognitionOutput {
                text: String::new(),
                segments: Vec::new(),
            });
        };
        let clean_text = strip_control_tags(&res.text);
        if clean_text.is_empty() {
            return Ok(RecognitionOutput {
                text: String::new(),
                segments: Vec::new(),
            });
        }
        let segments = if with_timestamps {
            let words = extract_sherpa_words(
                &res.tokens,
                res.timestamps.as_deref(),
                res.durations.as_deref(),
                offset_ms,
            )
            .filter(|w| !w.is_empty())
            .unwrap_or_else(|| {
                synthesize_timed_words(&clean_text, offset_ms, offset_ms + duration_ms)
            });
            vec![TimedSegment {
                start_ms: offset_ms,
                end_ms: offset_ms + duration_ms,
                text: clean_text.clone(),
                words,
            }]
        } else {
            Vec::new()
        };
        Ok(RecognitionOutput {
            text: clean_text,
            segments,
        })
    }
}

fn path_str(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

pub fn map_sense_voice_language(tag: &str) -> &'static str {
    let lower = tag.trim().to_ascii_lowercase();
    if lower == "auto" || lower.is_empty() {
        return "auto";
    }
    if lower == "yue" || lower == "zh-hk" || lower == "zh-yue" {
        return "yue";
    }
    match lower.split('-').next().unwrap_or("") {
        "zh" => "zh",
        "en" => "en",
        "ja" => "ja",
        "ko" => "ko",
        "yue" => "yue",
        _ => "auto",
    }
}

/// Whisper takes a bare ISO 639-1 code; empty means detect the language.
pub fn map_whisper_language(tag: &str) -> String {
    let lower = tag.trim().to_ascii_lowercase();
    if lower == "auto" || lower.is_empty() {
        return String::new();
    }
    if lower == "yue" || lower == "zh-hk" || lower == "zh-yue" {
        return "zh".to_owned();
    }
    match lower.split(['-', '_']).next().unwrap_or("") {
        "" | "auto" => String::new(),
        code if code.len() <= 3 && code.bytes().all(|b| b.is_ascii_alphabetic()) => code.to_owned(),
        _ => String::new(),
    }
}

/// Remove SenseVoice rich-transcription tags such as `<|zh|>`, `<|NEUTRAL|>`,
/// `<|Speech|>`, `<|withitn|>` if present in decoded output.
pub fn strip_control_tags(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(start) = rest.find("<|") {
        out.push_str(&rest[..start]);
        if let Some(end) = rest[start + 2..].find("|>") {
            rest = &rest[start + 2 + end + 2..];
        } else {
            out.push_str(&rest[start..]);
            rest = "";
            break;
        }
    }
    out.push_str(rest);
    out.trim().to_owned()
}

fn extract_sherpa_words(
    tokens: &[String],
    timestamps: Option<&[f32]>,
    durations: Option<&[f32]>,
    offset_ms: u64,
) -> Option<Vec<TimedWord>> {
    let ts = timestamps?;
    if tokens.is_empty() || ts.len() != tokens.len() {
        return None;
    }
    let mut raw = Vec::with_capacity(tokens.len());
    for (idx, (tok, &t_sec)) in tokens.iter().zip(ts.iter()).enumerate() {
        let clean = strip_control_tags(tok);
        if clean.is_empty() {
            continue;
        }
        let t0 = offset_ms + (t_sec.max(0.0) * 1000.0).round() as u64;
        let dur_ms = durations
            .and_then(|d| d.get(idx))
            .copied()
            .filter(|&d| d > 0.0)
            .map(|d| (d * 1000.0).round() as u64)
            .or_else(|| {
                ts.get(idx + 1)
                    .map(|&next| ((next - t_sec).max(0.02) * 1000.0).round() as u64)
            })
            .unwrap_or(80)
            .max(20);
        // Preserve leading space convention (`▁` or space) so ASCII subwords join cleanly.
        let normalized = clean.replace('▁', " ");
        raw.push((normalized, t0, t0 + dur_ms));
    }
    if raw.is_empty() {
        return None;
    }
    Some(merge_token_spans(&raw))
}

/// Distribute `[start_ms, end_ms]` proportionally across ASCII words and CJK/Kana
/// characters for engines (like Qwen3-ASR) that emit text without token timestamps.
pub fn synthesize_timed_words(text: &str, start_ms: u64, end_ms: u64) -> Vec<TimedWord> {
    let units = split_timed_units(text);
    if units.is_empty() {
        return Vec::new();
    }
    let span = end_ms.saturating_sub(start_ms).max(units.len() as u64 * 20);
    let weights: Vec<u64> = units
        .iter()
        .map(|u| {
            let core = u.chars().filter(|c| !is_punct(*c)).count() as u64;
            core.max(1)
        })
        .collect();
    let total_weight: u64 = weights.iter().sum::<u64>().max(1);

    let mut out = Vec::with_capacity(units.len());
    let mut acc_weight = 0u64;
    let mut prev_end = start_ms;
    for (idx, (unit, weight)) in units.into_iter().zip(weights).enumerate() {
        let w0 = if idx == 0 { start_ms } else { prev_end };
        acc_weight += weight;
        let target_end = start_ms + (span * acc_weight) / total_weight;
        let w1 = target_end.max(w0 + 20);
        prev_end = w1;
        out.push(TimedWord {
            text: unit,
            start_ms: w0,
            end_ms: w1,
        });
    }
    out
}

fn split_timed_units(text: &str) -> Vec<String> {
    let mut units: Vec<String> = Vec::new();
    let mut ascii_buf = String::new();

    for ch in text.chars() {
        if ch.is_whitespace() {
            if !ascii_buf.is_empty() {
                units.push(std::mem::take(&mut ascii_buf));
            }
            continue;
        }
        if ch.is_ascii_alphanumeric() || ch == '\'' || ch == '-' {
            ascii_buf.push(ch);
            continue;
        }
        if !ascii_buf.is_empty() {
            units.push(std::mem::take(&mut ascii_buf));
        }
        if is_punct(ch) {
            if let Some(last) = units.last_mut() {
                last.push(ch);
            } else {
                units.push(ch.to_string());
            }
        } else {
            units.push(ch.to_string());
        }
    }
    if !ascii_buf.is_empty() {
        units.push(ascii_buf);
    }
    units
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_sense_voice_metadata_tags() {
        assert_eq!(
            strip_control_tags("<|zh|><|NEUTRAL|><|Speech|><|withitn|>你好世界！"),
            "你好世界！"
        );
        assert_eq!(strip_control_tags("  hello world  "), "hello world");
    }

    #[test]
    fn maps_sense_voice_languages_and_synthesizes_word_spans() {
        assert_eq!(map_sense_voice_language("zh-CN"), "zh");
        assert_eq!(map_sense_voice_language("zh-HK"), "yue");
        assert_eq!(map_sense_voice_language("ja-JP"), "ja");
        assert_eq!(map_sense_voice_language("auto"), "auto");

        assert_eq!(map_whisper_language("zh-CN"), "zh");
        assert_eq!(map_whisper_language("en-US"), "en");
        assert_eq!(map_whisper_language("ja-JP"), "ja");
        assert_eq!(map_whisper_language("yue"), "zh");
        assert_eq!(map_whisper_language("auto"), "");
        assert_eq!(map_whisper_language(""), "");

        let words = synthesize_timed_words("Hello，世界!", 1000, 2000);
        assert_eq!(
            words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>(),
            vec!["Hello，", "世", "界!"]
        );
        assert_eq!(words.first().unwrap().start_ms, 1000);
        assert!(words.last().unwrap().end_ms >= 2000);
        for pair in words.windows(2) {
            assert!(pair[0].end_ms <= pair[1].start_ms);
        }
    }
}
