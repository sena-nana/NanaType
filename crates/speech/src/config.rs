//! Plain configuration value types for `nanatype-speech` (decoupled from `nanatype-settings`).

pub const DEFAULT_SPEECH_VOCAB_LIMIT: usize = 200;
pub const MIN_SPEECH_VOCAB_LIMIT: usize = 20;
pub const MAX_SPEECH_VOCAB_LIMIT: usize = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SpeechBackend {
    #[default]
    Auto,
    System,
    Local,
    Web,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SpeechMode {
    #[default]
    Manual,
    Auto,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SpeechModelPreset {
    #[default]
    SenseVoiceInt8,
    WhisperBaseInt8,
    Qwen3AsrInt8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SpeechDownloadSource {
    #[default]
    Auto,
    ChinaMirror,
    Direct,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SpeechLoadProfile {
    #[default]
    Eco,
    Balanced,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpeechStyleConfig {
    pub enabled: bool,
    pub learn_from_edits: bool,
    pub learn_from_text: bool,
    pub learn_from_history: bool,
    pub clean_fillers: bool,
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpeechConfig {
    pub backend: SpeechBackend,
    pub mode: SpeechMode,
    pub preset: SpeechModelPreset,
    pub load_profile: SpeechLoadProfile,
    pub device: Option<String>,
    pub language: Option<String>,
    pub silence_seconds: u32,
    pub download_source: SpeechDownloadSource,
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
