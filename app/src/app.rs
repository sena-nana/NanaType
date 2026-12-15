//! Application coordinator and domain message router.

pub mod appearance;
mod archive;
pub mod backup;
pub mod blive_feeds;
mod chat;
pub mod draft;
mod editor;
mod fonts;
pub mod integrations;
mod live;
pub mod lyrics;
pub mod media;
pub mod obs;
mod packages;
pub mod script;
mod secret;
pub mod session;
pub mod shell;
mod skins;
pub mod speech;
mod startup;
mod stickers;
mod system;
pub mod tts;
pub mod twitch;
#[cfg(feature = "updates")]
pub mod update;
mod window;

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use crate::i18n::Locale;
use crate::locale_of;
use nana_ui::{RuntimeProgramContext, RuntimeProgramUpdate};
use nana_ui_core::{FileDialogKind, FileDialogRequest, FileFilter};
use nana_ui_platform::host::WindowCommand;
use nanatype_core::{Cmd, Core};
use nanatype_markup::serialize;
use nanatype_model::{AssetRef, Document, Inline};
use nanatype_settings::{GeometryStore, InputKeys, InputPresence, LoadNote, Settings};
use nanatype_theme::SkinRegistry;

use crate::chat::ChatMessage;
use crate::clock;
use crate::msg::{
    ChatMsg, EditorMsg, FileTarget, GlobalAction, LyricsMsg, Msg, NoticeSource, PackageMsg,
    SkinMsg, StickerMsg, WindowMsg,
};
use crate::output::OutputManager;
use crate::paths::Paths;
use crate::services::hotkeys;
use crate::services::persist::Persist;
use crate::services::sounds;
use crate::services::tray::Tray;
use crate::ui::feedback::{self, ToastRequest};
use crate::ui::{I18N, Notice, Ui};
use crate::windows::{QuickBarState, WindowKind, WindowManager};

pub use appearance::AppearanceState;
pub(crate) use draft::quote;
#[doc(hidden)]
pub use draft::sync_rich_draft;
pub use draft::{DraftController, DraftFence, DraftPolicy};
pub use integrations::IntegrationsHub;
pub use media::MediaHub;
pub use session::SessionController;
pub use shell::{SettingsSections, ShellState};

/// Chat messages the panel keeps.
const CHAT_CAP: usize = 500;
/// How long an error stays in the tray tooltip.
const TRAY_ERROR_SECS: u64 = 30;
/// How long the startup system-tray guide stays visible.
const TRAY_HINT_MS: u64 = 8_000;
/// Debounce delay before serializing window geometry after a move.
const GEOMETRY_SAVE_DEBOUNCE: Duration = Duration::from_millis(300);

/// Editor operations applied by the host without replacing its editing state.
// RichEditCommand is intentionally kept inline: the command queue owns these
// values and the dependency's command size is part of its runtime contract.
#[allow(clippy::large_enum_variant)]
pub enum EditorCommand {
    Edit(Box<nana_ui::runtime::RichEditCommand>),
    Insert(nana_ui_core::RichText),
    /// Delete the selection as one undo step.
    Delete,
}

impl From<nana_ui::runtime::RichEditCommand> for EditorCommand {
    fn from(command: nana_ui::runtime::RichEditCommand) -> Self {
        Self::Edit(Box::new(command))
    }
}

pub struct App {
    pub appearance: AppearanceState,
    pub session: SessionController,
    pub integrations: IntegrationsHub,
    pub media: MediaHub,
    pub shell: ShellState,
    pub draft: DraftController,
    /// Shared input-window hotkeys read by the host input router without a global lock.
    pub hotkey_input: Arc<RwLock<InputKeys>>,
    pub ui: Ui,
    pub ctx: RuntimeProgramContext<Msg>,
    pub settings: Settings,
}

/// The settings file's state as the session log's first app event.
fn record_settings_load(note: &nanatype_settings::LoadNote) {
    use nanatype_settings::LoadNote;
    let (code, from) = match note {
        LoadNote::Fresh => (0u64, 0u64),
        LoadNote::Loaded => (1, 0),
        LoadNote::Quarantined { reason, .. } => {
            nanatype_diag::report!(crate::diag::SETTINGS_QUARANTINED; "{reason}");
            (3, 0)
        }
        LoadNote::TooNew { schema } => (4, u64::from(*schema)),
    };
    nanatype_diag::event!(
        crate::diag::SETTINGS_LOADED,
        note = code,
        from_schema = from
    );
}

impl App {
    pub fn new(ctx: &RuntimeProgramContext<Msg>) -> Self {
        let paths = Paths::resolve();
        paths.ensure();
        // Before any skin shader draws: blocks programs that were on trial
        // when the last run ended.
        crate::ui::shader_effects::init_guard(paths.config.join("shader-guard.json"));
        // Before any window draws a picture: NanaUI reads local pictures
        // only under this base, and the rest are mirrored into it.
        crate::media::init(&paths.data);
        let loaded_settings = nanatype_settings::load_settings(&paths.settings());
        record_settings_load(&loaded_settings.note);
        let mut settings = loaded_settings.value;
        settings.sanitize();
        if settings.general.input_presence == InputPresence::Resident
            && !settings.overlays.input.visible
        {
            settings.overlays.input.visible = true;
        }
        let geometry: GeometryStore = nanatype_settings::load_json(&paths.geometry()).value;

        let post = {
            let ctx = ctx.clone();
            move |m: Msg| ctx.dispatch(m)
        };
        // Layout-dependent materials (stroke-time maps) build off the UI thread.
        crate::ui::pipeline::set_waker({
            let post = post.clone();
            move || post(Msg::Skin(SkinMsg::LayoutMaterialsReady))
        });
        let persist = Persist::start({
            let post = post.clone();
            move |e| {
                post(Msg::Notice {
                    text: e,
                    error: true,
                    source: NoticeSource::Persist,
                })
            }
        });
        let registry = SkinRegistry::new(Some(paths.packages()), env!("CARGO_PKG_VERSION"));
        let (loaded, fallback) = registry.load_scanned_or_default(&settings.skin.id);
        let skin = Arc::new(crate::skin_theme::personalized(
            &loaded.skin,
            &settings,
            &settings.skin.id,
        ));
        let locale = locale_of(&settings);
        nanatype_diag::marker("start");
        crate::diag::session_info(&settings, locale.tag());
        let system_dark = matches!(
            ctx.system_appearance(),
            Some(nana_ui_platform::SystemAppearance::Dark)
        );
        let system_high_contrast = ctx.high_contrast();
        let (theme, output_theme) = crate::ui::kit::theme::compile_both(
            crate::ui::kit::theme::Chrome::of(&settings, system_dark, system_high_contrast),
        );
        let ui = startup::ui(ctx, &settings, &skin, locale, &geometry, system_dark);

        let workers = startup::Workers::start(&paths, &settings, post.clone());
        let mut core = Core::from_settings(&settings, &skin);
        core.handle(
            Cmd::SetReducedMotion(settings.playback.reduced_motion),
            clock::now_ms(),
        );
        let obs_password = secret::LazySecret::new(
            &paths.config,
            "obs-websocket",
            &crate::diag::OBS_SECRET_FAILED,
            false,
        );
        let appearance = AppearanceState {
            registry,
            loaded,
            skin: skin.clone(),
            lyrics_skin: skin,
            overlay_skins: HashMap::new(),
            theme,
            output_theme,
            system_dark,
            system_high_contrast,
            fonts: nana_ui::HostFontScope::new(),
            builtin_fonts: Default::default(),
            skin_families: [None, None, None],
            skin_latin_family: None,
            skin_watch: None,
            skin_reload: Default::default(),
            skin_preview_ticket: 0,
            skin_reload_scan: false,
            prepared_skin_urls: None,
            warned_skin_params: HashSet::new(),
            export_target: None,
            user_fonts: nana_ui::HostFontScope::new(),
            user_font_files: Default::default(),
            installed_fonts: Default::default(),
            font_import_for: None,
        };
        let session = SessionController {
            core,
            scheduler: workers.scheduler,
            speech: speech::Speech::new(&paths.data, post.clone()),
            lyrics: lyrics::LyricsController::new(
                paths.config.clone(),
                paths.cache.clone(),
                &settings,
                post.clone(),
            ),
            tts: tts::Narrator::new(tts::Lazy::new(post.clone(), workers.audio.clone())),
            audio: workers.audio,
            bank: sounds::default_key_bank(),
            sound_pack: None,
            sound_pack_missing: None,
            keystroke_profile: sounds::default_key_profile(),
            sounds_ticket: 0,
            keys: sounds::Keys::default(),
            archive: Default::default(),
            live_chat: Default::default(),
            chat: VecDeque::new(),
            chat_scene: Default::default(),
            scene_tick: false,
            script: Default::default(),
        };
        let blive = workers.blive;
        let integrations = IntegrationsHub {
            bridge: workers.bridge,
            twitch: workers.twitch,
            blive,
            obs: workers.obs,
            obs_password,
            #[cfg(feature = "updates")]
            updater: workers.updater,
            #[cfg(feature = "updates")]
            pending_update: Default::default(),
            chat_assets: workers.chat_assets,
            plugins: Default::default(),
            plugin_activation: Default::default(),
        };
        let media = MediaHub::new(paths.blobs(), workers.sticker_manager, workers.telegram);
        let mut windows = WindowManager::default();
        windows.geometry = geometry;
        let readonly = matches!(loaded_settings.note, LoadNote::TooNew { .. });
        ui.settings_ui.readonly.set(readonly);
        let shell = ShellState {
            paths,
            readonly_settings: readonly,
            persist,
            hotkeys: workers.hotkeys,
            tray: None,
            windows,
            geometry_save_scheduled: false,
            quick: QuickBarState::default(),
            input_visible: settings.general.input_presence == InputPresence::Resident,
            output: OutputManager::default(),
            backup: Default::default(),
            next_notice: 1,
            dialogs: HashMap::new(),
            next_dialog: 1,
            commands: Vec::new(),
            toasts: Vec::new(),
            tray_error: None,
            tray_hint_epoch: 0,
            last_spout_error: None,
            quitting: false,
            _critical: crate::scheduling::latency_critical(),
        };
        let draft = DraftController::new(ui.input.draft_fence.get_untracked());
        let hotkey_input = Arc::new(RwLock::new(settings.hotkeys.input.clone()));
        let mut app = Self {
            appearance,
            session,
            integrations,
            media,
            shell,
            draft,
            hotkey_input,
            ui,
            ctx: ctx.clone(),
            settings,
        };
        app.publish_speech();
        app.restore_script();
        app.apply_performance(None);
        app.startup_notices(loaded_settings.note, fallback.is_some(), locale);
        match Tray::build(post) {
            Ok(tray) => {
                app.shell.tray = Some(tray);
            }
            Err(e) => {
                let text = app.ui.tr("err-tray", &[("message", e.as_str().into())]);
                app.notice(text, true);
            }
        }
        app.finish_startup(locale);
        startup::dev_hooks(ctx);
        let ctx = ctx.clone();
        crate::instance::serve(move || ctx.dispatch(Msg::Window(WindowMsg::SecondInstance)));
        app.sync_plugins();
        app
    }

    pub fn post(&self, msg: Msg) {
        self.ctx.dispatch(msg);
    }

    pub(crate) fn schedule_tray_hint_dismiss(&mut self) {
        self.shell.tray_hint_epoch = self.shell.tray_hint_epoch.wrapping_add(1);
        let epoch = self.shell.tray_hint_epoch;
        self.session.scheduler.post_after(
            Duration::from_millis(TRAY_HINT_MS),
            Msg::Window(WindowMsg::DismissTrayHint(Some(epoch))),
        );
    }

    pub fn notice(&mut self, text: String, error: bool) {
        self.notice_from(text, error, NoticeSource::App);
    }

    /// Tells the user how settings and the saved skin loaded.
    fn startup_notices(&mut self, note: LoadNote, skin_fell_back: bool, locale: Locale) {
        match note {
            LoadNote::Quarantined { moved_to, .. } => {
                let text = self.ui.tr(
                    "err-settings-quarantined",
                    &[("path", moved_to.display().to_string().into())],
                );
                self.notice(text, true);
            }
            LoadNote::TooNew { .. } => {
                let text = self.ui.now_t("err-settings-newer");
                self.notice(text, true);
            }
            _ => {}
        }
        if skin_fell_back {
            let text = I18N.tr_in(
                locale,
                "skins-fallback",
                &[("id", self.settings.skin.id.as_str().into())],
            );
            self.notice(text, true);
        }
    }

    /// Fonts, skin, assets, services and tray state for a newly built app.
    fn finish_startup(&mut self, locale: Locale) {
        self.sync_sound_pack();
        crate::bg::background("font-scan", &self.ctx, || {
            Msg::FontsScanned(Arc::new(crate::fonts::scan_installed()))
        });
        self.load_user_fonts();
        self.register_fonts();
        self.apply_skin();
        self.refresh_skin_rows();
        self.media
            .sticker_manager
            .sync(&self.settings.assets.sticker_dirs);
        self.refresh_assets();
        self.load_sounds();
        self.apply_services();
        self.audio_levels();
        self.sync_interaction();
        self.scene_tick();
        if let Some(tray) = &mut self.shell.tray {
            tray.relabel(&I18N, locale);
        }
        self.sync_tray();
        self.share_input_keys();
        self.request_displays();
        #[cfg(feature = "updates")]
        self.check_update_on_start();
        self.notice_unseen_crash();
        self.archive_start();
        self.speech_start();
        self.lyrics_start();
        self.backup_start();
    }

    fn share_input_keys(&self) {
        if let Ok(mut shared) = self.hotkey_input.write()
            && *shared != self.settings.hotkeys.input
        {
            *shared = self.settings.hotkeys.input.clone();
        }
    }

    fn notice_from(&mut self, text: String, error: bool, source: NoticeSource) {
        if error {
            nanatype_diag::report!(
                crate::diag::ERROR_NOTICE,
                source = source.code(),
                text_bytes = text.len() as u64;
                "{text}"
            );
        }
        let id = self.shell.next_notice;
        self.shell.next_notice += 1;
        let mut notices = (*self.ui.status.notices.get_untracked()).clone();
        notices.push(Notice {
            id,
            text: text.clone(),
            error,
        });
        if notices.len() > 4 {
            notices.remove(0);
        }
        self.ui.status.notices.set(Arc::new(notices));
        self.shell
            .toasts
            .push(ToastRequest::notice(text.clone(), error));
        // The tray says the latest error, so it is seen with every window
        // hidden (summon mode) too.
        self.shell.tray_error = error.then_some((id, text));
        self.session.scheduler.post_after(
            Duration::from_millis(feedback::NOTICE_MS),
            Msg::DismissNotice(id),
        );
        if error {
            self.session.scheduler.post_after(
                Duration::from_secs(TRAY_ERROR_SECS),
                Msg::TrayErrorExpired(id),
            );
        }
    }

    /// The input window is on screen (or about to be).
    pub fn input_visible(&self) -> bool {
        self.shell.windows.is_open(WindowKind::Input)
            && crate::windows::desired(
                WindowKind::Input,
                &self.appearance.skin,
                &self.settings,
                self.shell.input_visible,
            )
            .visible
    }

    /// Tray labels and tooltip for the current state.
    fn sync_tray(&self) {
        let Some(tray) = &self.shell.tray else {
            return;
        };
        let s = &self.settings;
        let locale = self.ui.locale.get_untracked();
        let skin = self
            .ui
            .media
            .skins
            .with_untracked(|rows| {
                rows.iter()
                    .find(|r| r.id == s.skin.id)
                    .map(|r| r.name.clone())
            })
            .unwrap_or_else(|| s.skin.id.clone());
        let locked = s.overlays.any_locked();
        let mut tooltip = crate::services::tray::tooltip(
            &I18N,
            locale,
            s.general.input_mode,
            &skin,
            locked,
            self.shell.tray_error.as_ref().map(|(_, e)| e.as_str()),
        );
        if self.session.speech.controller.active() {
            tooltip.push_str(" · ");
            tooltip.push_str(&self.session.speech.state.status(self.ui));
        }
        let danmaku_separate = s.history.chat.separate;
        tray.show(
            &I18N,
            crate::services::tray::TrayState {
                locale,
                input: crate::windows::desired(
                    WindowKind::Input,
                    &self.appearance.skin,
                    s,
                    self.shell.input_visible,
                )
                .visible,
                display: s.overlays.display.visible,
                lyrics: s.lyrics.enabled,
                locked,
                tooltip,
                badge: crate::services::tray::Badge {
                    mirroring: s.general.input_mode == nanatype_settings::InputMode::Mirror,
                    hidden: !s.overlays.display.visible
                        && !s.overlays.history.visible
                        && !(danmaku_separate && s.overlays.danmaku.visible),
                    locked,
                },
            },
        );
    }

    fn request_displays(&mut self) {
        self.shell.windows.waiting_for_displays = true;
        let service = self.ctx.windows().clone();
        crate::bg::background("nanatype-displays", &self.ctx, move || {
            let displays = match service.displays().wait() {
                Ok(displays) => displays,
                Err(e) => {
                    nanatype_diag::report!(crate::diag::DISPLAYS_UNAVAILABLE; "{e:?}");
                    return Msg::Window(WindowMsg::Displays(Vec::new()));
                }
            };
            let scale = displays
                .iter()
                .find(|d| d.primary)
                .or(displays.first())
                .map(|d| d.scale_factor)
                .unwrap_or(1.0);
            let monitors = displays
                .iter()
                .filter_map(|d| {
                    let b = d.logical_bounds(scale)?;
                    let (w, h) = d.physical_size.unwrap_or((0, 0));
                    Some(nanatype_settings::MonitorInfo {
                        key: nanatype_settings::MonitorKey(format!(
                            "{}|{w}x{h}",
                            d.name.clone().unwrap_or_else(|| format!("{:x}", d.id.0))
                        )),
                        work_area: [
                            b.position.0,
                            b.position.1,
                            b.size.0,
                            // NanaUI reports no work area; leave room for a
                            // bottom taskbar or Dock.
                            b.size.1 - 48.0 / scale,
                        ],
                        primary: d.primary,
                    })
                })
                .collect();
            Msg::Window(WindowMsg::Displays(monitors))
        });
    }

    // ---- services ---------------------------------------------------------

    /// What is registered: every binding but a profile's phrase or
    /// character whose chord a global hotkey (or an earlier one) has.
    fn hotkey_bindings(&self) -> hotkeys::Bindings {
        let clashes = GlobalAction::clashes(&self.settings);
        GlobalAction::all_in(&self.settings)
            .filter_map(|a| a.get(&self.settings).cloned().map(|h| (a, h)))
            .filter(|binding| !clashes.contains(binding))
            .collect()
    }

    fn apply_hotkeys(&mut self) {
        self.shell.hotkeys.apply(
            self.hotkey_bindings(),
            self.ui.settings_ui.recording.get_untracked().is_some(),
        );
    }

    fn apply_services(&mut self) {
        self.apply_hotkeys();
        self.integrations
            .apply_bridge_settings(&self.settings, self.ui);
        self.twitch_configure();
        self.blive_configure_all();
        self.obs_configure();
        self.refresh_output_status();
        self.refresh_watches();
    }

    /// Keep file watchers on the folders that matter right now.
    fn refresh_watches(&mut self) {
        let post = {
            let ctx = self.ctx.clone();
            move |m: Msg| ctx.dispatch(m)
        };
        let skin_dir = self
            .settings
            .skin
            .hot_reload
            .then(|| self.appearance.loaded.files.watch_roots())
            .filter(|paths| !paths.is_empty());
        let current = self
            .appearance
            .skin_watch
            .as_ref()
            .map(|w| w.paths().to_vec());
        if skin_dir != current {
            self.appearance.skin_watch = skin_dir.map(|paths| {
                crate::services::watch::Watch::start(paths, post.clone(), || {
                    Msg::Skin(SkinMsg::FilesChanged)
                })
            });
        }
        let stickers: Vec<PathBuf> = self
            .settings
            .assets
            .sticker_dirs
            .iter()
            .map(PathBuf::from)
            .filter(|p| p.is_dir())
            .collect();
        let current = self
            .media
            .sticker_watch
            .as_ref()
            .map(|w| w.paths().to_vec())
            .unwrap_or_default();
        if stickers != current {
            self.media.sticker_watch = (!stickers.is_empty()).then(|| {
                crate::services::watch::Watch::start_excluding(
                    stickers,
                    vec![self.shell.paths.data.join("media")],
                    post,
                    || Msg::Sticker(StickerMsg::AssetsChanged),
                )
            });
        }
    }

    pub fn refresh_output_status(&mut self) {
        let locale = self.ui.locale.get_untracked();
        let sizes = self.ui.status.runtime_output_sizes.get_untracked();
        self.shell
            .output
            .sync(&self.settings, &sizes, locale, Some(self.ui.status.output));
        if let Some(at) = self.shell.output.take_cleanup_schedule() {
            self.session.scheduler.output_cleanup(at);
        }
    }

    fn save_settings(&self) {
        if !self.shell.readonly_settings {
            self.shell
                .persist
                .json(self.shell.paths.settings(), &self.settings);
        }
    }

    pub fn schedule_geometry_save(&mut self) {
        if self.shell.windows.geometry_dirty && !self.shell.geometry_save_scheduled {
            self.shell.geometry_save_scheduled = true;
            self.session
                .scheduler
                .save_geometry_after(GEOMETRY_SAVE_DEBOUNCE);
        }
    }

    pub fn save_geometry(&mut self) {
        let dock = self.ui.input.dock.get_untracked();
        if self.shell.windows.geometry.input_dock != Some(dock) {
            self.shell.windows.geometry.input_dock = Some(dock);
            self.shell.windows.geometry_dirty = true;
        }
        let chat_open = self.ui.input.chat_open.get_untracked();
        if self.shell.windows.geometry.input_chat_open != Some(chat_open) {
            self.shell.windows.geometry.input_chat_open = Some(chat_open);
            self.shell.windows.geometry_dirty = true;
        }
        if self.shell.windows.geometry_dirty {
            self.shell.windows.geometry_dirty = false;
            self.shell.geometry_save_scheduled = false;
            self.shell
                .persist
                .json(self.shell.paths.geometry(), &self.shell.windows.geometry);
        }
    }

    fn apply_settings(&mut self, next: Settings) -> bool {
        if next == self.settings {
            return false;
        }
        let prev = std::mem::replace(&mut self.settings, next);
        let sections = SettingsSections::diff(&prev, &self.settings);
        if sections.contains(SettingsSections::INTERACTION) {
            self.sync_interaction();
        }

        if sections.contains(SettingsSections::HOTKEYS) {
            self.share_input_keys();
            self.apply_hotkeys();
        }
        if sections.contains(SettingsSections::EFFECTS_RETRY) {
            crate::ui::shader_effects::retry_disabled();
            self.ui
                .shader_epoch
                .set_if_changed(crate::ui::shader_effects::policy_epoch());
        }
        if sections.contains(SettingsSections::REDUCED_MOTION) {
            self.sync_reduced_motion();
        }
        if sections.contains(SettingsSections::CHROME) {
            self.refresh_theme();
        }
        if sections.contains(SettingsSections::ZOOM) {
            self.apply_zoom_all();
        }
        if sections.contains(SettingsSections::LOCALE) {
            let locale = locale_of(&self.settings);
            self.ui.locale.set(locale);
            if let Some(tray) = &self.shell.tray {
                tray.relabel(&I18N, locale);
            }
            self.refresh_skin_rows();
            // The font stack follows the language.
            self.apply_skin();
            for kind in [
                WindowKind::Input,
                WindowKind::Script,
                WindowKind::Display,
                WindowKind::Lyrics,
                WindowKind::History,
                WindowKind::Danmaku,
                WindowKind::Settings,
            ] {
                self.shell.commands.push(WindowCommand::SetTitle {
                    id: kind.id(),
                    title: kind.title(locale),
                });
            }
        }
        if sections.contains(SettingsSections::SKIN) {
            self.reload_skin(false);
        } else if sections.contains(SettingsSections::SKIN_LOOK) {
            if sections.contains(SettingsSections::SKIN_PROFILE) {
                self.register_fonts();
            }
            self.apply_skin();
        } else if sections.contains(SettingsSections::LYRICS_SKIN) {
            self.apply_lyrics_skin();
            self.apply_saved_sizes();
        }
        if sections.contains(SettingsSections::CUSTOM_OVERLAYS) {
            self.sync_custom_overlay_skins();
            self.scene_tick();
        }
        if sections.any(
            SettingsSections::SKIN_LOOK
                | SettingsSections::SKIN_PROFILE
                | SettingsSections::CUSTOM_OVERLAYS,
        ) && self.integrations.plugins.has_running()
        {
            self.integrations.plugins.broadcast(
                serde_json::json!({
                    "type": "param_change",
                    "skin": self.settings.skin.id,
                }),
                self.ui,
            );
        }
        if sections.contains(SettingsSections::ASSETS) {
            self.media
                .sticker_manager
                .sync(&self.settings.assets.sticker_dirs);
            self.refresh_assets();
            self.refresh_watches();
        } else if sections.contains(SettingsSections::SKIN_WATCH) {
            self.refresh_watches();
        }
        if sections.contains(SettingsSections::SOUND_DEVICE) {
            self.session
                .audio
                .set_device(self.settings.sound.device.clone());
        }
        if sections.contains(SettingsSections::SOUND_PACK) && self.sync_sound_pack() {
            self.apply_skin();
            self.load_sounds();
        }
        if sections.contains(SettingsSections::SOUND_LEVELS) {
            self.audio_levels();
        }
        if sections.contains(SettingsSections::PERFORMANCE) {
            self.apply_performance(Some(&prev.performance));
        }
        if sections.contains(SettingsSections::INTEGRATIONS) {
            self.integrations
                .apply_bridge_settings(&self.settings, self.ui);
            self.twitch_configure();
            self.blive_configure_all();
        }
        if sections.any(SettingsSections::INTEGRATIONS | SettingsSections::OBS) {
            self.obs_configure();
        }
        if sections.any(SettingsSections::OUTPUT | SettingsSections::OBS | SettingsSections::LOCALE)
        {
            self.refresh_output_status();
        }
        if sections.contains(SettingsSections::CORE_CONFIG) {
            let fx = self.session.core.handle(
                Cmd::SetConfig(Box::new(nanatype_core::CoreConfig::from(&self.settings))),
                clock::now_ms(),
            );
            self.apply_effects(fx);
        }

        self.ui.settings.set(Arc::new(self.settings.clone()));

        if sections.contains(SettingsSections::LYRICS) {
            self.lyrics_configure();
        } else if sections.any(
            SettingsSections::LYRICS_SKIN
                | SettingsSections::SKIN
                | SettingsSections::SKIN_LOOK
                | SettingsSections::REDUCED_MOTION,
        ) {
            self.lyrics_update_display();
        }

        if sections.contains(SettingsSections::PLUGINS) {
            self.sync_plugins();
        }
        if sections.contains(SettingsSections::SPEAKER) {
            self.ui
                .speaker
                .set(self.settings.general.active_character().speaker());
        }
        if self.settings.overlays.display.visible || self.settings.output.display.enabled {
            self.ui.input.no_output_hint.set_if_changed(false);
        }
        if sections.contains(SettingsSections::TTS_OFF) {
            self.session.tts.silence();
        }
        if sections.contains(SettingsSections::SPEECH_STYLE_LIMITS) {
            self.enforce_speech_style_limits();
        }
        if sections.contains(SettingsSections::SPEECH)
            || (sections.contains(SettingsSections::LOCALE)
                && self.settings.speech.language.is_none())
        {
            self.speech_user_edit();
        }
        if sections.contains(SettingsSections::INPUT_PRESENCE)
            && self.settings.general.input_presence == InputPresence::Resident
        {
            self.shell.input_visible = true;
        }
        if sections.contains(SettingsSections::INPUT_MODE) {
            if self.settings.general.input_mode == nanatype_settings::InputMode::Mirror {
                // A hotkey or the tray can switch it unseen: say what changed.
                self.notice(self.ui.now_t("mode-mirror-entered"), false);
            }
            self.script_mode_changed(prev.general.input_mode);
        }
        if sections.contains(SettingsSections::INPUT_EDGE_SNAP) {
            self.sync_input_edge_snap();
        }
        if sections.contains(SettingsSections::ONBOARDING_DONE) {
            self.ui
                .onboarding
                .step
                .set_if_changed(self.settings.general.onboarding_step);
            self.ui.onboarding.completed.set_if_changed(0);
        }
        if sections.contains(SettingsSections::ONBOARDING_STEP) {
            self.ui
                .onboarding
                .step
                .set_if_changed(self.settings.general.onboarding_step);
        }
        if sections.contains(SettingsSections::OVERLAY_LOCKED_NEWLY) {
            self.notice(self.ui.now_t("overlay-locked-toast"), false);
        }
        self.save_settings();
        true
    }

    pub fn edit(&mut self, f: impl FnOnce(&mut Settings)) -> bool {
        let mut next = self.settings.clone();
        f(&mut next);
        next.sanitize();
        self.apply_settings(next)
    }

    /// Persist a window/split resize directly into settings without cloning
    /// `Settings` for diffing or running unrelated service/skin dispatch.
    pub fn remember_overlay_size(
        &mut self,
        kind: WindowKind,
        size: [f32; 2],
        profile: Option<nanatype_settings::SkinPersonalization>,
    ) {
        if let Some(overlay) = crate::windows::OverlayId::from_kind(kind) {
            self.remember_overlay_size_for(&overlay, size, profile);
            return;
        }
        let before = kind.saved_size(&self.settings);
        kind.remember_size(&mut self.settings, size, profile);
        self.settings.sanitize();
        if kind.saved_size(&self.settings) == before {
            return;
        }
        self.ui.settings.set(Arc::new(self.settings.clone()));
        self.save_settings();
    }

    /// Persist an overlay resize directly into settings (built-in or custom)
    /// without cloning `Settings` for diffing.
    pub fn remember_overlay_size_for(
        &mut self,
        overlay: &crate::windows::OverlayId,
        size: [f32; 2],
        profile: Option<nanatype_settings::SkinPersonalization>,
    ) {
        let before = overlay.saved_size(&self.settings);
        let materialized = matches!(
            overlay,
            crate::windows::OverlayId::Display | crate::windows::OverlayId::History
        ) && profile.is_some()
            && !self
                .settings
                .skin
                .personalizations
                .contains_key(&self.settings.skin.id);
        overlay.remember_size(&mut self.settings, size, profile);
        self.settings.sanitize();
        if !materialized && overlay.saved_size(&self.settings) == before {
            return;
        }
        self.ui.settings.set(Arc::new(self.settings.clone()));
        self.save_settings();
    }

    pub fn set_overlay_size(&mut self, kind: WindowKind, size: Option<[f32; 2]>) {
        if let Some(overlay) = crate::windows::OverlayId::from_kind(kind) {
            self.set_overlay_size_for(&overlay, size);
            return;
        }
        let Some(overlay) = kind.overlay_mut(&mut self.settings) else {
            return;
        };
        if overlay.size == size {
            return;
        }
        overlay.size = size;
        self.settings.sanitize();
        self.ui.settings.set(Arc::new(self.settings.clone()));
        self.save_settings();
    }

    pub fn set_overlay_size_for(
        &mut self,
        overlay: &crate::windows::OverlayId,
        size: Option<[f32; 2]>,
    ) {
        let Some(cfg) = overlay.window_config_mut(&mut self.settings) else {
            return;
        };
        if cfg.size == size {
            return;
        }
        cfg.size = size;
        self.settings.sanitize();
        self.ui.settings.set(Arc::new(self.settings.clone()));
        self.save_settings();
    }

    // ---- files ----------------------------------------------------------------

    fn pick(&mut self, target: FileTarget) {
        if target == FileTarget::InsertImage && !self.draft.allow_new_image() {
            self.notice(self.ui.now_t("chat-images-unavailable"), true);
            return;
        }
        let id = self.shell.next_dialog;
        self.shell.next_dialog += 1;
        self.shell.dialogs.insert(id, target);
        let t = |k: &str| self.ui.now_t(k);
        let images = FileFilter::new(
            t("tb-image").trim_end_matches('…').to_owned(),
            ["png", "jpg", "jpeg", "gif", "webp", "bmp"],
        );
        let skin_filter = FileFilter::new("NanaType package", ["ntpkg", "zip"]);
        let request = match target {
            FileTarget::SpeechModelArchive => FileDialogRequest::new(id, FileDialogKind::OpenFile)
                .title(t("speech-preset-import"))
                .filters([FileFilter::new("sherpa-onnx (*.tar.bz2)", ["bz2"])]),
            FileTarget::Avatar(_) => FileDialogRequest::new(id, FileDialogKind::OpenFile)
                .title(t("general-avatar-pick"))
                .filters([images]),
            FileTarget::InsertImage => FileDialogRequest::new(id, FileDialogKind::OpenFile)
                .title(t("tb-image"))
                .filters([images]),
            FileTarget::ImportSkin => FileDialogRequest::new(id, FileDialogKind::OpenFile)
                .title(t("skins-import"))
                .filters([skin_filter]),
            FileTarget::ImportPackage => FileDialogRequest::new(id, FileDialogKind::OpenFile)
                .title(t("packages-import"))
                .filters([skin_filter]),
            FileTarget::ExportSkin => FileDialogRequest::new(id, FileDialogKind::SaveFile)
                .title(t("skins-export"))
                .filters([skin_filter])
                .file_name(format!(
                    "{}.ntpkg",
                    self.appearance.export_target.clone().unwrap_or_default()
                )),
            FileTarget::StickerFolder => {
                FileDialogRequest::new(id, FileDialogKind::PickFolder).title(t("assets-add-folder"))
            }
            FileTarget::ExportHistory(format) => {
                let (title, label) = match format {
                    crate::archive::Format::Txt => ("history-saved-export-txt", "Text"),
                    crate::archive::Format::Srt => ("history-saved-export-srt", "SubRip"),
                };
                FileDialogRequest::new(id, FileDialogKind::SaveFile)
                    .title(t(title))
                    .filters([FileFilter::new(label, [format.ext()])])
                    .file_name(self.archive_export_name(format))
            }
            FileTarget::ExportSettings => FileDialogRequest::new(id, FileDialogKind::SaveFile)
                .title(t("backup-export"))
                .filters([FileFilter::new("JSON", ["json"])])
                .file_name(self.settings_export_name()),
            FileTarget::ImportSettings => FileDialogRequest::new(id, FileDialogKind::OpenFile)
                .title(t("backup-import"))
                .filters([FileFilter::new("JSON", ["json"])]),
            FileTarget::ScriptFile => FileDialogRequest::new(id, FileDialogKind::OpenFile)
                .title(t("script-open-file"))
                .filters([FileFilter::new(t("script-file-filter"), ["txt", "md"])]),
            FileTarget::LyricsFile => FileDialogRequest::new(id, FileDialogKind::OpenFile)
                .title(t("lyrics-import-lrc"))
                .filters([FileFilter::new("LRC", ["lrc", "txt"])]),
            FileTarget::LyricsFolder => FileDialogRequest::new(id, FileDialogKind::PickFolder)
                .title(t("lyrics-local-dir-pick")),
            FileTarget::ImportFont => FileDialogRequest::new(id, FileDialogKind::OpenFile)
                .title(t("font-import"))
                .filters([FileFilter::new(
                    t("font-import-filter"),
                    crate::fonts::EXTENSIONS,
                )]),
        };
        let order: &[WindowKind] = match target {
            FileTarget::InsertImage | FileTarget::LyricsFile => {
                &[WindowKind::Input, WindowKind::Settings]
            }
            FileTarget::ScriptFile => {
                &[WindowKind::Script, WindowKind::Input, WindowKind::Settings]
            }
            FileTarget::ExportHistory(_) => {
                &[WindowKind::History, WindowKind::Settings, WindowKind::Input]
            }
            FileTarget::StickerFolder
                if self.ui.input.popup.get_untracked() == crate::ui::InputPopupPanel::Stickers =>
            {
                &[WindowKind::Input, WindowKind::Settings]
            }
            _ => &[WindowKind::Settings, WindowKind::Input],
        };
        let window = order
            .iter()
            .copied()
            .find(|k| self.shell.windows.is_open(*k))
            .unwrap_or(WindowKind::Input);
        self.shell.commands.push(WindowCommand::OpenFileDialog {
            id: window.id(),
            request,
        });
    }

    pub fn file_chosen(&mut self, request: u64, paths: Vec<PathBuf>) {
        let Some(target) = self.shell.dialogs.remove(&request) else {
            return;
        };
        let Some(path) = paths.into_iter().next() else {
            return;
        };
        match target {
            FileTarget::SpeechModelArchive => self.import_speech_archive(path),
            FileTarget::Avatar(i) => {
                let p = path.display().to_string();
                self.edit(|s| {
                    if let Some(c) = s.general.characters.get_mut(i) {
                        c.avatar = Some(p);
                    }
                });
            }
            FileTarget::InsertImage => {
                self.insert_asset(AssetRef::File(path.display().to_string()))
            }
            FileTarget::ImportSkin | FileTarget::ImportPackage => {
                // Inspection validates every resource and signature: keep it off the UI thread.
                let mut registry = self.appearance.registry.clone();
                crate::bg::background("package-install", &self.ctx, move || {
                    Msg::Package(PackageMsg::Installed(
                        registry
                            .install(&path)
                            .map(|outcome| (outcome, Box::new(registry))),
                    ))
                });
            }
            FileTarget::ExportSkin => {
                if let Some(id) = self.appearance.export_target.take() {
                    let registry = self.appearance.registry.clone();
                    crate::bg::background("package-export", &self.ctx, move || {
                        Msg::Package(PackageMsg::Exported(
                            registry.export(&id, &path).map_err(|e| e.to_string()),
                        ))
                    });
                }
            }
            FileTarget::StickerFolder => {
                self.import_sticker_folders(vec![path]);
            }
            FileTarget::ExportHistory(format) => self.archive_export(format, path),
            FileTarget::ExportSettings => self.settings_export(path),
            FileTarget::ImportSettings => self.settings_import(path),
            FileTarget::ScriptFile => self.script_file_chosen(&path),
            FileTarget::LyricsFile => self.lyrics_msg(LyricsMsg::SetManualFile(path)),
            FileTarget::LyricsFolder => {
                let p = path.display().to_string();
                self.edit(move |s| s.lyrics.local_dir = Some(p));
            }
            FileTarget::ImportFont => self.import_font(&path),
        }
    }

    /// Finish an import whose inspection and staging ran in the background.
    pub(crate) fn package_installed(
        &mut self,
        result: Result<
            (
                nanatype_theme::InstallOutcome,
                Box<nanatype_theme::SkinRegistry>,
            ),
            Vec<nanatype_theme::SkinDiagnostic>,
        >,
    ) {
        match result {
            Ok((outcome, registry)) => {
                self.integrations.plugin_activation.cancel(self.ui);
                self.ui.plugins.import_diagnostic.set(None);
                self.appearance.registry = *registry;
                self.appearance.skin_reload.invalidate();
                self.refresh_skin_rows();
                let (id, text) = match outcome {
                    nanatype_theme::InstallOutcome::Installed { id } => {
                        let t = self
                            .ui
                            .tr("skins-installed", &[("name", id.as_str().into())]);
                        (id, t)
                    }
                    nanatype_theme::InstallOutcome::Replaced { id, previous } => {
                        let t = self.ui.tr(
                            "skins-replaced",
                            &[("name", id.as_str().into()), ("previous", previous.into())],
                        );
                        (id, t)
                    }
                };
                self.notice(text, false);
                // An updated dependency may change another plugin's reviewed closure.
                self.integrations.plugins = Default::default();
                self.sync_plugins();
                let locale = self.ui.locale.get_untracked();
                let external = self.ui.external_templates.get_untracked();
                let skin_compat_block = self
                    .appearance
                    .registry
                    .entry(&id)
                    .and_then(|e| e.prepared_skin().or(e.skin.as_ref()))
                    .and_then(|sk| {
                        let issues = crate::ui::scene::check_skin_against_active_overlays(
                            sk,
                            &self.settings,
                            Some(&*external),
                        );
                        crate::ui::scene::format_compat_issues(&issues, locale)
                    });
                if id == self.settings.skin.id {
                    self.reload_skin(true);
                } else if self.appearance.registry.entry(&id).is_some() {
                    if let Some(reason) = &skin_compat_block {
                        let msg = self.ui.tr(
                            "packages-compat-warning",
                            &[("details", reason.as_str().into())],
                        );
                        self.ui.plugins.import_diagnostic.set(Some(msg.clone()));
                        self.notice(msg, true);
                    } else {
                        self.edit(|s| s.skin.id = id.clone());
                    }
                }
                if skin_compat_block.is_none()
                    && let Some(diags) = self
                        .ui
                        .plugins
                        .validation_diagnostics
                        .with_untracked(|map| map.get(&id).cloned())
                {
                    for diag in diags {
                        self.notice(diag.message, true);
                    }
                }
                if self.settings.sound.pack.as_deref() == Some(id.as_str()) {
                    // Re-sync and re-decode unconditionally: audio files may have
                    // changed under the same ID even when `sounds.toml` did not.
                    self.sync_sound_pack();
                    self.apply_skin();
                    self.load_sounds();
                } else if self.appearance.registry.entry(&id).is_none()
                    && self
                        .appearance
                        .registry
                        .sound_pack(&id)
                        .is_some_and(|p| p.pack.is_some())
                {
                    self.edit(|s| s.sound.pack = Some(id.clone()));
                }
                let has_script = self
                    .appearance
                    .registry
                    .packages()
                    .into_iter()
                    .any(|(m, _)| {
                        m.meta.id == id
                            && m.capabilities
                                .contains(&nanatype_theme::PackageCapability::Script)
                    });
                if has_script && !self.settings.enabled_plugins.contains(&id) {
                    self.open_settings_target(crate::ui::settings::Page::StreamExtend, 2, false);
                    self.package_msg(PackageMsg::RequestActivation(id));
                }
            }
            Err(errors) => {
                let detail = crate::ui::scene::format_skin_diagnostics(&errors);
                let text = format!("{}: {detail}", self.ui.now_t("skins-import-failed"));
                self.ui.plugins.import_diagnostic.set(Some(text.clone()));
                self.notice(text, true);
            }
        }
    }

    fn import_sticker_folders(&mut self, paths: Vec<PathBuf>) {
        if !paths.iter().any(|p| p.is_dir()) {
            self.notice(self.ui.now_t("stickers-drop-folder-only"), true);
            return;
        }
        self.edit(|s| crate::stickers::add_folders(&mut s.assets.sticker_dirs, &paths));
    }

    // ---- update ---------------------------------------------------------------

    pub(super) fn sync_plugins(&mut self) {
        self.integrations.plugins.sync(
            &self.appearance.registry,
            &self.settings.enabled_plugins,
            &self.settings.plugin_approvals,
            self.ctx.clone(),
            self.ui,
        );
    }

    pub fn update(&mut self, msg: Msg) {
        match msg {
            Msg::Host(_) => {
                debug_assert!(false, "HostMsg must be handled by Host");
            }
            Msg::Speech(m) => self.speech_msg(m),
            Msg::Script(m) => self.script_msg(m),
            Msg::Tts(m) => self.tts_msg(m),
            Msg::Package(m) => self.package_msg(m),
            Msg::Sticker(m) => self.sticker_msg(m),
            Msg::Editor(m) => self.editor_msg(m),
            Msg::Window(m) => self.window_msg(m),
            Msg::Skin(m) => self.skin_msg(m),
            Msg::Chat(m) => self.chat_msg(m),
            Msg::Twitch(m) => self.twitch_msg(m),
            Msg::BliveFeed(m) => self.blive_feed_msg(m),
            Msg::Obs(m) => self.obs_msg(m),
            Msg::History(m) => self.history_msg(m),
            Msg::Backup(m) => self.backup_msg(m),
            Msg::Profile(m) => self.profile_msg(m),
            Msg::Lyrics(m) => self.lyrics_msg(m),
            #[cfg(feature = "updates")]
            Msg::Update(m) => self.update_msg(m),
            Msg::Core(cmd) => {
                if matches!(cmd, Cmd::DraftChanged(_)) {
                    self.draft.bump_version();
                    self.speech_user_edit();
                }
                self.run(cmd);
            }
            Msg::Edit(f) => {
                self.edit(f);
            }
            Msg::Hotkey(action) => self.hotkey(action),
            Msg::RecordHotkey(action) => self.record_hotkey(action),
            Msg::HotkeyCaptured(hotkey) => self.hotkey_captured(hotkey),
            Msg::HotkeyStatus(status) => {
                let has_new_conflict = self.ui.settings_ui.hotkeys.with_untracked(|prev| {
                    status.iter().any(|(action, state)| {
                        *state == crate::services::hotkeys::HotkeyState::Conflict
                            && prev.get(action) != Some(state)
                    })
                });
                self.ui.settings_ui.hotkeys.set(Arc::new(status));
                if has_new_conflict {
                    self.notice(self.ui.now_t("hotkeys-conflict-toast"), true);
                }
            }
            Msg::InputHwnd(hwnd) => self.shell.hotkeys.set_input_window(hwnd),
            Msg::QuickHwnd(hwnd) => {
                self.shell.quick.set_hwnd(hwnd);
                self.sync_quick();
            }
            Msg::QuickSend(text) => self.quick_send(&text),
            Msg::QuickHide => self.hide_quick(),
            Msg::PickFile(target) => self.pick(target),
            Msg::FontsScanned(families) => {
                self.appearance.installed_fonts = families;
                self.publish_fonts();
            }
            Msg::ImportFont(target) => {
                self.appearance.font_import_for = Some(target);
                self.pick(FileTarget::ImportFont);
            }
            Msg::OpenFolder(path) => crate::shell::reveal(&path),
            Msg::ExportDiagnostics => self.export_diagnostics(),
            Msg::DiagnosticsExported(result) => self.diagnostics_exported(result),
            Msg::OpenUrl(url) => crate::shell::open_url(url),
            Msg::CopyText(text) => self.copy_text(text),
            Msg::PlaySample => self.play_sample(),
            Msg::AvatarAuthorize(sink) => self.avatar_authorize(sink),
            Msg::AvatarRefresh(sink) => self.avatar_refresh(sink),
            Msg::Notice {
                text,
                error,
                source,
            } => self.notice_from(text, error, source),
            Msg::DismissNotice(id) => {
                let mut notices = (*self.ui.status.notices.get_untracked()).clone();
                let before = notices.len();
                notices.retain(|n| n.id != id);
                if notices.len() != before {
                    self.ui.status.notices.set(Arc::new(notices));
                }
            }
            Msg::TrayErrorExpired(id) => self.tray_error_expired(id),
            Msg::Interact(m) => self.interact_msg(m),
            Msg::ResetChatStats => {
                self.session.chat_scene.reset_stats();
                self.publish_chat_scene();
                self.notice(self.ui.now_t("windows-custom-stats-done"), false);
            }
            Msg::SceneTick => {
                self.session.scene_tick = false;
                self.scene_tick();
            }
            Msg::OutputCleanup => self.refresh_output_status(),
            Msg::Wake { epoch, reason } => self.run(Cmd::Wake { epoch, reason }),
            Msg::Cue(kind) => self.run(Cmd::CueFired(kind)),
            Msg::Audio(status) => self.audio_status(status),
            Msg::RefreshAudio => {
                use crate::ui::EditShared;
                let devices = nanatype_audio::list_devices();
                self.ui.status.audio.edit(|a| {
                    a.devices = devices;
                });
            }
            Msg::Bridge(status) => self.bridge_status(status),
            Msg::Quit => self.quit(),
        }
    }

    // ---- live chat ----------------------------------------------------------

    pub(super) fn chat_messages(&mut self, messages: Vec<Arc<ChatMessage>>) {
        let mut active = Vec::with_capacity(messages.len());
        let mut assets = Vec::new();
        let mut external_items = Vec::new();
        let locale = self.ui.locale.get_untracked();
        let filter = self.settings.history.chat.filter.clone();

        for message in messages {
            let epoch = match message.platform {
                crate::chat::Platform::Blivechat => self
                    .integrations
                    .blive
                    .epoch(crate::ui::BliveFeedKind::Blivechat),
                crate::chat::Platform::Laplace => self
                    .integrations
                    .blive
                    .epoch(crate::ui::BliveFeedKind::Laplace),
                crate::chat::Platform::Comet => self
                    .integrations
                    .blive
                    .epoch(crate::ui::BliveFeedKind::Comet),
                crate::chat::Platform::Twitch => self.integrations.twitch.epoch(),
            };
            if message.epoch != 0 && message.epoch != epoch {
                continue;
            }
            let include = !self.session.live_chat.echo(&message);
            assets.extend(media::message_assets(&message));
            if include && message.passes(&filter) {
                let item = message.history_item(locale);
                self.tts_chat(&item.doc);
                external_items.push(nanatype_core::ExternalItem::with_meta(
                    item,
                    message.external_meta(),
                ));
            }
            active.push((message, include));
        }
        if active.is_empty() {
            return;
        }
        self.ensure_urls(assets);
        if !external_items.is_empty() {
            match chat::handle_command(
                &mut self.session.core,
                Cmd::ExternalBatch(external_items),
                self.draft.policy,
                clock::now_ms(),
            ) {
                Ok(fx) => {
                    self.apply_effects(fx);
                }
                Err(()) => {
                    self.notice(self.ui.now_t("chat-images-unavailable"), true);
                }
            }
        }
        let now = crate::clock::unix_of(crate::clock::now_ms());
        for (message, include) in active {
            let avatar = message.user.avatar.as_ref().and_then(|a| {
                self.ui
                    .asset_urls
                    .with_untracked(|urls| urls.get(&a.to_string()).cloned())
            });
            self.session.chat_scene.push(&message, avatar, now, include);
            self.session.chat.push_back(message);
            while self.session.chat.len() > CHAT_CAP {
                self.session.chat.pop_front();
            }
        }
        self.publish_chat_scene();
        self.publish_chat();
    }

    fn publish_chat_scene(&mut self) {
        let now = crate::clock::unix_of(crate::clock::now_ms());
        if let Some(state) = self.session.chat_scene.snapshot(now) {
            self.ui.chat_scene.set(state);
        }
    }

    fn interact_msg(&mut self, msg: crate::msg::InteractMsg) {
        use crate::msg::InteractMsg as M;
        let now = crate::clock::unix_of(crate::clock::now_ms());
        let cfg = &self.settings.interaction;
        let (title, options, secs) = (
            cfg.vote_title.clone(),
            cfg.vote_option_list(),
            cfg.vote_secs,
        );
        let msg = match msg {
            M::ToggleVote if self.session.chat_scene.vote_open() => M::EndVote,
            M::ToggleVote => M::StartVote,
            other => other,
        };
        if matches!(msg, M::ToggleCountdown | M::ResetCountdown) {
            if self.session.chat_scene.stream(|s| {
                if msg == M::ToggleCountdown {
                    s.countdown.toggle(now);
                } else {
                    s.countdown.reset();
                }
                true
            }) {
                self.publish_chat_scene();
                self.scene_tick();
            }
            return;
        }
        if msg == M::StartVote && options.len() < 2 {
            self.notice(self.ui.now_t("interact-vote-need-options"), true);
            return;
        }
        let changed = self.session.chat_scene.interact(|i| match msg {
            M::ToggleVote | M::ToggleCountdown | M::ResetCountdown => false,
            M::StartVote => {
                i.start_vote(title, options, now, secs);
                true
            }
            M::EndVote => i.end_vote(),
            M::ClearVote => i.clear_vote(),
            M::NextSong => i.next_song(),
            M::RemoveSong(seq) => i.remove_song(seq),
            M::ClearSongs => i.clear_songs(),
        });
        if changed {
            self.publish_chat_scene();
        }
        if msg == M::StartVote {
            self.scene_tick();
        }
    }

    /// Song request rules, counted keywords, the counter, the countdown's
    /// length and the to-do list, from settings.
    fn sync_interaction(&mut self) {
        let cfg = &self.settings.interaction;
        let next = crate::domain::interact::SongConfig {
            enabled: cfg.songs_enabled,
            keyword: cfg.song_keyword.clone(),
            cancel_keyword: cfg.song_cancel_keyword.clone(),
            per_user: cfg.song_per_user,
            cap: cfg.song_cap,
        };
        let keywords = cfg.keyword_list();
        let todos: Vec<crate::domain::stream::TodoScene> = cfg
            .todos
            .iter()
            .map(|t| crate::domain::stream::TodoScene {
                text: t.text.clone(),
                done: t.done,
            })
            .collect();
        let (label, value) = (cfg.counter_label.clone(), cfg.counter_value);
        let (cd_label, cd_ms) = (
            cfg.countdown_label.clone(),
            u64::from(cfg.countdown_secs) * 1000,
        );
        let tracker = &mut self.session.chat_scene;
        tracker.interact(|i| {
            i.config = next;
            false
        });
        tracker.set_keywords(keywords);
        tracker.stream(|s| {
            let before = s.clone();
            s.counter_label = label;
            s.counter = value;
            if *s.todos != todos {
                s.todos = Arc::new(todos);
            }
            s.countdown.label = cd_label;
            s.countdown.set_total(cd_ms);
            *s != before
        });
        self.publish_chat_scene();
    }

    /// Dictation stopped: a caption still being heard is done.
    pub(super) fn end_caption(&mut self) {
        let s = self.session.chat_scene.stream_state();
        if s.caption_partial {
            let text = s.caption.clone();
            self.speech_caption(&text, false);
        }
    }

    /// The OBS program scene, for `stream.obs.*`.
    pub(super) fn sync_obs_scene(&mut self) {
        let (connected, scene) = self.ui.status.obs.with_untracked(|o| {
            (
                matches!(o.status, nanatype_obs::ObsStatus::Connected),
                o.scene.as_ref().map(|s| s.name.clone()).unwrap_or_default(),
            )
        });
        let changed = self.session.chat_scene.stream(|s| {
            let changed = s.obs_connected != connected || s.obs_scene != scene;
            s.obs_connected = connected;
            s.obs_scene = scene;
            changed
        });
        if changed {
            self.publish_chat_scene();
        }
    }

    /// Dictation heard `text`, for `stream.caption.*`.
    pub(super) fn speech_caption(&mut self, text: &str, partial: bool) {
        let now = crate::clock::unix_of(crate::clock::now_ms());
        let linger = u64::from(self.settings.interaction.caption_secs.max(1)) * 1000;
        self.session.chat_scene.caption(text, partial, now, linger);
        self.publish_chat_scene();
        self.scene_tick();
    }

    /// Move the clock, the Super Chat pins and a timed vote on, then come back
    /// on the next whole second while a custom overlay or a timed vote needs it.
    fn scene_tick(&mut self) {
        let wall = crate::clock::unix_of(crate::clock::now_ms());
        let has_plugins = self.integrations.plugins.has_running();
        let needed = !self.settings.overlays.custom.is_empty()
            || self.session.chat_scene.vote_timed()
            || self.session.chat_scene.ticking(wall)
            || has_plugins;
        if !needed || self.session.scene_tick {
            return;
        }
        if has_plugins {
            self.integrations.plugins.tick();
        }
        self.ui
            .clock_scene
            .set_if_changed(crate::domain::ClockSceneState::now());
        self.publish_chat_scene();
        let wall = crate::clock::unix_of(crate::clock::now_ms());
        self.session.scene_tick = true;
        self.session.scheduler.post_after(
            Duration::from_millis(1000 - wall % 1000 + 5),
            Msg::SceneTick,
        );
    }

    fn publish_chat(&mut self) {
        self.ui
            .chat
            .messages
            .set(Arc::new(self.session.chat.iter().cloned().collect()));
        if self.draft.completer.open.is_some() {
            self.refresh_completion();
        }
    }

    fn mention(&mut self, seq: u64, reply: bool) {
        let Some(message) = self
            .session
            .chat
            .iter()
            .rev()
            .find(|m| m.seq == seq)
            .cloned()
        else {
            return;
        };
        if reply {
            let locale = self.ui.locale.get_untracked();
            self.run(Cmd::SetReply(Some(message.quote(locale))));
        } else {
            self.insert_inline(Inline::Mention(nanatype_model::Mention::new(
                message.user.clone(),
            )));
        }
        self.ui.chat.target.set(Some(seq));
        self.draft.focus_editor = true;
        let text = self.ui.tr(
            if reply {
                "chat-replying"
            } else {
                "chat-inserted"
            },
            &[("name", message.user.name.as_str().into())],
        );
        self.shell.toasts.push(ToastRequest::new(
            text,
            nana_ui_core::ToastTone::Success,
            1600,
            false,
        ));
        if reply && !self.ui.input.chat_open.get_untracked() {
            self.set_input_chat_open(true);
        }
        self.show_input_window();
    }

    /// Show the input window for a hotkey and bring it forward.
    fn raise_input(&mut self) {
        self.show_input_window();
        // Carbon does not grant foreground the way WM_HOTKEY does, and
        // AppKit has to be touched on this thread.
        #[cfg(target_os = "macos")]
        {
            hotkeys::activate(self.shell.hotkeys.input_window());
        }
    }

    /// Bring up the quick input bar, centred and focused.
    fn show_quick(&mut self) {
        self.shell.quick.show();
        self.shell
            .commands
            .push(WindowCommand::Focus(WindowKind::Quick.id()));
        #[cfg(target_os = "macos")]
        {
            hotkeys::activate(self.shell.hotkeys.quick_window());
        }
        #[cfg(windows)]
        {
            // WM_HOTKEY owns the foreground right; request activation there even
            // when the Quick HWND is published after this callback.
            self.shell.hotkeys.request_quick_activation();
        }
    }

    fn hide_quick(&mut self) {
        self.hide_quick_preserving_draft();
        self.ui.input.quick_text.set_if_changed(String::new());
    }

    pub(crate) fn hide_quick_preserving_draft(&mut self) {
        self.shell.quick.hide();
        #[cfg(windows)]
        self.shell.hotkeys.cancel_quick_activation();
    }

    /// Send the bar's line as typed: escaped, so `[` or `/` stay text.
    fn quick_send(&mut self, text: &str) {
        let text = text.trim();
        if text.is_empty() {
            return;
        }
        let doc = Document::plain(text);
        self.run(Cmd::SendMarkup(serialize(&doc)));
        self.hide_quick();
        if !self.settings.overlays.display.visible
            && !self.settings.output.display.enabled
            && !self.input_visible()
        {
            self.notice(self.ui.now_t("wb-no-output-hint"), false);
            return;
        }
        let count = self.session.core.queued();
        let feedback = if count > 0 {
            self.ui.tr("chat-queued", &[("count", count.into())])
        } else {
            format!("{} ✓", self.ui.now_t("status-sent"))
        };
        self.shell
            .toasts
            .push(crate::ui::feedback::ToastRequest::new(
                feedback,
                nana_ui_core::ToastTone::Success,
                crate::ui::feedback::SENT_MS,
                false,
            ));
    }

    /// Publish the quick bar's HWND to the hotkey worker while summon presence or
    /// the bar itself wants it.
    fn sync_quick(&mut self) {
        let summon = self.settings.general.input_presence == InputPresence::Summon;
        let hwnd = if summon || self.quick_bar_open() {
            self.shell.quick.hwnd()
        } else {
            0
        };
        self.shell.hotkeys.set_quick_window(hwnd);
    }

    /// The quick bar's window closed: reset its visible state so it opens again.
    pub(crate) fn quick_closed(&mut self) {
        self.shell.quick.closed();
        #[cfg(windows)]
        self.shell.hotkeys.cancel_quick_activation();
        self.shell.hotkeys.set_quick_window(0);
    }

    /// The chat messages the panel lists, oldest first.
    pub(super) fn chat_shown(&self) -> Vec<u64> {
        self.ui.chat.messages.with_untracked(|rows| {
            crate::ui::danmaku::shown(rows, &self.settings.integrations.chat.panel)
        })
    }

    fn set_input_visibility(&mut self, visible: bool) {
        let mut input_visible = self.shell.input_visible;
        self.edit(|s| crate::windows::set_input_visibility(s, &mut input_visible, visible));
        self.shell.input_visible = input_visible;
    }

    fn hotkey(&mut self, action: GlobalAction) {
        match action {
            GlobalAction::Summon => {
                self.raise_input();
            }
            GlobalAction::QuickInput => {
                if self.quick_bar_open() {
                    self.hide_quick();
                } else {
                    self.show_quick();
                }
            }
            GlobalAction::ShowChat => {
                self.chat_msg(ChatMsg::Show);
            }
            GlobalAction::ReplyLatest => {
                if let Some(&seq) = self.chat_shown().last() {
                    self.mention(seq, true);
                }
                self.raise_input();
            }
            GlobalAction::QuickPhrases => {
                self.set_input_popup(crate::ui::InputPopupPanel::Phrases);
                self.raise_input();
            }
            GlobalAction::Continue => self.run(Cmd::Continue),
            GlobalAction::Skip => self.run(Cmd::Skip),
            GlobalAction::Clear => self.run(Cmd::ClearDisplay),
            GlobalAction::ToggleMode => {
                self.edit(|s| {
                    s.general.input_mode = match s.general.input_mode {
                        nanatype_settings::InputMode::Compose => {
                            nanatype_settings::InputMode::Mirror
                        }
                        nanatype_settings::InputMode::Mirror
                        | nanatype_settings::InputMode::Script => {
                            nanatype_settings::InputMode::Compose
                        }
                    }
                });
                let mode_key = match self.settings.general.input_mode {
                    nanatype_settings::InputMode::Compose => "mode-compose",
                    nanatype_settings::InputMode::Mirror => "mode-mirror",
                    nanatype_settings::InputMode::Script => "mode-script",
                };
                let label = self.ui.now_t(mode_key);
                self.notice(
                    self.ui.tr("mode-switched-toast", &[("mode", label.into())]),
                    false,
                );
            }
            GlobalAction::ToggleOverlays => {
                self.edit(|s| {
                    let show = !(s.overlays.display.visible
                        || s.overlays.history.visible
                        || (s.history.chat.separate && s.overlays.danmaku.visible));
                    s.overlays.display.visible = show;
                    s.overlays.history.visible = show;
                    if s.history.chat.separate {
                        s.overlays.danmaku.visible = show;
                    }
                });
            }
            GlobalAction::Phrase(i) => self.editor_msg(EditorMsg::InsertPhrase(i)),
            GlobalAction::ToggleLock
            | GlobalAction::Replay
            | GlobalAction::ToggleHistory
            | GlobalAction::ToggleLyrics
            | GlobalAction::NextCharacter
            | GlobalAction::PrevCharacter
            | GlobalAction::NextProfile
            | GlobalAction::ToggleVote
            | GlobalAction::NextSong
            | GlobalAction::ToggleCountdown
            | GlobalAction::CounterUp
            | GlobalAction::CounterDown
            | GlobalAction::Character(_) => {
                if let Some(msg) = action.message() {
                    self.update(msg);
                }
            }
            GlobalAction::Profile(i) => {
                if let Some(p) = self.settings.hotkeys.profiles.get(i) {
                    let id = p.id.clone();
                    self.profile_msg(crate::msg::ProfileMsg::Switch(id));
                }
            }
        }
    }

    pub fn open_settings(&mut self) {
        if self.ui.settings_ui.page.get_untracked() == crate::ui::settings::Page::AssetsVoice {
            self.speech_inventory();
            self.session.tts.engine.request_voices();
        }
        self.shell.windows.request_settings();
        if self.shell.windows.is_open(WindowKind::Settings)
            && let Some(h) = self.shell.windows.handle(WindowKind::Settings)
        {
            drop(h.set_visible(true));
        }
    }

    pub fn window_size(&self, kind: WindowKind) -> (f32, f32) {
        self.window_size_for(&crate::windows::ManagedWindow::from(kind))
    }

    pub fn window_size_for(&self, win: &crate::windows::ManagedWindow) -> (f32, f32) {
        if let crate::windows::ManagedWindow::Overlay(overlay) = win {
            return self.ui.external_templates.with_untracked(|ext| {
                self.ui.custom_overlay_skins.with_untracked(|custom_skins| {
                    overlay.size_with_templates(
                        &self.appearance.skin,
                        &self.appearance.lyrics_skin,
                        ext,
                        custom_skins,
                        &self.settings,
                    )
                })
            });
        }
        let kind = win.kind().expect("non-overlay has WindowKind");
        crate::windows::own_size(kind, self.zoom(kind))
            .unwrap_or_else(|| crate::windows::size_of(kind, &self.appearance.skin, &self.settings))
    }

    /// Native window state for this frame.
    pub fn reconcile_windows(&mut self) -> Vec<WindowCommand> {
        self.sync_quick();
        let mut out = std::mem::take(&mut self.shell.commands);
        let locale = self.ui.locale.get_untracked();
        let system_text = self.ui.settings_ui.system_text_scale.get_untracked();
        let quick_visible = self.quick_bar_open();
        let external = self.ui.external_templates.get_untracked();
        let custom_skins = self.ui.custom_overlay_skins.get_untracked();
        out.extend(self.shell.windows.reconcile_with_scenes(
            &self.appearance.skin,
            &self.appearance.lyrics_skin,
            &external,
            &custom_skins,
            &self.settings,
            locale,
            system_text,
            self.shell.input_visible,
            quick_visible,
        ));
        self.save_geometry();
        out
    }

    pub(crate) fn claim_first_tray_hint(settings: &mut Settings) -> bool {
        if settings.general.tray_hint_shown {
            return false;
        }
        settings.general.tray_hint_shown = true;
        true
    }

    pub(crate) fn minimize_input_to_tray(&mut self) {
        self.ui.input.close_prompt_open.set_if_changed(false);
        if self.shell.tray.is_none() {
            self.notice(self.ui.now_t("err-tray-unavailable"), true);
            return;
        }
        self.set_input_visibility(false);
        if !self.settings.general.tray_hint_shown {
            self.edit(|s| {
                let _ = Self::claim_first_tray_hint(s);
            });
            self.shell.windows.show_tray_hint();
            self.schedule_tray_hint_dismiss();
        }
    }

    pub(crate) fn request_input_close(&mut self) {
        match self.settings.general.close_action {
            nanatype_settings::CloseAction::Quit => self.quit(),
            nanatype_settings::CloseAction::MinimizeToTray => self.minimize_input_to_tray(),
            nanatype_settings::CloseAction::Ask => {
                self.ui.input.close_prompt_open.set(true);
                self.shell.windows.request_focus(WindowKind::Input);
                if let Some(h) = self.shell.windows.handle(WindowKind::Input) {
                    drop(h.focus());
                }
            }
        }
    }

    pub fn update_result(&mut self) -> RuntimeProgramUpdate {
        // Publish visibility independently of the native window's frame.
        let shown = self.input_visible();
        if self.ui.input.shown.get_untracked() != shown {
            self.ui.input.shown.set(shown);
        }
        self.ui
            .input
            .script_window_open
            .set_if_changed(self.shell.windows.script_wanted());
        let window_commands = self.reconcile_windows();
        self.sync_tray();
        RuntimeProgramUpdate {
            window_commands,
            exit: self.shell.quitting,
            ..RuntimeProgramUpdate::default()
        }
    }
}

/// Debug demo: type a line through the editor's own command path (what the
/// toolbar and keyboard drive), then send it.
fn demo_editor(ctx: &RuntimeProgramContext<Msg>) {
    use crate::msg::Tool;
    use nana_ui::runtime::RichEditCommand as C;
    use nanatype_model::{Continuous, ContinuousKind, Inline, Marker};
    let text = |t: &str| Msg::Editor(EditorMsg::Command(C::InsertText(t.into())));
    let steps = [
        text("你好，这是"),
        Msg::Editor(EditorMsg::Tool(Tool::Bold)),
        text("粗体"),
        Msg::Editor(EditorMsg::Tool(Tool::Bold)),
        text("和"),
        Msg::Editor(EditorMsg::Tool(Tool::Effect(Continuous::new(
            ContinuousKind::Wave,
        )))),
        text("波浪"),
        Msg::Editor(EditorMsg::Tool(Tool::Effect(Continuous::new(
            ContinuousKind::Wave,
        )))),
        Msg::Editor(EditorMsg::Tool(Tool::Insert(Inline::Marker(
            Marker::Wait { ms: 400 },
        )))),
        Msg::Editor(EditorMsg::Tool(Tool::Color(
            "#e8505b".parse().expect("colour"),
        ))),
        text("红色！"),
    ];
    std::thread::sleep(Duration::from_millis(1500));
    for step in steps {
        ctx.dispatch(step);
        std::thread::sleep(Duration::from_millis(120));
    }
    std::thread::sleep(Duration::from_millis(2500));
    ctx.dispatch(Msg::Core(Cmd::Send));
}

/// `doc` with picked files reduced to their names.
pub(crate) fn without_local_paths(doc: &Document) -> Document {
    let mut doc = doc.clone();
    for inline in doc.paragraphs.iter_mut().flat_map(|p| p.inlines.iter_mut()) {
        if let Inline::Atom(atom) = inline
            && let AssetRef::File(path) = &atom.asset
        {
            let name = std::path::Path::new(path)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            atom.asset = AssetRef::File(name);
        }
    }
    doc
}

/// The runtime can end without `Msg::Quit` (logout, a platform close): the
/// debounced writer still gets to put queued settings down. (Signals may be
/// gone by now, so geometry is not re-read here.)
impl Drop for App {
    fn drop(&mut self) {
        crate::ui::shader_effects::close_guard();
        if !self.shell.quitting {
            self.shell.persist.flush(Duration::from_secs(2));
            nanatype_diag::marker("exit without quit");
            nanatype_diag::flush_for_exit();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::App;
    use nanatype_settings::Settings;

    #[test]
    fn tray_hint_claims_only_once() {
        let mut settings = Settings::default();
        assert!(!settings.general.tray_hint_shown);
        assert!(App::claim_first_tray_hint(&mut settings));
        assert!(settings.general.tray_hint_shown);
        assert!(!App::claim_first_tray_hint(&mut settings));
    }
}
