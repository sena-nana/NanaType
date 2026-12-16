//! Shared speech configuration types decoupled from persistent settings storage.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

pub const MAX_SPEECH_HOTWORDS: usize = 128;
pub const MAX_SPEECH_REPLACEMENTS: usize = 256;
pub const DEFAULT_SPEECH_VOCAB_LIMIT: usize = 200;
pub const MIN_SPEECH_VOCAB_LIMIT: usize = 20;
pub const MAX_SPEECH_VOCAB_LIMIT: usize = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpeechBackend {
    #[default]
    Auto,
    System,
    Local,
    Web,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpeechMode {
    #[default]
    Manual,
    Auto,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpeechModelPreset {
    #[default]
    SenseVoiceInt8,
    WhisperBaseInt8,
    Qwen3AsrInt8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpeechDownloadSource {
    #[default]
    Auto,
    ChinaMirror,
    Direct,
}

fn deserialize_speech_preset<'de, D>(deserializer: D) -> Result<SpeechModelPreset, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let raw = Option::<String>::deserialize(deserializer)?;
    Ok(match raw.as_deref() {
        Some("whisper_base_int8") => SpeechModelPreset::WhisperBaseInt8,
        Some("qwen3_asr_int8") => SpeechModelPreset::Qwen3AsrInt8,
        // Legacy "custom_whisper" and unknown presets fall back cleanly to the default preset.
        _ => SpeechModelPreset::SenseVoiceInt8,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpeechLoadProfile {
    #[default]
    Eco,
    Balanced,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SpeechStyleConfig {
    pub enabled: bool,
    pub learn_from_edits: bool,
    /// Continuously learn vocabulary & punctuation style from sent text even when voice input and TTS are off.
    pub learn_from_text: bool,
    pub learn_from_history: bool,
    pub clean_fillers: bool,
    /// `None` follows the pattern mined from the user's own history lines.
    pub strip_trailing_period: Option<bool>,
    pub max_vocab_size: usize,
    pub custom_hotwords: Vec<String>,
    pub custom_replacements: Vec<(String, String)>,
}

impl Default for SpeechStyleConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            learn_from_edits: true,
            learn_from_text: true,
            learn_from_history: true,
            clean_fillers: true,
            strip_trailing_period: None,
            max_vocab_size: DEFAULT_SPEECH_VOCAB_LIMIT,
            custom_hotwords: Vec::new(),
            custom_replacements: Vec::new(),
        }
    }
}

impl SpeechStyleConfig {
    /// Normalize bounds and deduplicate hotwords/replacements, returning `true` when mutated.
    pub fn sanitize(&mut self) -> bool {
        let mut dirty = false;
        let mut seen_hotwords = BTreeSet::new();
        let before_hw = self.custom_hotwords.len();
        self.custom_hotwords = self
            .custom_hotwords
            .iter()
            .filter_map(|w| {
                let trimmed: String = w.trim().chars().take(64).collect();
                if trimmed.is_empty() || !seen_hotwords.insert(trimmed.clone()) {
                    None
                } else {
                    Some(trimmed)
                }
            })
            .take(MAX_SPEECH_HOTWORDS)
            .collect();
        if self.custom_hotwords.len() != before_hw {
            dirty = true;
        }

        let mut seen_keys = BTreeSet::new();
        let before_rep = self.custom_replacements.len();
        self.custom_replacements = self
            .custom_replacements
            .iter()
            .filter_map(|(from, to)| {
                let k: String = from.trim().chars().take(64).collect();
                let v: String = to.trim().chars().take(64).collect();
                if k.is_empty() || k == v || !seen_keys.insert(k.clone()) {
                    None
                } else {
                    Some((k, v))
                }
            })
            .take(MAX_SPEECH_REPLACEMENTS)
            .collect();
        if self.custom_replacements.len() != before_rep {
            dirty = true;
        }

        let clamped = self
            .max_vocab_size
            .clamp(MIN_SPEECH_VOCAB_LIMIT, MAX_SPEECH_VOCAB_LIMIT);
        if self.max_vocab_size != clamped {
            self.max_vocab_size = clamped;
            dirty = true;
        }
        dirty
    }
}

/// Preferences only: microphone activation is deliberately never persisted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SpeechConfig {
    pub backend: SpeechBackend,
    pub mode: SpeechMode,
    #[serde(deserialize_with = "deserialize_speech_preset")]
    pub preset: SpeechModelPreset,
    pub load_profile: SpeechLoadProfile,
    /// None follows the default input device.
    pub device: Option<String>,
    /// None follows the interface language; "auto" uses local language detection.
    pub language: Option<String>,
    pub silence_seconds: u32,
    pub download_source: SpeechDownloadSource,
    /// Optional explicit proxy URL (`http://...`, `socks5://...`) or GitHub mirror prefix (`https://.../`).
    pub download_proxy: String,
    pub style: SpeechStyleConfig,
}

impl Default for SpeechConfig {
    fn default() -> Self {
        Self {
            backend: SpeechBackend::Auto,
            mode: SpeechMode::Manual,
            preset: SpeechModelPreset::default(),
            load_profile: SpeechLoadProfile::default(),
            device: None,
            language: None,
            silence_seconds: 3,
            download_source: SpeechDownloadSource::default(),
            download_proxy: String::new(),
            style: SpeechStyleConfig::default(),
        }
    }
}

impl SpeechConfig {
    /// Normalize bounds and nested style settings, returning `true` when mutated.
    pub fn sanitize(&mut self) -> bool {
        let mut dirty = false;
        let clamped_silence = self.silence_seconds.clamp(1, 10);
        if self.silence_seconds != clamped_silence {
            self.silence_seconds = clamped_silence;
            dirty = true;
        }
        if self.language.as_ref().is_some_and(|v| {
            v.is_empty()
                || v.len() > 64
                || !v.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        }) {
            self.language = None;
            dirty = true;
        }
        let next_proxy: String = self.download_proxy.trim().chars().take(512).collect();
        if self.download_proxy != next_proxy {
            self.download_proxy = next_proxy;
            dirty = true;
        }
        dirty |= self.style.sanitize();
        dirty
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_or_unknown_preset_falls_back_to_sense_voice() {
        let legacy: SpeechConfig = serde_json::from_str(r#"{"preset":"custom_whisper"}"#).unwrap();
        assert_eq!(legacy.preset, SpeechModelPreset::SenseVoiceInt8);
        let qwen: SpeechConfig = serde_json::from_str(r#"{"preset":"qwen3_asr_int8"}"#).unwrap();
        assert_eq!(qwen.preset, SpeechModelPreset::Qwen3AsrInt8);
    }

    #[test]
    fn sanitize_clamps_bounds_and_dedups_style_entries() {
        let mut cfg = SpeechConfig {
            silence_seconds: 99,
            language: Some("invalid lang!".into()),
            download_proxy: "  http://127.0.0.1:7890  ".into(),
            style: SpeechStyleConfig {
                max_vocab_size: 2,
                custom_hotwords: vec![" alpha ".into(), "alpha".into(), "".into()],
                custom_replacements: vec![
                    ("same".into(), "same".into()),
                    (" foo ".into(), " bar ".into()),
                    ("foo".into(), "baz".into()),
                ],
                ..SpeechStyleConfig::default()
            },
            ..SpeechConfig::default()
        };
        assert!(cfg.sanitize());
        assert_eq!(cfg.silence_seconds, 10);
        assert_eq!(cfg.language, None);
        assert_eq!(cfg.download_proxy, "http://127.0.0.1:7890");
        assert_eq!(cfg.style.max_vocab_size, MIN_SPEECH_VOCAB_LIMIT);
        assert_eq!(cfg.style.custom_hotwords, vec!["alpha"]);
        assert_eq!(
            cfg.style.custom_replacements,
            vec![("foo".to_owned(), "bar".to_owned())]
        );
    }
}
