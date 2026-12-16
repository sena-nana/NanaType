//! Microphone lifetime and recognition are independent of application windows.
mod capture;
pub mod catalog;
pub mod config;
pub mod controller;
pub mod diag;
pub mod download;
pub mod engine;
mod native;
pub mod perf;
pub mod style;
pub mod textmatch;
pub mod types;
pub mod vad;
pub mod web_bridge;
mod worker;

pub use config::{
    DEFAULT_SPEECH_VOCAB_LIMIT, MAX_SPEECH_HOTWORDS, MAX_SPEECH_REPLACEMENTS,
    MAX_SPEECH_VOCAB_LIMIT, MIN_SPEECH_VOCAB_LIMIT, SpeechBackend, SpeechConfig,
    SpeechDownloadSource, SpeechLoadProfile, SpeechMode, SpeechModelPreset, SpeechStyleConfig,
};
use std::path::PathBuf;
use std::sync::{
    Arc, Mutex, RwLock,
    atomic::{AtomicBool, Ordering},
};
use std::time::Instant;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    pub key: &'static str,
    pub detail: String,
}
impl Error {
    pub fn key(key: &'static str) -> Self {
        Self {
            key,
            detail: String::new(),
        }
    }
    pub(crate) fn detail(key: &'static str, e: impl std::fmt::Display) -> Self {
        Self {
            key,
            detail: e.to_string(),
        }
    }
}
pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backend {
    System,
    Local,
    Web,
}
#[derive(Debug, Clone)]
pub enum Event {
    Downloading(download::DownloadProgress),
    WebBridge(String),
    Ready(Backend),
    Pending(u64),
    Partial(u64, String),
    Final(u64, String),
    Stopped,
    Error(Error),
}
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Inventory {
    pub devices: Vec<String>,
    pub system_languages: Vec<String>,
}

/// Updated before posting events, also consulted by the auto-send boundary.
#[derive(Debug, Clone, Copy, Default)]
pub struct Activity {
    pub last_voice: Option<Instant>,
    pub speaking: bool,
    pub pending: usize,
}
pub(crate) type Deliver = Arc<dyn Fn(u64, Event) + Send + Sync>;

pub struct Service {
    deliver: Deliver,
    cancel: Arc<AtomicBool>,
    activity: Arc<Mutex<Activity>>,
    web_wake: Arc<Mutex<Option<Arc<polling::Poller>>>>,
}
fn panic_detail(payload: Box<dyn std::any::Any + Send>) -> String {
    payload
        .downcast_ref::<&str>()
        .copied()
        .map(ToOwned::to_owned)
        .or_else(|| payload.downcast::<String>().ok().map(|s| *s))
        .unwrap_or_else(|| "speech worker panicked".to_owned())
}

impl Service {
    pub fn new(deliver: impl Fn(u64, Event) + Send + Sync + 'static) -> Self {
        Self {
            deliver: Arc::new(deliver),
            cancel: Arc::new(AtomicBool::new(false)),
            activity: Arc::new(Mutex::new(Activity::default())),
            web_wake: Arc::new(Mutex::new(None)),
        }
    }
    pub fn start(
        &mut self,
        settings: SpeechConfig,
        fallback_proxy: String,
        language: String,
        data_dir: PathBuf,
        style: Arc<RwLock<style::SpeechStyleProfile>>,
        generation: u64,
    ) {
        self.stop();
        self.cancel = Arc::new(AtomicBool::new(false));
        self.activity = Arc::new(Mutex::new(Activity::default()));
        self.web_wake = Arc::new(Mutex::new(None));
        let cancel = self.cancel.clone();
        let activity = self.activity.clone();
        let web_wake = self.web_wake.clone();
        let deliver = self.deliver.clone();
        let failure = deliver.clone();
        if let Err(e) = std::thread::Builder::new()
            .name("nanatype-speech".into())
            .spawn(move || {
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    worker::run(worker::RunContext {
                        settings,
                        fallback_proxy,
                        language,
                        data_dir,
                        style,
                        generation,
                        cancel: &cancel,
                        activity: &activity,
                        web_wake: &web_wake,
                        deliver: &deliver,
                    })
                }))
                .unwrap_or_else(|payload| {
                    Err(Error::detail("speech-system-error", panic_detail(payload)))
                });
                match result {
                    Ok(()) => {
                        if !cancel.load(Ordering::Acquire) {
                            cancel.store(true, Ordering::Release);
                            deliver(generation, Event::Stopped);
                        }
                    }
                    Err(e) => {
                        if !cancel.load(Ordering::Acquire) {
                            if e.detail.is_empty() {
                                nanatype_diag::report!(diag::ERROR, has_detail = false; "{}", e.key);
                            } else {
                                nanatype_diag::report!(diag::ERROR, has_detail = true; "{}: {}", e.key, e.detail);
                            }
                            cancel.store(true, Ordering::Release);
                            deliver(generation, Event::Error(e));
                        }
                    }
                }
            })
        {
            failure(
                generation,
                Event::Error(Error::detail("speech-system-error", e)),
            );
        }
    }
    /// Non-blocking: capture notices cancellation independently of inference.
    pub fn stop(&self) {
        self.cancel.store(true, Ordering::Release);
        if let Some(poller) = self
            .web_wake
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
        {
            let _ = poller.notify();
        }
    }
    pub fn stopped(&self) -> bool {
        self.cancel.load(Ordering::Acquire)
    }
    pub fn activity(&self) -> Activity {
        *self.activity.lock().unwrap_or_else(|e| e.into_inner())
    }
}
impl Drop for Service {
    fn drop(&mut self) {
        self.stop();
    }
}

pub fn inventory() -> Inventory {
    let (devices, skipped) = std::panic::catch_unwind(capture::devices).unwrap_or_else(|payload| {
        nanatype_diag::report!(diag::INVENTORY_FAILED; "{}", panic_detail(payload));
        (Vec::new(), 0)
    });
    let system_languages = native::languages();
    nanatype_diag::event!(
        diag::INVENTORY,
        devices = devices.len() as u64,
        languages = system_languages.len() as u64,
        skipped = skipped as u64
    );
    Inventory {
        devices,
        system_languages,
    }
}

pub fn local_languages_for(preset: SpeechModelPreset) -> Vec<(String, String)> {
    match preset {
        SpeechModelPreset::SenseVoiceInt8 => [
            ("zh-CN", "中文"),
            ("en-US", "English"),
            ("ja-JP", "日本語"),
            ("ko-KR", "한국어"),
            ("yue", "粵語"),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect(),
        SpeechModelPreset::WhisperBaseInt8 | SpeechModelPreset::Qwen3AsrInt8 => [
            ("zh-CN", "中文 (普通话/方言)"),
            ("en-US", "English"),
            ("ja-JP", "日本語"),
            ("ko-KR", "한국어"),
            ("yue", "粵語"),
            ("fr-FR", "Français"),
            ("de-DE", "Deutsch"),
            ("es-ES", "Español"),
            ("ru-RU", "Русский"),
            ("pt-PT", "Português"),
            ("it-IT", "Italiano"),
            ("ar", "العربية"),
            ("hi", "हिन्दी"),
            ("id", "Bahasa Indonesia"),
            ("ms", "Bahasa Melayu"),
            ("th", "ไทย"),
            ("vi", "Tiếng Việt"),
            ("tl", "Filipino"),
            ("tr", "Türkçe"),
            ("nl", "Nederlands"),
            ("pl", "Polski"),
            ("sv", "Svenska"),
            ("da", "Dansk"),
            ("fi", "Suomi"),
            ("el", "Ελληνικά"),
            ("cs", "Čeština"),
            ("ro", "Română"),
            ("hu", "Magyar"),
            ("uk", "Українська"),
            ("fa", "فارسی"),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect(),
    }
}
