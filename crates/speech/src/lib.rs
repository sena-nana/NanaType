//! Microphone lifetime and recognition are independent of application windows.
mod capture;
pub mod controller;
pub mod diag;
pub mod model;
mod native;
mod worker;

use nanatype_settings::SpeechSettings;
use std::sync::{
    Arc, Mutex,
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
}
#[derive(Debug, Clone)]
pub enum Event {
    Ready(Backend),
    Pending(u64),
    Partial(u64, String),
    Final(u64, String),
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
        }
    }
    pub fn start(&mut self, settings: SpeechSettings, language: String, generation: u64) {
        self.stop();
        self.cancel = Arc::new(AtomicBool::new(false));
        self.activity = Arc::new(Mutex::new(Activity::default()));
        let cancel = self.cancel.clone();
        let activity = self.activity.clone();
        let deliver = self.deliver.clone();
        let failure = deliver.clone();
        if let Err(e) = std::thread::Builder::new()
            .name("nanatype-speech".into())
            .spawn(move || {
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    worker::run(settings, language, generation, &cancel, &activity, &deliver)
                }))
                .unwrap_or_else(|payload| {
                    Err(Error::detail("speech-system-error", panic_detail(payload)))
                });
                if let Err(e) = result
                    && !cancel.load(Ordering::Acquire)
                {
                    if e.detail.is_empty() {
                        nanatype_diag::report!(diag::ERROR, has_detail = false; "{}", e.key);
                    } else {
                        nanatype_diag::report!(diag::ERROR, has_detail = true; "{}: {}", e.key, e.detail);
                    }
                    cancel.store(true, Ordering::Release);
                    deliver(generation, Event::Error(e));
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
pub fn local_languages() -> Vec<(String, String)> {
    (0..=whisper_rs::get_lang_max_id())
        .filter_map(|id| {
            Some((
                whisper_rs::get_lang_str(id)?.to_string(),
                whisper_rs::get_lang_str_full(id)?.to_string(),
            ))
        })
        .collect()
}
