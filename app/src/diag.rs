//! NanaType's own events (docs/logging.md). Typed fields carry codes and
//! counts; messages go through `nanatype_diag::report!`, which redacts them.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use nanatype_diag::domains::{APP, CHAT, OUTPUT, PLUGIN_LOG, PLUGINS, STICKERS, TWITCH};
use nanatype_diag::{EventDescriptor, FieldDescriptor, Metric, Severity};
use nanatype_plugins::PluginLog;

use crate::windows::WindowKind;

pub static SETTINGS_LOADED: EventDescriptor = EventDescriptor::new(
    APP,
    1,
    "app.settings_loaded",
    Severity::Info,
    // 0 fresh, 1 loaded, 2 migrated, 3 quarantined, 4 newer build.
    &[
        FieldDescriptor::u64("note"),
        FieldDescriptor::u64("from_schema"),
    ],
);
pub static SETTINGS_QUARANTINED: EventDescriptor =
    EventDescriptor::new(APP, 2, "app.settings_quarantined", Severity::Error, &[]);
/// Every error notice the user sees, as shown. The source code identifies the
/// producer, while the byte count helps correlate truncated or abbreviated UI
/// text without storing an unredacted copy.
pub static ERROR_NOTICE: EventDescriptor = EventDescriptor::new(
    APP,
    3,
    "app.error_notice",
    Severity::Warn,
    &[
        FieldDescriptor::u64("source"),
        FieldDescriptor::u64("text_bytes"),
    ],
);
pub static EDIT_FAILED: EventDescriptor = EventDescriptor::new(
    APP,
    4,
    "app.edit_failed",
    Severity::Warn,
    // 0 editor action, 1 source edit, 2 editor bindings, 3 rich edit.
    &[FieldDescriptor::u64("kind")],
);
pub static INPUT_READY: EventDescriptor = EventDescriptor::new(
    APP,
    5,
    "app.input_ready",
    Severity::Info,
    &[FieldDescriptor::u64("since_launch_ms")],
);
/// A system-wide shortcut could not be registered. The action and virtual-key
/// codes are numeric so the event never records the user's shortcut text.
pub static HOTKEY_REGISTER_FAILED: EventDescriptor = EventDescriptor::new(
    APP,
    13,
    "app.hotkey_register_failed",
    Severity::Warn,
    &[
        FieldDescriptor::u64("action"),
        FieldDescriptor::u64("key"),
        FieldDescriptor::u64("error"),
    ],
);
/// A registered system-wide shortcut reached NanaType's hotkey thread.
pub static HOTKEY_TRIGGERED: EventDescriptor = EventDescriptor::new(
    APP,
    14,
    "app.hotkey_triggered",
    Severity::Debug,
    &[FieldDescriptor::u64("action")],
);
/// A shortcut was received, but its target window could not be activated after
/// the bounded foreground retries.
pub static HOTKEY_ACTIVATE_FAILED: EventDescriptor = EventDescriptor::new(
    APP,
    15,
    "app.hotkey_activate_failed",
    Severity::Warn,
    &[
        FieldDescriptor::u64("action"),
        FieldDescriptor::u64("target"),
        FieldDescriptor::u64("attempts"),
    ],
);
pub static WINDOW_VISIBILITY: EventDescriptor = EventDescriptor::new(
    APP,
    6,
    "app.window_visibility",
    Severity::Debug,
    &[
        FieldDescriptor::u64("window"),
        FieldDescriptor::bool("visible"),
        FieldDescriptor::bool("placed"),
        FieldDescriptor::bool("monitors_known"),
    ],
);
pub static DISPLAYS_UNAVAILABLE: EventDescriptor =
    EventDescriptor::new(APP, 7, "app.displays_unavailable", Severity::Warn, &[]);
pub static WATCH_UNAVAILABLE: EventDescriptor =
    EventDescriptor::new(APP, 8, "app.watch_unavailable", Severity::Warn, &[]);
pub static PERSIST_FAILED: EventDescriptor =
    EventDescriptor::new(APP, 9, "app.persist_failed", Severity::Error, &[]);

pub static SPOUT_FAILED: EventDescriptor = EventDescriptor::new(
    OUTPUT,
    1,
    "output.spout_failed",
    Severity::Warn,
    &[FieldDescriptor::u64("window")],
);
pub static WINDOW_OUTPUT: EventDescriptor = EventDescriptor::new(
    OUTPUT,
    2,
    "output.window_status",
    Severity::Info,
    &[FieldDescriptor::u64("window")],
);

pub static STICKER_PREVIEW_FAILED: EventDescriptor =
    EventDescriptor::new(STICKERS, 1, "stickers.preview_failed", Severity::Warn, &[]);
pub static STICKER_FRAME_REBUILD: EventDescriptor =
    EventDescriptor::new(STICKERS, 2, "stickers.frame_rebuild", Severity::Warn, &[]);
pub static STICKER_UPLOAD_FAILED: EventDescriptor =
    EventDescriptor::new(STICKERS, 3, "stickers.upload_failed", Severity::Warn, &[]);

pub static CHAT_PICTURE_FAILED: EventDescriptor =
    EventDescriptor::new(CHAT, 1, "chat.picture_failed", Severity::Debug, &[]);
/// A service's third-party Twitch emote list could not be fetched or read.
pub static TWITCH_EMOTES_FAILED: EventDescriptor = EventDescriptor::new(
    CHAT,
    2,
    "chat.twitch_emotes_failed",
    Severity::Warn,
    // 0 7TV, 1 BTTV, 2 FFZ.
    &[FieldDescriptor::u64("provider")],
);

/// The OBS Spout2 plugin installer could not be downloaded or started.
pub static SPOUT_PLUGIN_FAILED: EventDescriptor =
    EventDescriptor::new(OUTPUT, 6, "output.spout_plugin_failed", Severity::Warn, &[]);

pub static BLIVECHAT_SECRET_FAILED: EventDescriptor = EventDescriptor::new(
    CHAT,
    100,
    "chat.blivechat_secret_failed",
    Severity::Warn,
    // 0 load, 1 store.
    &[FieldDescriptor::u64("op")],
);
pub static LAPLACE_SECRET_FAILED: EventDescriptor = EventDescriptor::new(
    CHAT,
    103,
    "chat.laplace_secret_failed",
    Severity::Warn,
    // 0 load, 1 store.
    &[FieldDescriptor::u64("op")],
);
pub static OBS_SECRET_FAILED: EventDescriptor = EventDescriptor::new(
    OUTPUT,
    5,
    "output.obs_secret_failed",
    Severity::Warn,
    // 0 load, 1 store.
    &[FieldDescriptor::u64("op")],
);

/// One live platform's connection and account, in its own domain. States
/// are codes (see [`Conn`] and [`Account`]); a room, channel, account name or
/// chat line is never recorded.
pub struct Live {
    pub connection: EventDescriptor,
    pub connection_error: EventDescriptor,
    pub account: EventDescriptor,
    pub account_failed: EventDescriptor,
    pub warning: EventDescriptor,
    pub delivery_failed: EventDescriptor,
    /// Chat events received.
    pub chat: Metric,
}

const STATE: &[FieldDescriptor] = &[FieldDescriptor::u64("state")];

macro_rules! live {
    ($name:ident, $domain:expr, $prefix:literal) => {
        pub static $name: Live = Live {
            connection: EventDescriptor::new(
                $domain,
                1,
                concat!($prefix, ".connection"),
                Severity::Info,
                STATE,
            ),
            connection_error: EventDescriptor::new(
                $domain,
                2,
                concat!($prefix, ".connection_error"),
                Severity::Warn,
                &[],
            ),
            account: EventDescriptor::new(
                $domain,
                3,
                concat!($prefix, ".account"),
                Severity::Info,
                STATE,
            ),
            account_failed: EventDescriptor::new(
                $domain,
                4,
                concat!($prefix, ".account_failed"),
                Severity::Warn,
                &[],
            ),
            warning: EventDescriptor::new(
                $domain,
                5,
                concat!($prefix, ".warning"),
                Severity::Warn,
                &[],
            ),
            delivery_failed: EventDescriptor::new(
                $domain,
                6,
                concat!($prefix, ".delivery_failed"),
                Severity::Warn,
                // 0 failed, 1 uncertain.
                STATE,
            ),
            chat: Metric::counter($domain, 50, concat!($prefix, ".chat_events"), "count"),
        };
    };
}

live!(TWITCH_LIVE, TWITCH, "twitch");

/// Connection states shared by every platform.
#[derive(Clone, Copy)]
pub enum Conn {
    Off = 0,
    /// Resolving, waiting for a broadcast or connecting.
    Connecting = 1,
    Connected = 2,
    /// Disconnected or the broadcast ended; the platform may retry.
    Disconnected = 3,
    Error = 4,
    NeedsLogin = 5,
}

/// Account states shared by every platform.
#[derive(Clone, Copy)]
pub enum Account {
    Restoring = 0,
    SignedOut = 1,
    /// A QR code or device code is waiting, or a cookie is unverified.
    Pending = 2,
    Ready = 3,
    Expired = 4,
    Failed = 5,
}

impl Live {
    pub fn connection(&'static self, state: Conn, error: Option<&str>) {
        nanatype_diag::event!(self.connection, state = state as u64);
        if let Some(error) = error {
            nanatype_diag::report!(self.connection_error; "{error}");
        }
    }

    pub fn account(&'static self, state: Account, error: Option<&str>) {
        nanatype_diag::event!(self.account, state = state as u64);
        if let Some(error) = error {
            nanatype_diag::report!(self.account_failed; "{error}");
        }
    }

    pub fn warning(&'static self, code: &str) {
        nanatype_diag::report!(self.warning; "{code}");
    }

    pub fn delivery_failed(&'static self, uncertain: bool) {
        nanatype_diag::event!(self.delivery_failed, state = u64::from(uncertain));
    }

    pub fn chat(&'static self) {
        nanatype_diag::metric!(self.chat);
    }

    fn events(&'static self) -> [&'static EventDescriptor; 6] {
        [
            &self.connection,
            &self.connection_error,
            &self.account,
            &self.account_failed,
            &self.warning,
            &self.delivery_failed,
        ]
    }
}

/// Every event NanaType declares, for the catalog test.
pub fn all_events() -> Vec<&'static EventDescriptor> {
    let mut all = EVENTS.to_vec();
    all.extend(TWITCH_LIVE.events());
    all
}

pub static LOCALE_STRINGS_FAILED: EventDescriptor =
    EventDescriptor::new(APP, 100, "app.locale_strings_failed", Severity::Warn, &[]);
pub static MEDIA_CACHE_FAILED: EventDescriptor =
    EventDescriptor::new(APP, 101, "app.media_cache_failed", Severity::Warn, &[]);
pub static MEDIA_BASE_MISMATCH: EventDescriptor =
    EventDescriptor::new(APP, 102, "app.media_base_mismatch", Severity::Warn, &[]);
pub static TOAST_FAILED: EventDescriptor =
    EventDescriptor::new(APP, 103, "app.toast_failed", Severity::Warn, &[]);
pub static WORKER_UNAVAILABLE: EventDescriptor =
    EventDescriptor::new(APP, 104, "app.worker_unavailable", Severity::Error, &[]);
pub static SHADER_GUARD_FAILED: EventDescriptor =
    EventDescriptor::new(APP, 105, "app.shader_guard_failed", Severity::Warn, &[]);
/// A skin shader stopped at runtime: over the GPU budget, on lost devices,
/// or blocked by the crash guard.
pub static SHADER_DISABLED: EventDescriptor =
    EventDescriptor::new(APP, 106, "app.shader_disabled", Severity::Warn, &[]);
pub static BACKGROUND_UNAVAILABLE: EventDescriptor = EventDescriptor::new(
    PLUGINS,
    100,
    "plugins.background_unavailable",
    Severity::Error,
    &[],
);

/// Lines dropped (by the plugin's per-dispatch budget or the host's rate
/// limit) since this plugin's previous recorded line.
const DROPPED: &[FieldDescriptor] = &[FieldDescriptor::u64("dropped")];

pub static PLUGIN_DEBUG: EventDescriptor =
    EventDescriptor::new(PLUGIN_LOG, 1, "plugin_log.debug", Severity::Debug, DROPPED);
pub static PLUGIN_INFO: EventDescriptor =
    EventDescriptor::new(PLUGIN_LOG, 2, "plugin_log.info", Severity::Info, DROPPED);
pub static PLUGIN_WARN: EventDescriptor =
    EventDescriptor::new(PLUGIN_LOG, 3, "plugin_log.warn", Severity::Warn, DROPPED);
pub static PLUGIN_ERROR: EventDescriptor =
    EventDescriptor::new(PLUGIN_LOG, 4, "plugin_log.error", Severity::Error, DROPPED);

/// Lines one plugin may record per second.
const LINES_PER_SECOND: u32 = 10;

struct Budget {
    window: Instant,
    used: u32,
    dropped: u64,
}

static BUDGETS: LazyLock<Mutex<HashMap<String, Budget>>> = LazyLock::new(Default::default);

/// Record what plugin `id` wrote with `nana.log`: `[id] message`, redacted,
/// at most [`LINES_PER_SECOND`] lines a second. Debug and info lines only
/// with detailed logs.
pub fn plugin_log(id: &str, lines: &[PluginLog], dropped: u32) {
    let mut budgets = BUDGETS.lock().unwrap_or_else(|e| e.into_inner());
    let budget = budgets.entry(id.to_owned()).or_insert(Budget {
        window: Instant::now(),
        used: 0,
        dropped: 0,
    });
    budget.dropped += u64::from(dropped);
    for line in lines {
        let event = match line.level {
            0 => &PLUGIN_DEBUG,
            1 => &PLUGIN_INFO,
            2 => &PLUGIN_WARN,
            _ => &PLUGIN_ERROR,
        };
        if line.level < 2 && !nanatype_diag::verbose() {
            continue;
        }
        if budget.window.elapsed() >= Duration::from_secs(1) {
            budget.window = Instant::now();
            budget.used = 0;
        }
        if budget.used >= LINES_PER_SECOND {
            budget.dropped += 1;
            continue;
        }
        budget.used += 1;
        let dropped = std::mem::take(&mut budget.dropped);
        nanatype_diag::report!(*event, dropped = dropped; "[{id}] {}", line.message);
    }
}

pub static EVENTS: &[&EventDescriptor] = &[
    &PLUGIN_DEBUG,
    &PLUGIN_INFO,
    &PLUGIN_WARN,
    &PLUGIN_ERROR,
    &LOCALE_STRINGS_FAILED,
    &MEDIA_CACHE_FAILED,
    &MEDIA_BASE_MISMATCH,
    &TOAST_FAILED,
    &WORKER_UNAVAILABLE,
    &SHADER_GUARD_FAILED,
    &SHADER_DISABLED,
    &BACKGROUND_UNAVAILABLE,
    &SETTINGS_LOADED,
    &SETTINGS_QUARANTINED,
    &ERROR_NOTICE,
    &EDIT_FAILED,
    &INPUT_READY,
    &HOTKEY_REGISTER_FAILED,
    &HOTKEY_TRIGGERED,
    &HOTKEY_ACTIVATE_FAILED,
    &WINDOW_VISIBILITY,
    &DISPLAYS_UNAVAILABLE,
    &WATCH_UNAVAILABLE,
    &PERSIST_FAILED,
    &SPOUT_FAILED,
    &WINDOW_OUTPUT,
    &OBS_SECRET_FAILED,
    &SPOUT_PLUGIN_FAILED,
    &STICKER_PREVIEW_FAILED,
    &STICKER_FRAME_REBUILD,
    &STICKER_UPLOAD_FAILED,
    &CHAT_PICTURE_FAILED,
    &TWITCH_EMOTES_FAILED,
    &BLIVECHAT_SECRET_FAILED,
    &LAPLACE_SECRET_FAILED,
];

/// A window's code in event fields.
pub fn window(kind: WindowKind) -> u64 {
    kind.diag_code()
}

fn gpu_adapter_source(choice: &crate::scheduling::GpuChoice) -> &'static str {
    if choice.external {
        "env"
    } else if choice.applied.is_some() {
        "setting"
    } else {
        "auto"
    }
}

/// The facts every session log starts with. Called once settings are
/// loaded; nothing here identifies the user.
pub fn session_info(settings: &nanatype_settings::Settings, locale: &str) {
    use crate::UPDATES;
    nanatype_diag::set_session_info("edition", "standalone");
    nanatype_diag::set_session_info("features", format!("updates={UPDATES}"));
    nanatype_diag::set_session_info(
        "os",
        format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
    );
    nanatype_diag::set_session_info("locale", locale);
    nanatype_diag::set_session_info("skin", settings.skin.id.as_str());
    nanatype_diag::set_session_info("verbose", nanatype_diag::verbose().to_string());
    if cfg!(windows) {
        let choice = crate::scheduling::gpu_choice();
        nanatype_diag::set_session_info(
            "gpu.adapters",
            if choice.adapters.is_empty() {
                "none".to_owned()
            } else {
                choice.adapters.join(", ")
            },
        );
        nanatype_diag::set_session_info(
            "gpu.adapter_setting",
            settings
                .performance
                .gpu_adapter
                .as_deref()
                .unwrap_or("auto"),
        );
        nanatype_diag::set_session_info("gpu.adapter_source", gpu_adapter_source(&choice));
    }
}

#[cfg(test)]
mod tests {
    use super::gpu_adapter_source;
    use crate::scheduling::GpuChoice;

    #[test]
    fn gpu_adapter_source_distinguishes_env_setting_and_auto() {
        assert_eq!(
            gpu_adapter_source(&GpuChoice {
                adapters: vec!["GPU A".into()],
                applied: Some("GPU A".into()),
                external: true,
            }),
            "env"
        );
        assert_eq!(
            gpu_adapter_source(&GpuChoice {
                adapters: vec!["GPU A".into()],
                applied: Some("GPU A".into()),
                external: false,
            }),
            "setting"
        );
        assert_eq!(gpu_adapter_source(&GpuChoice::default()), "auto");
    }
}
