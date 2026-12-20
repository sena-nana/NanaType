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
pub mod secret;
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
use nana_ui_platform::{WindowId, host::WindowCommand};
use nanatype_core::Cmd;
use nanatype_markup::serialize;
use nanatype_model::{AssetRef, Document, Inline};
use nanatype_settings::{GeometryStore, InputKeys, InputPresence, LoadNote, Settings};
use nanatype_skin::SkinRegistry;

use crate::chat::{ChatMessage, ChatMessageUiExt as _};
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
use crate::windows::{AppWindow, OverlayId, QuickBarState, WindowManager};

pub use appearance::AppearanceState;
#[doc(hidden)]
pub use draft::sync_rich_draft;
pub use draft::{DraftController, DraftFence, DraftPolicy};
pub use integrations::IntegrationsHub;
pub use media::MediaHub;
pub use session::SessionController;
pub use shell::{AppDirty, SettingsSections, ShellState};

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
    pub dirty: AppDirty,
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
        if settings.general.input_presence == InputPresence::Resident && !settings.input.visible {
            settings.input.visible = true;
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
        let ui = startup::ui(ctx, &settings, &skin, locale, system_dark);

        let workers = startup::Workers::start(&paths, &settings, post.clone());
        let mut core = crate::core_bridge::core_from_settings(&settings, &skin);
        core.handle(
            Cmd::SetReducedMotion(settings.playback.reduced_motion),
            clock::now_ms(),
        );
        let obs_password = {
            let post = post.clone();
            secret::LazySecret::new(
                &paths.config,
                "obs-websocket",
                secret::SecretSlot::ObsPassword,
                &crate::diag::OBS_SECRET_FAILED,
                false,
                move |e| post(Msg::System(crate::msg::SystemMsg::Secret(e))),
            )
        };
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
            audio_devices_ticket: 0,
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
            dirty: AppDirty::ALL,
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
            Msg::System(crate::msg::SystemMsg::FontsScanned(Arc::new(
                crate::fonts::scan_installed(),
            )))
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
        self.mark_dirty(AppDirty::TRAY);
        self.session.scheduler.post_after(
            Duration::from_millis(feedback::NOTICE_MS),
            Msg::System(crate::msg::SystemMsg::DismissNotice(id)),
        );
        if error {
            self.session.scheduler.post_after(
                Duration::from_secs(TRAY_ERROR_SECS),
                Msg::System(crate::msg::SystemMsg::TrayErrorExpired(id)),
            );
        }
    }

    /// The input window is on screen (or about to be).
    pub fn input_visible(&self) -> bool {
        self.shell.windows.is_open(&AppWindow::Input)
            && crate::windows::desired(
                &AppWindow::Input,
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
        let locale = self.ui.chrome.locale.get_untracked();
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
                    &AppWindow::Input,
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
        let locale = self.ui.chrome.locale.get_untracked();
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
        if self.shell.windows.geometry_dirty {
            self.shell.windows.geometry_dirty = false;
            self.shell.geometry_save_scheduled = false;
            self.shell
                .persist
                .json(self.shell.paths.geometry(), &self.shell.windows.geometry);
        }
    }

    pub fn mark_dirty(&mut self, dirty: AppDirty) {
        self.dirty.insert(dirty);
    }

    pub fn take_dirty(&mut self) -> AppDirty {
        self.dirty.take()
    }

    fn apply_settings(&mut self, next: Settings) -> bool {
        if next == self.settings {
            return false;
        }
        self.ui
            .input
            .dock
            .set_if_changed(next.input.folded_controls);
        self.ui.input.chat_open.set_if_changed(next.input.chat_open);
        self.apply_settings_diff(next)
    }

    /// Edit `self.settings` using a section-scoped sanitizer and commit only if
    /// the sanitized state actually changed, computing dirty domains from
    /// [`SettingsSections::diff`].
    pub(crate) fn edit_settings(
        &mut self,
        sanitize: impl FnOnce(&mut Settings) -> bool,
        edit: impl FnOnce(&mut Settings) -> bool,
    ) -> bool {
        let mut next = self.settings.clone();
        if !edit(&mut next) {
            return false;
        }
        sanitize(&mut next);
        if next == self.settings {
            return false;
        }
        self.apply_settings_diff(next)
    }

    fn apply_settings_diff(&mut self, next: Settings) -> bool {
        let prev = std::mem::replace(&mut self.settings, next);
        let sections = SettingsSections::diff(&prev, &self.settings);
        self.apply_settings_sections(Some(&prev.performance), sections);
        true
    }

    fn apply_settings_sections(
        &mut self,
        prev_performance: Option<&nanatype_settings::PerformanceSettings>,
        sections: SettingsSections,
    ) {
        self.mark_dirty(AppDirty::WINDOWS | AppDirty::TRAY);
        if sections.any(
            SettingsSections::OUTPUT
                | SettingsSections::OBS
                | SettingsSections::LOCALE
                | SettingsSections::SKIN
                | SettingsSections::SKIN_LOOK
                | SettingsSections::OVERLAY_SKINS
                | SettingsSections::CUSTOM_OVERLAY_STRUCTURE
                | SettingsSections::CUSTOM_OVERLAY_GEOMETRY
                | SettingsSections::CORE_CONFIG,
        ) {
            self.mark_dirty(AppDirty::OUTPUTS);
        }
        if sections.any(
            SettingsSections::CHROME
                | SettingsSections::ZOOM
                | SettingsSections::LOCALE
                | SettingsSections::SKIN
                | SettingsSections::SKIN_LOOK
                | SettingsSections::OVERLAY_SKINS
                | SettingsSections::REDUCED_MOTION
                | SettingsSections::CUSTOM_OVERLAY_STRUCTURE,
        ) {
            self.mark_dirty(AppDirty::DOC_ENV);
        }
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
                .chrome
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
            self.ui.chrome.locale.set(locale);
            if let Some(tray) = &self.shell.tray {
                tray.relabel(&I18N, locale);
            }
            self.refresh_skin_rows();
            // The font stack follows the language.
            self.apply_skin();
            for win in AppWindow::FIXED {
                if let Some(id) = win.fixed_id() {
                    self.shell.commands.push(WindowCommand::SetTitle {
                        id,
                        title: win.title(&self.settings, locale),
                    });
                }
            }
        }
        if sections.contains(SettingsSections::SKIN) {
            self.reload_skin(false);
        } else if sections.contains(SettingsSections::SKIN_LOOK) {
            if sections.contains(SettingsSections::SKIN_PROFILE) {
                self.register_fonts();
            }
            self.apply_skin();
        } else if sections
            .any(SettingsSections::OVERLAY_SKINS | SettingsSections::CUSTOM_OVERLAY_STRUCTURE)
        {
            // The display window's template may have turned the typewriter
            // into a single-line subtitle bar, or back; a skin that changes
            // for it syncs the other windows itself.
            if !(sections.contains(SettingsSections::OVERLAY_SKINS) && self.apply_skin()) {
                self.sync_overlay_skins();
            }
            self.refresh_external_template_owners();
            self.apply_saved_sizes();
        }
        if sections.contains(SettingsSections::CUSTOM_OVERLAY_STRUCTURE) {
            self.scene_tick();
        }
        if sections.any(
            SettingsSections::SKIN_LOOK
                | SettingsSections::SKIN_PROFILE
                | SettingsSections::OVERLAY_SKINS
                | SettingsSections::CUSTOM_OVERLAY_STRUCTURE,
        ) && self.integrations.plugins.has_running()
        {
            self.integrations
                .plugins
                .broadcast_event(&nanatype_plugins::HostEvent::ParamChange {
                    skin: self.settings.skin.id.clone(),
                });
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
            self.apply_performance(prev_performance);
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
            self.scene_tick();
        }
        if sections.contains(SettingsSections::CORE_CONFIG) {
            let fx = self.session.core.handle(
                Cmd::SetConfig(Box::new(nanatype_core::CoreConfig::from(&self.settings))),
                clock::now_ms(),
            );
            self.apply_effects(fx);
        }

        self.ui.chrome.settings.set(Arc::new(self.settings.clone()));

        if sections.contains(SettingsSections::LYRICS) {
            self.lyrics_configure();
        } else if sections.any(
            SettingsSections::OVERLAY_SKINS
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
                .chrome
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
        // A hotkey or the tray can switch it unseen: say what changed.
        if sections.contains(SettingsSections::INPUT_MODE)
            && self.settings.general.input_mode == nanatype_settings::InputMode::Mirror
        {
            self.notice(self.ui.now_t("mode-mirror-entered"), false);
        }
        if sections.contains(SettingsSections::SCRIPT) {
            self.script_mode_changed();
        }
        if sections.contains(SettingsSections::INPUT_EDGE_SNAP) {
            self.sync_input_edge_snap();
        }
        if sections.contains(SettingsSections::ONBOARDING_DONE) {
            self.ui
                .onboarding
                .step
                .set_if_changed(self.settings.general.onboarding_step);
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
    }

    pub(super) fn commit_settings(&mut self, mut next: Settings) -> bool {
        next.sanitize();
        self.apply_settings(next)
    }

    pub fn set_overlay_size_for(
        &mut self,
        overlay: &crate::windows::OverlayId,
        size: Option<[f32; 2]>,
    ) {
        self.settings_msg(crate::msg::SettingsMsg::SetOverlaySize {
            target: overlay.clone(),
            size,
        });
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
        let order: &[AppWindow] = match target {
            FileTarget::InsertImage | FileTarget::LyricsFile => {
                &[AppWindow::Input, AppWindow::Settings]
            }
            FileTarget::ScriptFile => &[AppWindow::Script, AppWindow::Input, AppWindow::Settings],
            FileTarget::ExportHistory(_) => &[
                AppWindow::Overlay(OverlayId::History),
                AppWindow::Settings,
                AppWindow::Input,
            ],
            FileTarget::StickerFolder
                if self.ui.input.popup.get_untracked() == crate::ui::InputPopupPanel::Stickers =>
            {
                &[AppWindow::Input, AppWindow::Settings]
            }
            _ => &[AppWindow::Settings, AppWindow::Input],
        };
        let window = order
            .iter()
            .find(|k| self.shell.windows.is_open((*k).clone()))
            .unwrap_or(&AppWindow::Input);
        if let Some(id) = self.shell.windows.window_id(window).or(window.fixed_id()) {
            self.shell
                .commands
                .push(WindowCommand::OpenFileDialog { id, request });
        }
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
                self.settings_msg(crate::msg::SettingsMsg::SetCharacterAvatar {
                    index: i,
                    path: p,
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
                self.settings_msg(crate::msg::SettingsMsg::SetLyricsLocalDir(Some(p)));
            }
            FileTarget::ImportFont => self.import_font(&path),
        }
    }

    /// Finish an import whose inspection and staging ran in the background.
    pub(crate) fn package_installed(
        &mut self,
        result: Result<
            (
                nanatype_skin::InstallOutcome,
                Box<nanatype_skin::SkinRegistry>,
            ),
            Vec<nanatype_pkg::SkinDiagnostic>,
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
                    nanatype_skin::InstallOutcome::Installed { id } => {
                        let t = self
                            .ui
                            .tr("skins-installed", &[("name", id.as_str().into())]);
                        (id, t)
                    }
                    nanatype_skin::InstallOutcome::Replaced { id, previous } => {
                        let t = self.ui.tr(
                            "skins-replaced",
                            &[("name", id.as_str().into()), ("previous", previous.into())],
                        );
                        (id, t)
                    }
                };
                self.notice(text, false);
                // An updated dependency may change another plugin's reviewed closure.
                self.integrations.plugins.stop_all(self.ui);
                self.sync_plugins();
                let locale = self.ui.chrome.locale.get_untracked();
                let external = self.ui.scene.external_templates.get_untracked();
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
                        self.settings_msg(crate::msg::SettingsMsg::SetSkin(id.clone()));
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
                    self.settings_msg(crate::msg::SettingsMsg::SetSoundPack(Some(id.clone())));
                }
                let has_script = self
                    .appearance
                    .registry
                    .packages()
                    .into_iter()
                    .any(|(m, _)| {
                        m.meta.id == id
                            && m.capabilities
                                .contains(&nanatype_pkg::PackageCapability::Script)
                    });
                if has_script && !self.settings.enabled_plugins.contains(&id) {
                    self.open_settings_target(
                        crate::ui::settings::SettingsRoute::StreamExtend(
                            crate::ui::settings::StreamExtendTab::Packages,
                        ),
                        false,
                    );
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
        self.settings_msg(crate::msg::SettingsMsg::AddStickerFolders(paths));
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
            Msg::Settings(m) => {
                self.settings_msg(m);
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
            Msg::QuickSend(text) => self.quick_send(&text),
            Msg::QuickHide => self.hide_quick(),
            Msg::PickFile(target) => self.pick(target),
            Msg::System(m) => match m {
                crate::msg::SystemMsg::FontsScanned(families) => {
                    self.appearance.installed_fonts = families;
                    self.publish_fonts();
                }
                crate::msg::SystemMsg::AudioDevicesListed { ticket, devices } => {
                    if ticket == self.session.audio_devices_ticket {
                        use crate::ui::EditShared;
                        self.ui.status.audio.edit(|a| {
                            a.devices = devices;
                        });
                    }
                }
                crate::msg::SystemMsg::Secret(event) => self.handle_secret_event(event),
                crate::msg::SystemMsg::DismissNotice(id) => {
                    let mut notices = (*self.ui.status.notices.get_untracked()).clone();
                    let before = notices.len();
                    notices.retain(|n| n.id != id);
                    if notices.len() != before {
                        self.ui.status.notices.set(Arc::new(notices));
                    }
                }
                crate::msg::SystemMsg::TrayErrorExpired(id) => self.tray_error_expired(id),
            },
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
            Msg::RefreshAudio => self.refresh_audio_devices(),
            Msg::Bridge(status) => self.bridge_status(status),
            Msg::Quit => self.quit(),
        }
    }

    // ---- live chat ----------------------------------------------------------

    pub(super) fn chat_messages(&mut self, messages: Vec<Arc<ChatMessage>>) {
        let mut active = Vec::with_capacity(messages.len());
        let mut assets = Vec::new();
        let mut external_items = Vec::new();
        let locale = self.ui.chrome.locale.get_untracked();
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
                    .display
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
            self.ui.scene.chat_scene.set(state);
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
                matches!(o.status, nanatype_bridge::obs::ObsStatus::Connected),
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

    pub(crate) fn overlay_meta(
        &self,
        id: &OverlayId,
    ) -> Option<Arc<crate::ui::scene::CachedTemplateMeta>> {
        self.ui
            .scene
            .resolve_overlay_meta_for(id, &self.settings, &self.appearance.skin)
    }

    #[cfg(test)]
    fn resolve_custom_overlay_template(
        cfg: &nanatype_settings::SceneOverlayConfig,
        settings: &nanatype_settings::Settings,
        active_skin: &nanatype_skin::PreparedSkin,
        overlay_skins: &HashMap<String, appearance::PreparedOverlaySkin>,
        external: &std::collections::BTreeMap<String, nanatype_template::TemplateSpec>,
    ) -> Option<nanatype_template::TemplateSpec> {
        let eff_skin = cfg
            .overlay
            .skin
            .as_deref()
            .map(str::trim)
            .filter(|skin_id| !skin_id.is_empty())
            .filter(|skin_id| !settings.disabled_packages.iter().any(|p| p == *skin_id))
            .filter(|skin_id| *skin_id != settings.skin.id)
            .and_then(|skin_id| overlay_skins.get(skin_id))
            .map(|entry| entry.skin.as_ref())
            .unwrap_or(active_skin);
        crate::canvas::resolve_overlay_template(
            &cfg.template,
            eff_skin,
            Some(external),
            cfg.overlay.force_universal_template,
        )
        .map(|r| r.spec.clone())
    }

    pub(crate) fn custom_overlay_active(&self, id: &str) -> bool {
        let cfg_visible = self
            .settings
            .overlays
            .custom
            .iter()
            .find(|c| c.id == id)
            .is_some_and(|c| c.overlay.visible);
        let out_enabled = self
            .settings
            .output
            .custom
            .get(id)
            .is_some_and(|o| o.enabled);
        cfg_visible || out_enabled
    }

    /// Move the clock, the Super Chat pins and a timed vote on, then come back
    /// on the next whole second while an active custom overlay uses `clock.*`
    /// or a timed widget needs it.
    fn scene_tick(&mut self) {
        let wall = crate::clock::unix_of(crate::clock::now_ms());
        let clock_active = self.settings.overlays.custom.iter().any(|cfg| {
            self.custom_overlay_active(&cfg.id)
                && self
                    .overlay_meta(&OverlayId::Custom(cfg.id.clone()))
                    .is_some_and(|meta| meta.uses_clock)
        });
        let needed = clock_active
            || self.session.chat_scene.vote_timed()
            || self.session.chat_scene.ticking(wall);
        if !needed || self.session.scene_tick {
            return;
        }
        self.ui
            .scene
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
            let locale = self.ui.chrome.locale.get_untracked();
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
        self.mark_dirty(AppDirty::WINDOWS);
        self.shell
            .commands
            .push(WindowCommand::Focus(AppWindow::QUICK_ID));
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
        self.mark_dirty(AppDirty::WINDOWS);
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
        let prev = self.settings.input.visible;
        crate::windows::set_input_visibility(&mut self.settings, &mut input_visible, visible);
        self.shell.input_visible = input_visible;
        if self.settings.input.visible != prev {
            self.ui.chrome.settings.set(Arc::new(self.settings.clone()));
            self.save_settings();
        }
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
            GlobalAction::ToggleMode => {
                let next = match self.settings.general.input_mode {
                    nanatype_settings::InputMode::Compose => nanatype_settings::InputMode::Mirror,
                    nanatype_settings::InputMode::Mirror => nanatype_settings::InputMode::Compose,
                };
                self.settings_msg(crate::msg::SettingsMsg::SetInputMode(next));
                let mode_key = match self.settings.general.input_mode {
                    nanatype_settings::InputMode::Compose => "mode-compose",
                    nanatype_settings::InputMode::Mirror => "mode-mirror",
                };
                let label = self.ui.now_t(mode_key);
                self.notice(
                    self.ui.tr("mode-switched-toast", &[("mode", label.into())]),
                    false,
                );
            }
            GlobalAction::ToggleOverlays => {
                self.settings_msg(crate::msg::SettingsMsg::ToggleAllOverlays);
            }
            GlobalAction::Phrase(i) => self.editor_msg(EditorMsg::InsertPhrase(i)),
            GlobalAction::ToggleLock
            | GlobalAction::ToggleHistory
            | GlobalAction::ToggleLyrics
            | GlobalAction::NextCharacter
            | GlobalAction::PrevCharacter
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
        }
    }

    pub fn open_settings(&mut self) {
        if self.ui.settings_ui.route.get_untracked().page()
            == crate::ui::settings::Page::AssetsVoice
        {
            self.speech_inventory();
            self.session.tts.engine.request_voices();
        }
        self.shell.windows.request_settings();
        self.mark_dirty(AppDirty::WINDOWS);
        if self.shell.windows.is_open(&AppWindow::Settings)
            && let Some(h) = self.shell.windows.handle(&AppWindow::Settings)
        {
            drop(h.set_visible(true));
        }
    }

    pub fn window_size(&self, win: &AppWindow) -> (f32, f32) {
        self.window_size_for(win)
    }

    pub fn window_size_for(&self, win: &AppWindow) -> (f32, f32) {
        if let Some(overlay) = win.overlay() {
            return self.ui.scene.external_templates.with_untracked(|ext| {
                self.ui.scene.overlay_skins.with_untracked(|overlay_skins| {
                    overlay.size_with_templates(
                        &self.appearance.skin,
                        overlay_skins,
                        ext,
                        &self.settings,
                    )
                })
            });
        }
        crate::windows::own_size(win, self.zoom(win))
            .unwrap_or_else(|| crate::windows::size_of(win, &self.appearance.skin, &self.settings))
    }

    /// Native window state for this frame.
    pub fn reconcile_windows(&mut self) -> Vec<WindowCommand> {
        self.sync_quick();
        let mut out = std::mem::take(&mut self.shell.commands);
        let locale = self.ui.chrome.locale.get_untracked();
        let system_text = self.ui.settings_ui.system_text_scale.get_untracked();
        let quick_visible = self.quick_bar_open();
        let external = self.ui.scene.external_templates.get_untracked();
        let overlay_skins = self.ui.scene.overlay_skins.get_untracked();
        out.extend(self.shell.windows.reconcile_with_scenes(
            &self.appearance.skin,
            &external,
            &overlay_skins,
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
            self.settings_msg(crate::msg::SettingsMsg::ClaimFirstTrayHint);
            self.shell.windows.show_tray_hint();
            self.mark_dirty(AppDirty::WINDOWS);
            self.schedule_tray_hint_dismiss();
        }
    }

    pub(crate) fn request_input_close(&mut self) {
        match self.settings.general.close_action {
            nanatype_settings::CloseAction::Quit => self.quit(),
            nanatype_settings::CloseAction::MinimizeToTray => self.minimize_input_to_tray(),
            nanatype_settings::CloseAction::Ask => {
                self.ui.input.close_prompt_open.set(true);
                self.shell.windows.request_focus(&AppWindow::Input);
                self.mark_dirty(AppDirty::WINDOWS);
                if let Some(h) = self.shell.windows.handle(&AppWindow::Input) {
                    drop(h.focus());
                }
            }
        }
    }

    // ---- Host boundary helpers --------------------------------------------

    pub(crate) fn window_for_id(&self, id: WindowId) -> Option<AppWindow> {
        self.shell.windows.window_for_id(id)
    }

    pub(crate) fn window_handle(&self, win: &AppWindow) -> Option<&nana_ui::WindowHandle> {
        self.shell.windows.handle(win)
    }

    pub(crate) fn window_frame(&self, win: &AppWindow) -> Option<nanatype_settings::Placement> {
        self.shell.windows.frame(win)
    }

    pub(crate) fn theme(&self) -> &Arc<nana_ui::CompiledTheme> {
        &self.appearance.theme
    }

    pub(crate) fn output_theme(&self) -> &Arc<nana_ui::CompiledTheme> {
        &self.appearance.output_theme
    }

    pub(crate) fn effective_skin_for(
        &self,
        overlay: &OverlayId,
    ) -> Arc<nanatype_skin::PreparedSkin> {
        self.ui
            .scene
            .effective_skin_for_untracked(overlay, &self.settings, &self.appearance.skin)
    }

    pub(crate) fn overlay_lock(&self, overlay: &OverlayId) -> Option<nanatype_settings::Lock> {
        overlay.window_config(&self.settings).map(|cfg| cfg.lock)
    }

    pub(crate) fn skin(&self) -> &Arc<nanatype_skin::PreparedSkin> {
        &self.appearance.skin
    }

    pub(crate) fn window_ready(
        &mut self,
        id: WindowId,
        handle: nana_ui::WindowHandle,
        geometry: nana_ui_platform::WindowGeometry,
    ) -> Option<fn(isize) -> Msg> {
        let win = self.shell.windows.window_for_id(id)?;
        self.shell.windows.ready(&win, handle);
        if win == AppWindow::Settings {
            self.tint_captions();
        }
        self.apply_zoom(&win);
        if win.is_overlay() || matches!(win, AppWindow::Quick | AppWindow::TrayHint) {
            self.shell
                .commands
                .push(WindowCommand::SetNativeWindowControlsVisible {
                    id,
                    visible: false,
                    duration: Duration::ZERO,
                });
            self.mark_dirty(AppDirty::WINDOWS);
        }
        self.shell.windows.record_geometry(&win, geometry);
        if let AppWindow::Overlay(overlay @ OverlayId::Custom(_)) = &win {
            self.record_custom_overlay_size(
                overlay,
                [geometry.logical_size.0, geometry.logical_size.1],
            );
        }
        match win {
            AppWindow::Input => {
                nanatype_diag::event!(
                    crate::diag::INPUT_READY,
                    since_launch_ms = crate::clock::now_ms()
                );
                self.sync_input_edge_snap();
                Some(|h| Msg::Window(WindowMsg::InputHwnd(h)))
            }
            AppWindow::Quick => Some(|h| Msg::Window(WindowMsg::QuickHwnd(h))),
            _ => None,
        }
    }

    pub(crate) fn close_settings_window(&mut self) {
        self.shell.windows.close_settings();
        self.mark_dirty(AppDirty::WINDOWS);
    }

    pub(crate) fn take_toasts(&mut self) -> Vec<ToastRequest> {
        std::mem::take(&mut self.shell.toasts)
    }

    pub(crate) fn restore_toasts(&mut self, mut retry: Vec<ToastRequest>) {
        self.shell.toasts.append(&mut retry);
    }

    pub(crate) fn take_quick_focus(&mut self) -> bool {
        self.shell.quick.take_focus()
    }

    pub(crate) fn quick_visible(&self) -> bool {
        self.shell.quick.is_visible()
    }

    pub(crate) fn prepare_outputs(&mut self, gpu: &nana_ui::GpuContext) {
        self.note_gpu(gpu);
        let locale = self.ui.chrome.locale.get_untracked();
        let sizes = self.ui.status.runtime_output_sizes.get_untracked();
        self.shell
            .output
            .prepare(&self.settings, &sizes, gpu, locale, self.ui.status.output);
        if let Some(at) = self.shell.output.take_cleanup_schedule() {
            self.session.scheduler.output_cleanup(at);
        }
    }

    pub(crate) fn prepare_outputs_if_dirty(&mut self, gpu: &nana_ui::GpuContext) {
        if self.dirty.contains(AppDirty::OUTPUTS) {
            self.prepare_outputs(gpu);
        }
    }

    pub(crate) fn on_output_frame(
        &mut self,
        id: WindowId,
        frame: &nana_ui::WindowOutputFrame,
        gpu: &nana_ui::GpuContext,
        now_ms: u64,
    ) -> (bool, Option<(bool, f64)>) {
        let Some(win) = self.shell.windows.window_for_id(id) else {
            return (false, None);
        };
        let Some(overlay) = win.overlay() else {
            return (false, None);
        };
        let sizes = self.ui.status.runtime_output_sizes.get_untracked();
        let locale = self.ui.chrome.locale.get_untracked();
        let report = self.shell.output.on_frame(
            overlay,
            &self.settings,
            &sizes,
            frame,
            gpu,
            locale,
            now_ms,
            self.ui.status.output,
        );
        if !report.active {
            return (false, None);
        }
        if let Some((user_msg, detail)) = report.outcome.error {
            nanatype_diag::report!(crate::diag::SPOUT_FAILED, window = overlay.diag_code(); "{detail}");
            if self.shell.last_spout_error.as_deref() != Some(user_msg) {
                self.shell.last_spout_error = Some(user_msg.to_owned());
                self.notice(user_msg.to_owned(), true);
            }
        } else {
            self.shell.last_spout_error = None;
        }
        if let Some(at) = report.cleanup_schedule {
            self.session.scheduler.output_cleanup(at);
        }
        if report.needs_cleanup_now {
            self.ctx.dispatch(Msg::OutputCleanup);
        }
        (true, report.outcome.perf)
    }

    pub(crate) fn is_quitting(&self) -> bool {
        self.shell.quitting
    }

    pub(crate) fn record_window_geometry(
        &mut self,
        win: &AppWindow,
        geometry: nana_ui_platform::WindowGeometry,
    ) {
        self.shell.windows.record_geometry(win, geometry);
    }

    pub(crate) fn record_custom_overlay_size(&mut self, overlay: &OverlayId, size: [f32; 2]) {
        if let OverlayId::Custom(cid) = overlay {
            self.ui.scene.custom_overlay_sizes.update(|sizes| {
                let map = Arc::make_mut(sizes);
                map.insert(cid.clone(), size);
            });
        }
    }

    pub(crate) fn handle_overlay_command(
        &mut self,
        win: &AppWindow,
        overlay: &OverlayId,
        command: WindowCommand,
    ) {
        if let WindowCommand::SetBounds { position, size, .. } = &command {
            let (position, size) = (*position, *size);
            self.shell.windows.moved(win, Some(position), size);
            self.record_custom_overlay_size(overlay, [size.0, size.1]);
            self.set_overlay_size_for(overlay, Some([size.0, size.1]));
        }
        self.shell.commands.push(command);
        self.mark_dirty(AppDirty::WINDOWS);
    }

    pub(crate) fn close_script_window(&mut self) {
        self.ui.input.script_form.set(None);
        self.shell.windows.close_script();
        self.mark_dirty(AppDirty::WINDOWS);
    }

    pub(crate) fn window_closed(&mut self, id: WindowId) {
        if id == AppWindow::SETTINGS_ID {
            self.ui.preview.skin_drafts.set(HashMap::new());
            if self.ui.settings_ui.recording.get_untracked().is_some() {
                self.update(Msg::RecordHotkey(None));
            }
        }
        self.shell.windows.closed(id);
        self.mark_dirty(AppDirty::WINDOWS | AppDirty::TRAY);
        if id == AppWindow::INPUT_ID {
            self.shell.hotkeys.set_input_window(0);
        }
        if id == AppWindow::QUICK_ID {
            self.quick_closed();
        }
    }

    pub(crate) fn set_system_appearance(&mut self, dark: bool) {
        self.appearance.system_dark = dark;
        if self.settings.accessibility.chrome == nanatype_settings::ChromeMode::System {
            self.refresh_theme();
        }
    }

    pub(crate) fn set_system_high_contrast(&mut self, high_contrast: bool) -> bool {
        if self.appearance.system_high_contrast != high_contrast {
            self.appearance.system_high_contrast = high_contrast;
            self.refresh_theme();
            true
        } else {
            false
        }
    }

    pub(crate) fn set_system_text_scale(&mut self, scale: f32) {
        if self.ui.settings_ui.system_text_scale.get_untracked() != Some(scale) {
            self.ui.settings_ui.system_text_scale.set(Some(scale));
            self.apply_zoom_all();
        }
    }

    pub(crate) fn clear_geometry_save_scheduled(&mut self) {
        self.shell.geometry_save_scheduled = false;
    }

    pub(crate) fn dismiss_tray_hint(&mut self) {
        self.shell.windows.dismiss_tray_hint();
        self.mark_dirty(AppDirty::WINDOWS);
    }

    pub(crate) fn window_output_config(&self, id: WindowId) -> Option<nana_ui::WindowOutputConfig> {
        let win = self.shell.windows.window_for_id(id)?;
        let overlay = win.overlay()?;
        self.ui
            .status
            .runtime_output_sizes
            .with_untracked(|sizes| self.shell.output.config(overlay, &self.settings, sizes))
    }

    pub(crate) fn report_window_output_status(
        &mut self,
        id: WindowId,
        status: nana_ui::WindowOutputStatus,
    ) {
        if let Some(win) = self.shell.windows.window_for_id(id)
            && let Some(overlay) = win.overlay()
        {
            nanatype_diag::report!(crate::diag::WINDOW_OUTPUT, window = overlay.diag_code(); "{status:?}");
            let locale = self.ui.chrome.locale.get_untracked();
            if crate::output::resolve(overlay, &self.settings)
                .output()
                .is_some()
            {
                self.shell.output.status_changed(
                    overlay,
                    &status,
                    locale,
                    Some(self.ui.status.output),
                );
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
        let dirty = self.dirty.take();
        let window_commands =
            if dirty.contains(AppDirty::WINDOWS) || !self.shell.commands.is_empty() {
                self.reconcile_windows()
            } else {
                self.save_geometry();
                Vec::new()
            };
        if dirty.contains(AppDirty::TRAY) {
            self.sync_tray();
        }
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

fn set_overlays_lock_all_in(s: &mut Settings, locked: bool) -> bool {
    let target = if locked {
        nanatype_settings::Lock::Locked
    } else {
        nanatype_settings::Lock::Interactive
    };
    let all_match = [
        s.overlays.display.lock,
        s.overlays.history.lock,
        s.overlays.danmaku.lock,
        s.overlays.lyrics.lock,
    ]
    .into_iter()
    .chain(s.overlays.custom.iter().map(|c| c.overlay.lock))
    .all(|l| l == target);
    if all_match {
        return false;
    }
    for o in [
        &mut s.overlays.display.window,
        &mut s.overlays.history.window,
        &mut s.overlays.danmaku.window,
        &mut s.overlays.lyrics.window,
    ]
    .into_iter()
    .chain(s.overlays.custom.iter_mut().map(|c| &mut c.overlay))
    {
        o.lock = target;
    }
    true
}

fn toggle_all_overlays_in(s: &mut Settings) -> bool {
    let ids: Vec<OverlayId> = OverlayId::all_in(s)
        .into_iter()
        .filter(|id| !matches!(id, OverlayId::Lyrics) || s.lyrics.enabled)
        .collect();
    let any = ids
        .iter()
        .any(|id| id.window_config(s).is_some_and(|cfg| cfg.visible));
    let show = !any;
    let mut changed = false;
    for id in ids {
        if let Some(cfg) = id.window_config_mut(s)
            && cfg.visible != show
        {
            cfg.visible = show;
            changed = true;
        }
    }
    changed
}

fn clear_floating_overlay_sizes_in(s: &mut Settings) -> bool {
    let mut changed = false;
    for id in OverlayId::all_in(s) {
        if let Some(cfg) = id.window_config_mut(s)
            && cfg.size.take().is_some()
        {
            changed = true;
        }
    }
    changed
}

fn set_overlay_skin_in(s: &mut Settings, target: &OverlayId, skin: Option<String>) -> bool {
    let Some(cfg) = target.window_config_mut(s) else {
        return false;
    };
    if cfg.skin == skin {
        return false;
    }
    cfg.skin = skin;
    true
}

fn set_overlay_template_in(s: &mut Settings, target: &OverlayId, template: Option<String>) -> bool {
    match target {
        OverlayId::Custom(cid) => {
            let Some(template) = template else {
                return false;
            };
            let Some(cfg) = s.overlays.custom.iter_mut().find(|c| c.id == *cid) else {
                return false;
            };
            if cfg.template == template {
                return false;
            }
            cfg.template = template;
            cfg.overlay.template_params.clear();
            true
        }
        standard => {
            let Some(o) = standard.overlay_settings_mut(s) else {
                return false;
            };
            if o.template == template {
                return false;
            }
            o.template = template;
            o.template_params.clear();
            true
        }
    }
}

impl App {
    pub(crate) fn settings_msg(&mut self, msg: crate::msg::SettingsMsg) -> bool {
        use crate::msg::{ChatFilterField, ChatFilterTarget, PlaybackAfterKind, SettingsMsg};
        use nanatype_bridge::Sink;
        use nanatype_model::AfterLine;
        use nanatype_settings::{CaptureBackground, SpeechBackend};

        match msg {
            SettingsMsg::CycleCharacter(delta) => {
                let n = self.settings.general.characters.len() as i64;
                if n == 0 {
                    return false;
                }
                let at = self.settings.general.character as i64 + i64::from(delta);
                self.select_character(at.rem_euclid(n) as usize);
                true
            }
            SettingsMsg::SelectCharacter(index) => {
                self.select_character(index);
                true
            }
            SettingsMsg::SetCharacterOwn { index, own } => {
                let mut next = self.settings.clone();
                next.set_character_own(index, own);
                next.sanitize();
                self.apply_look(next);
                true
            }
            SettingsMsg::DuplicateCharacter(index) => {
                let Some(source) = self.settings.general.characters.get(index) else {
                    return false;
                };
                let name = crate::ui::character_name(self.ui, index, source);
                let name = self.ui.tr("character-copy-name", &[("name", name.into())]);
                let mut next = self.settings.clone();
                let Some(copy) = next.duplicate_character(index, name) else {
                    return false;
                };
                next.sanitize();
                self.apply_settings(next);
                self.select_character(copy);
                true
            }
            SettingsMsg::AddCharacter => self.edit_settings(
                |s| s.sanitize_general() | s.sanitize_hotkeys(),
                |s| {
                    if s.general.characters.len() >= nanatype_settings::MAX_CHARACTERS {
                        return false;
                    }
                    s.general.characters.push(Default::default());
                    true
                },
            ),
            SettingsMsg::MoveCharacter { index, delta } => self.edit_settings(
                |s| s.sanitize_general() | s.sanitize_hotkeys(),
                |s| {
                    s.general.move_character(index, i32::from(delta));
                    true
                },
            ),
            SettingsMsg::RemoveCharacter(index) => {
                let mut next = self.settings.clone();
                next.remove_character(index);
                next.sanitize();
                self.apply_look(next);
                true
            }
            SettingsMsg::SetCharacterName { index, name } => {
                self.edit_settings(Settings::sanitize_general, |s| {
                    match s.general.characters.get_mut(index) {
                        Some(c) => {
                            c.name = name;
                            true
                        }
                        None => false,
                    }
                })
            }
            SettingsMsg::SetActiveCharacterName(name) => {
                self.edit_settings(Settings::sanitize_general, |s| {
                    let idx = s.general.character;
                    match s.general.characters.get_mut(idx) {
                        Some(c) => {
                            c.name = name;
                            true
                        }
                        None => false,
                    }
                })
            }
            SettingsMsg::SetCharacterAvatar { index, path } => {
                self.edit_settings(Settings::sanitize_general, |s| {
                    match s.general.characters.get_mut(index) {
                        Some(c) => {
                            c.avatar = Some(path);
                            true
                        }
                        None => false,
                    }
                })
            }
            SettingsMsg::ClearCharacterAvatar(index) => {
                self.edit_settings(Settings::sanitize_general, |s| {
                    match s.general.characters.get_mut(index) {
                        Some(c) => {
                            c.avatar = None;
                            true
                        }
                        None => false,
                    }
                })
            }
            SettingsMsg::SetCharacterColor { index, color } => {
                self.edit_settings(Settings::sanitize_general, |s| {
                    match s.general.characters.get_mut(index) {
                        Some(c) => {
                            c.color = color;
                            true
                        }
                        None => false,
                    }
                })
            }
            SettingsMsg::SetCharacterVoice { index, voice } => {
                self.edit_settings(Settings::sanitize_general, |s| {
                    match s.general.characters.get_mut(index) {
                        Some(c) => {
                            c.voice = voice;
                            true
                        }
                        None => false,
                    }
                })
            }
            SettingsMsg::SetInputMode(mode) => {
                self.edit_settings(Settings::sanitize_general, |s| {
                    s.general.input_mode = mode;
                    true
                })
            }
            SettingsMsg::SetScript(on) => self.edit_settings(Settings::sanitize_general, |s| {
                s.general.script = on;
                true
            }),
            SettingsMsg::SetInputPresence(presence) => {
                self.edit_settings(Settings::sanitize_general, |s| {
                    s.general.input_presence = presence;
                    true
                })
            }
            SettingsMsg::SetInputOpacity(opacity) => {
                self.edit_settings(Settings::sanitize_general, |s| {
                    s.general.input_opacity = opacity;
                    true
                })
            }
            SettingsMsg::SetInputEdgeSnap(snap) => {
                self.edit_settings(Settings::sanitize_general, |s| {
                    s.general.input_edge_snap = snap;
                    true
                })
            }
            SettingsMsg::SetQuickOpacity(opacity) => {
                self.edit_settings(Settings::sanitize_general, |s| {
                    s.general.quick_opacity = opacity;
                    true
                })
            }
            SettingsMsg::SetLocale(locale) => self.edit_settings(Settings::sanitize_general, |s| {
                s.general.locale = locale;
                true
            }),
            SettingsMsg::SetChromeMode(mode) => {
                self.edit_settings(Settings::sanitize_accessibility, |s| {
                    s.accessibility.chrome = mode;
                    true
                })
            }
            SettingsMsg::SetChromeAccent(accent) => {
                self.edit_settings(Settings::sanitize_accessibility, |s| {
                    s.accessibility.accent = accent;
                    true
                })
            }
            SettingsMsg::SetContrastMode(contrast) => {
                self.edit_settings(Settings::sanitize_accessibility, |s| {
                    s.accessibility.contrast = contrast;
                    true
                })
            }
            SettingsMsg::SetUiScaleFollowsSystem(follows) => {
                self.edit_settings(Settings::sanitize_accessibility, |s| {
                    s.accessibility.ui_scale_follows_system = follows;
                    true
                })
            }
            SettingsMsg::SetUiScale(scale) => {
                self.edit_settings(Settings::sanitize_accessibility, |s| {
                    s.accessibility.ui_scale = scale;
                    true
                })
            }
            SettingsMsg::SetCheckUpdates(enabled) => {
                self.edit_settings(Settings::sanitize_general, |s| {
                    s.general.check_updates = enabled;
                    true
                })
            }
            SettingsMsg::SetProxy(proxy) => self.edit_settings(Settings::sanitize_general, |s| {
                s.general.proxy = proxy;
                true
            }),
            SettingsMsg::SetDiagnosticsVerbose(verbose) => {
                self.edit_settings(Settings::sanitize_diagnostics, |s| {
                    s.diagnostics.verbose = verbose;
                    true
                })
            }
            SettingsMsg::SetOnboardingStep(step) => {
                self.edit_settings(Settings::sanitize_general, |s| {
                    s.general.onboarding_step =
                        step.min(nanatype_settings::ONBOARDING_STEPS.saturating_sub(1));
                    true
                })
            }
            SettingsMsg::CompleteOnboarding => {
                self.edit_settings(Settings::sanitize_general, |s| {
                    s.general.onboarding_done = true;
                    s.general.onboarding_step = 0;
                    true
                })
            }
            SettingsMsg::SetCloseAction(action) => {
                self.edit_settings(Settings::sanitize_general, |s| {
                    s.general.close_action = action;
                    true
                })
            }
            SettingsMsg::RestartOnboarding => self.edit_settings(
                |s| s.sanitize_general() | s.sanitize_overlays(),
                |s| {
                    s.general.onboarding_done = false;
                    s.general.onboarding_step = 0;
                    s.overlays.display.visible = true;
                    true
                },
            ),
            SettingsMsg::ClaimFirstTrayHint => {
                self.edit_settings(Settings::sanitize_general, Self::claim_first_tray_hint)
            }
            SettingsMsg::ToggleAllOverlays => {
                self.edit_settings(Settings::sanitize_overlays, toggle_all_overlays_in)
            }
            SettingsMsg::ToggleOverlaysLock => {
                self.edit_settings(Settings::sanitize_overlays, |s| {
                    s.overlays.toggle_lock();
                    true
                })
            }
            SettingsMsg::SetOverlaysLockAll(locked) => self
                .edit_settings(Settings::sanitize_overlays, |s| {
                    set_overlays_lock_all_in(s, locked)
                }),
            SettingsMsg::SetOverlayVisible { target, visible } => {
                self.edit_settings(Settings::sanitize_overlays, |s| {
                    let Some(o) = target.window_config_mut(s) else {
                        return false;
                    };
                    o.visible = visible;
                    true
                })
            }
            SettingsMsg::SetOverlayVerticalText { target, vertical } => {
                self.edit_settings(Settings::sanitize_overlays, |s| {
                    let Some(o) = target.window_config_mut(s) else {
                        return false;
                    };
                    o.vertical_text = vertical;
                    true
                })
            }
            SettingsMsg::SetOverlayVerticalNameSide { target, side } => {
                self.edit_settings(Settings::sanitize_overlays, |s| {
                    let Some(o) = target.window_config_mut(s) else {
                        return false;
                    };
                    o.vertical_name_side = side;
                    true
                })
            }
            SettingsMsg::SetOverlayOnTop { target, on_top } => {
                self.edit_settings(Settings::sanitize_overlays, |s| {
                    let Some(o) = target.window_config_mut(s) else {
                        return false;
                    };
                    o.always_on_top = on_top;
                    true
                })
            }
            SettingsMsg::SetOverlayLock { target, lock } => {
                self.edit_settings(Settings::sanitize_overlays, |s| {
                    let Some(o) = target.window_config_mut(s) else {
                        return false;
                    };
                    o.lock = lock;
                    true
                })
            }
            SettingsMsg::SetOverlayForceUniversal { target, force } => {
                self.edit_settings(Settings::sanitize_overlays, |s| {
                    let Some(o) = target.window_config_mut(s) else {
                        return false;
                    };
                    o.force_universal_template = force;
                    true
                })
            }
            SettingsMsg::SetOverlayBackground { target, background } => {
                self.edit_settings(Settings::sanitize_overlays, |s| {
                    let Some(o) = target.window_config_mut(s) else {
                        return false;
                    };
                    o.background = background;
                    true
                })
            }
            SettingsMsg::SetOverlayChromaColor { target, color } => {
                self.edit_settings(Settings::sanitize_overlays, |s| {
                    let Some(o) = target.window_config_mut(s) else {
                        return false;
                    };
                    o.background = CaptureBackground::Chroma { color };
                    true
                })
            }
            SettingsMsg::SetOverlaySkin { target, skin_id } => self
                .edit_settings(Settings::sanitize_overlays, |s| {
                    set_overlay_skin_in(s, &target, Some(skin_id))
                }),
            SettingsMsg::SetOverlaySkinOverride { target, skin } => self
                .edit_settings(Settings::sanitize_overlays, |s| {
                    set_overlay_skin_in(s, &target, skin)
                }),
            SettingsMsg::SetOverlayTemplate { target, template } => self
                .edit_settings(Settings::sanitize_overlays, |s| {
                    set_overlay_template_in(s, &target, template)
                }),
            SettingsMsg::SetOverlayTemplateParams { target, params } => {
                self.edit_settings(Settings::sanitize_overlays, |s| {
                    let Some(o) = target.window_config_mut(s) else {
                        return false;
                    };
                    o.template_params = params;
                    true
                })
            }
            SettingsMsg::SetOverlaySize { target, size } => {
                self.edit_settings(Settings::sanitize_overlays, |s| {
                    let Some(o) = target.window_config_mut(s) else {
                        return false;
                    };
                    o.size = size;
                    true
                })
            }
            SettingsMsg::ClearFloatingOverlaySizes => {
                self.edit_settings(Settings::sanitize_overlays, clear_floating_overlay_sizes_in)
            }
            SettingsMsg::SetInputVisible(visible) => {
                self.edit_settings(Settings::sanitize_input, |s| {
                    s.input.visible = visible;
                    true
                })
            }
            SettingsMsg::SetInputAlwaysOnTop(on_top) => {
                self.edit_settings(Settings::sanitize_input, |s| {
                    s.input.always_on_top = on_top;
                    true
                })
            }
            SettingsMsg::SetDanmakuSeparateAndVisible(visible) => self.edit_settings(
                |s| s.sanitize_history() | s.sanitize_overlays(),
                |s| {
                    s.history.chat.separate = visible;
                    s.overlays.danmaku.visible = visible;
                    true
                },
            ),
            SettingsMsg::AddCustomOverlay { template } => self.edit_settings(
                |s| s.sanitize_overlays() | s.sanitize_output(),
                |s| s.overlays.add_custom(&template).is_some(),
            ),
            SettingsMsg::RemoveCustomOverlay(cid) => self.edit_settings(
                |s| s.sanitize_overlays() | s.sanitize_output(),
                |s| {
                    let before = s.overlays.custom.len();
                    s.overlays.custom.retain(|c| c.id != cid);
                    s.output.custom.remove(&cid);
                    s.overlays.custom.len() != before
                },
            ),
            SettingsMsg::SetOutputEnabled { target, enabled } => {
                self.edit_settings(Settings::sanitize_output, |s| {
                    let Some(o) = target.output_mut(s) else {
                        return false;
                    };
                    o.enabled = enabled;
                    true
                })
            }
            SettingsMsg::SetOutputStraightAlpha {
                target,
                straight_alpha,
            } => self.edit_settings(Settings::sanitize_output, |s| {
                let Some(o) = target.output_mut(s) else {
                    return false;
                };
                o.straight_alpha = straight_alpha;
                true
            }),
            SettingsMsg::SetOutputSize { target, size } => {
                self.edit_settings(Settings::sanitize_output, |s| {
                    let Some(o) = target.output_mut(s) else {
                        return false;
                    };
                    o.size = size;
                    true
                })
            }
            SettingsMsg::AdjustOutputSizeSide {
                target,
                axis,
                value,
            } => self.edit_settings(Settings::sanitize_output, |s| {
                let Some(before) = target.output(s).map(|o| o.size) else {
                    return false;
                };
                let mut size = before.unwrap_or([1280, 720]);
                let shown = size;
                if let Some(side) = size.get_mut(axis) {
                    let next = value.round();
                    if next.is_finite() && next >= 0.0 {
                        *side = next as u32;
                    }
                }
                let fitted =
                    nanatype_settings::fit_output_size(f64::from(size[0]), f64::from(size[1]))
                        .unwrap_or(shown);
                if let Some(o) = target.output_mut(s) {
                    o.size = Some(fitted);
                    true
                } else {
                    false
                }
            }),
            SettingsMsg::SetOutputObsSource { target, source } => {
                self.edit_settings(Settings::sanitize_output, |s| {
                    let Some(o) = target.output_mut(s) else {
                        return false;
                    };
                    o.obs_source = source;
                    true
                })
            }
            SettingsMsg::SetObsEnabled(enabled) => {
                self.edit_settings(Settings::sanitize_output, |s| {
                    s.output.obs.enabled = enabled;
                    true
                })
            }
            SettingsMsg::SetObsHost(host) => self.edit_settings(Settings::sanitize_output, |s| {
                s.output.obs.host = host;
                true
            }),
            SettingsMsg::SetObsPort(port) => self.edit_settings(Settings::sanitize_output, |s| {
                s.output.obs.port = port;
                true
            }),
            SettingsMsg::SetObsCaptions(captions) => {
                self.edit_settings(Settings::sanitize_output, |s| {
                    s.output.obs.captions = captions;
                    true
                })
            }
            SettingsMsg::AddObsSceneRule { scene, character } => {
                self.edit_settings(Settings::sanitize_output, |s| {
                    if s.output.obs.scene_characters.len() >= nanatype_settings::MAX_SCENE_RULES {
                        return false;
                    }
                    s.output
                        .obs
                        .scene_characters
                        .push(nanatype_settings::SceneCharacter {
                            scene,
                            character,
                            ..Default::default()
                        });
                    true
                })
            }
            SettingsMsg::SetObsSceneRuleScene { index, scene } => {
                self.edit_settings(Settings::sanitize_output, |s| {
                    match s.output.obs.scene_characters.get_mut(index) {
                        Some(r) => {
                            r.scene = scene;
                            true
                        }
                        None => false,
                    }
                })
            }
            SettingsMsg::SetObsSceneRuleCharacter { index, character } => {
                self.edit_settings(Settings::sanitize_output, |s| {
                    match s.output.obs.scene_characters.get_mut(index) {
                        Some(r) => {
                            r.character = character;
                            true
                        }
                        None => false,
                    }
                })
            }
            SettingsMsg::RemoveObsSceneRule(index) => {
                self.edit_settings(Settings::sanitize_output, |s| {
                    if index >= s.output.obs.scene_characters.len() {
                        return false;
                    }
                    s.output.obs.scene_characters.remove(index);
                    true
                })
            }
            SettingsMsg::SetPerformanceGpuAdapter(adapter) => {
                self.edit_settings(Settings::sanitize_performance, |s| {
                    s.performance.gpu_adapter = adapter;
                    true
                })
            }
            SettingsMsg::SetPerformanceGpuHigh(high) => {
                self.edit_settings(Settings::sanitize_performance, |s| {
                    s.performance.gpu_high = high;
                    true
                })
            }
            SettingsMsg::SetPerformanceCpuHigh(high) => {
                self.edit_settings(Settings::sanitize_performance, |s| {
                    s.performance.cpu_high = high;
                    true
                })
            }
            SettingsMsg::SetPerformanceCpuPerformanceCores(pcores) => {
                self.edit_settings(Settings::sanitize_performance, |s| {
                    s.performance.cpu_performance_cores = pcores;
                    true
                })
            }
            SettingsMsg::SetSkin(id) => self.edit_settings(Settings::sanitize_skin, |s| {
                s.skin.id = id;
                true
            }),
            SettingsMsg::SetDisplaySingleLine(single_line) => {
                self.edit_settings(Settings::sanitize_overlays, |s| {
                    if crate::windows::display_single_line(s) == single_line {
                        return false;
                    }
                    let template =
                        single_line.then(|| nanatype_template::TEMPLATE_SUBTITLE_LINE.to_owned());
                    set_overlay_template_in(s, &OverlayId::Display, template)
                })
            }
            SettingsMsg::SetSkinOverrideNameColor(color) => {
                self.edit_settings(Settings::sanitize_skin, |s| {
                    s.skin.overrides.name_color = color;
                    true
                })
            }
            SettingsMsg::SetSkinOverrideBoxColor(color) => {
                self.edit_settings(Settings::sanitize_skin, |s| {
                    s.skin.overrides.box_color = color;
                    true
                })
            }
            SettingsMsg::SetSkinOverrideAccent(color) => {
                self.edit_settings(Settings::sanitize_skin, |s| {
                    s.skin.overrides.accent = color;
                    true
                })
            }
            SettingsMsg::SetSkinOverrideOverflow(overflow) => {
                self.edit_settings(Settings::sanitize_skin, |s| {
                    s.skin.overrides.overflow = overflow;
                    true
                })
            }
            SettingsMsg::SetSkinOverrideOverflowAutoMs(ms) => {
                self.edit_settings(Settings::sanitize_skin, |s| {
                    s.skin.overrides.overflow_auto_ms = ms;
                    true
                })
            }
            SettingsMsg::ResetSkinOverrides => self.edit_settings(Settings::sanitize_skin, |s| {
                s.skin.overrides = Default::default();
                true
            }),
            SettingsMsg::SetSkinAdvancedEffects(enabled) => {
                self.edit_settings(Settings::sanitize_skin, |s| {
                    s.skin.advanced_effects = enabled;
                    true
                })
            }
            SettingsMsg::SetSkinMotion(motion) => {
                self.edit_settings(Settings::sanitize_skin, |s| {
                    s.skin.motion = motion;
                    true
                })
            }
            SettingsMsg::SetSkinFrameRate(fps) => {
                self.edit_settings(Settings::sanitize_skin, |s| {
                    if nanatype_settings::SKIN_FRAME_RATES.contains(&fps) {
                        s.skin.frame_rate = fps;
                        true
                    } else {
                        false
                    }
                })
            }
            SettingsMsg::SetSkinHotReload(hot_reload) => {
                self.edit_settings(Settings::sanitize_skin, |s| {
                    s.skin.hot_reload = hot_reload;
                    true
                })
            }
            SettingsMsg::SetPlaybackTyping(typing) => {
                self.edit_settings(Settings::sanitize_playback, |s| {
                    s.playback.typing = typing;
                    true
                })
            }
            SettingsMsg::SetPlaybackSpeedScale(scale) => {
                self.edit_settings(Settings::sanitize_playback, |s| {
                    s.playback.speed_scale = scale;
                    true
                })
            }
            SettingsMsg::SetPlaybackPunctuationPauses(pauses) => {
                self.edit_settings(Settings::sanitize_playback, |s| {
                    s.playback.punctuation_pauses = pauses;
                    true
                })
            }
            SettingsMsg::SetPlaybackEntrance(entrance) => {
                self.edit_settings(Settings::sanitize_playback, |s| {
                    s.playback.entrance = entrance;
                    true
                })
            }
            SettingsMsg::SetPlaybackAfterKind(kind) => {
                self.edit_settings(Settings::sanitize_playback, |s| {
                    let delay = match s.playback.after {
                        AfterLine::Fade { delay_ms, .. } | AfterLine::Clear { delay_ms } => {
                            delay_ms
                        }
                        AfterLine::Hold => 3000,
                    };
                    s.playback.after = match kind {
                        PlaybackAfterKind::Hold => AfterLine::Hold,
                        PlaybackAfterKind::Fade => AfterLine::Fade {
                            delay_ms: delay,
                            per_unit_ms: 40,
                        },
                        PlaybackAfterKind::Clear => AfterLine::Clear { delay_ms: delay },
                    };
                    true
                })
            }
            SettingsMsg::SetPlaybackAfterDelayMs(ms) => {
                self.edit_settings(Settings::sanitize_playback, |s| {
                    match &mut s.playback.after {
                        AfterLine::Fade { delay_ms, .. } | AfterLine::Clear { delay_ms } => {
                            *delay_ms = ms;
                            true
                        }
                        AfterLine::Hold => false,
                    }
                })
            }
            SettingsMsg::SetPlaybackAutoAdvanceMs(ms) => {
                self.edit_settings(Settings::sanitize_playback, |s| {
                    s.playback.auto_advance_ms = ms;
                    true
                })
            }
            SettingsMsg::SetPlaybackQueue(queue) => {
                self.edit_settings(Settings::sanitize_playback, |s| {
                    s.playback.queue = queue;
                    true
                })
            }
            SettingsMsg::SetPlaybackReducedMotion(reduced) => {
                self.edit_settings(Settings::sanitize_playback, |s| {
                    s.playback.reduced_motion = reduced;
                    true
                })
            }
            SettingsMsg::SetPlaybackMirrorStaggerMs(ms) => {
                self.edit_settings(Settings::sanitize_playback, |s| {
                    s.playback.mirror_stagger_ms = ms;
                    true
                })
            }
            SettingsMsg::SetSoundMaster(master) => {
                self.edit_settings(Settings::sanitize_sound, |s| {
                    s.sound.master = master;
                    true
                })
            }
            SettingsMsg::SetSoundDevice(device) => {
                self.edit_settings(Settings::sanitize_sound, |s| {
                    s.sound.device = device;
                    true
                })
            }
            SettingsMsg::SetSoundPack(pack) => self.edit_settings(Settings::sanitize_sound, |s| {
                s.sound.pack = pack;
                true
            }),
            SettingsMsg::SetSoundEffectsVolume(vol) => {
                self.edit_settings(Settings::sanitize_sound, |s| {
                    s.sound.effects_volume = vol;
                    true
                })
            }
            SettingsMsg::SetSoundTyping(typing) => {
                self.edit_settings(Settings::sanitize_sound, |s| {
                    s.sound.typing = typing;
                    true
                })
            }
            SettingsMsg::SetSoundTypingVolume(vol) => {
                self.edit_settings(Settings::sanitize_sound, |s| {
                    s.sound.typing_volume = vol;
                    true
                })
            }
            SettingsMsg::SetSoundKeystroke(keystroke) => {
                self.edit_settings(Settings::sanitize_sound, |s| {
                    s.sound.keystroke = keystroke;
                    true
                })
            }
            SettingsMsg::SetSoundKeystrokeVolume(vol) => {
                self.edit_settings(Settings::sanitize_sound, |s| {
                    s.sound.keystroke_volume = vol;
                    true
                })
            }
            SettingsMsg::SetSoundPreventOverlap(prevent) => {
                self.edit_settings(Settings::sanitize_sound, |s| {
                    s.sound.prevent_overlap = prevent;
                    true
                })
            }
            SettingsMsg::SetStickerScale(scale) => {
                self.edit_settings(Settings::sanitize_assets, |s| {
                    s.assets.sticker_scale = scale;
                    true
                })
            }
            SettingsMsg::AddStickerFolders(paths) => {
                self.edit_settings(Settings::sanitize_assets, |s| {
                    crate::stickers::add_folders(&mut s.assets.sticker_dirs, &paths);
                    true
                })
            }
            SettingsMsg::AddQuickPhrase => self.edit_settings(
                |s| s.sanitize_assets() | s.sanitize_hotkeys(),
                |s| {
                    s.assets.phrases.push(nanatype_settings::QuickPhrase {
                        label: String::new(),
                        markup: String::new(),
                        send: false,
                        hotkey: None,
                    });
                    true
                },
            ),
            SettingsMsg::RemoveQuickPhrase(index) => self.edit_settings(
                |s| s.sanitize_assets() | s.sanitize_hotkeys(),
                |s| {
                    if index >= s.assets.phrases.len() {
                        return false;
                    }
                    s.assets.phrases.remove(index);
                    true
                },
            ),
            SettingsMsg::SetQuickPhraseLabel { index, label } => {
                self.edit_settings(Settings::sanitize_assets, |s| {
                    match s.assets.phrases.get_mut(index) {
                        Some(p) => {
                            p.label = label;
                            true
                        }
                        None => false,
                    }
                })
            }
            SettingsMsg::SetQuickPhraseMarkup { index, markup } => {
                self.edit_settings(Settings::sanitize_assets, |s| {
                    match s.assets.phrases.get_mut(index) {
                        Some(p) => {
                            p.markup = markup;
                            true
                        }
                        None => false,
                    }
                })
            }
            SettingsMsg::SetQuickPhraseSend { index, send } => {
                self.edit_settings(Settings::sanitize_assets, |s| {
                    match s.assets.phrases.get_mut(index) {
                        Some(p) => {
                            p.send = send;
                            true
                        }
                        None => false,
                    }
                })
            }
            SettingsMsg::SetAutoMatchEnabled(enabled) => {
                self.edit_settings(Settings::sanitize_text_match, |s| {
                    s.text_match.enabled = enabled;
                    true
                })
            }
            SettingsMsg::AddMatchRule => self.edit_settings(Settings::sanitize_text_match, |s| {
                s.text_match
                    .rules
                    .push(nanatype_settings::MatchRule::default());
                true
            }),
            SettingsMsg::RemoveMatchRule(index) => {
                self.edit_settings(Settings::sanitize_text_match, |s| {
                    if index >= s.text_match.rules.len() {
                        return false;
                    }
                    s.text_match.rules.remove(index);
                    true
                })
            }
            SettingsMsg::EditMatchRule { index, edit } => {
                self.edit_settings(Settings::sanitize_text_match, |s| {
                    use crate::msg::MatchRuleEdit as E;
                    let Some(rule) = s.text_match.rules.get_mut(index) else {
                        return false;
                    };
                    match edit {
                        E::Enabled(v) => rule.enabled = v,
                        E::Pattern(v) => rule.pattern = v,
                        E::IgnoreCase(v) => rule.ignore_case = v,
                        E::Look(v) => rule.look = v,
                        E::Alert(v) => rule.alert = v,
                    }
                    true
                })
            }
            SettingsMsg::ClearHotkey(action) => self.edit_settings(
                |s| s.sanitize_hotkeys() | s.sanitize_general() | s.sanitize_assets(),
                |s| {
                    action.set(s, None);
                    true
                },
            ),
            SettingsMsg::ResetHotkey(action) => self.edit_settings(
                |s| s.sanitize_hotkeys() | s.sanitize_general() | s.sanitize_assets(),
                |s| {
                    let default = action.default_binding();
                    action.bind(s, default);
                    true
                },
            ),
            SettingsMsg::SetHistoryDirection(dir) => {
                self.edit_settings(Settings::sanitize_history, |s| {
                    s.history.direction = dir;
                    true
                })
            }
            SettingsMsg::SetHistoryVisibleItems(count) => {
                self.edit_settings(Settings::sanitize_history, |s| {
                    s.history.visible_items = count;
                    true
                })
            }
            SettingsMsg::SetHistoryMaxItems(count) => {
                self.edit_settings(Settings::sanitize_history, |s| {
                    s.history.max_items = count;
                    true
                })
            }
            SettingsMsg::SetHistoryFadeAfterS(secs) => {
                self.edit_settings(Settings::sanitize_history, |s| {
                    s.history.fade_after_s = secs;
                    true
                })
            }
            SettingsMsg::SetHistoryAvatar(show) => {
                self.edit_settings(Settings::sanitize_history, |s| {
                    s.history.show_avatar = show;
                    true
                })
            }
            SettingsMsg::SetHistoryName(show) => {
                self.edit_settings(Settings::sanitize_history, |s| {
                    s.history.show_name = show;
                    true
                })
            }
            SettingsMsg::SetHistoryTime(show) => {
                self.edit_settings(Settings::sanitize_history, |s| {
                    s.history.show_time = show;
                    true
                })
            }
            SettingsMsg::SetHistoryChatSeparate(separate) => self.edit_settings(
                |s| s.sanitize_history() | s.sanitize_overlays(),
                |s| {
                    s.history.chat.separate = separate;
                    true
                },
            ),
            SettingsMsg::SetChatFilterField {
                target,
                field,
                enabled,
            } => {
                let sanitize = match target {
                    ChatFilterTarget::History => Settings::sanitize_history,
                    ChatFilterTarget::Panel => Settings::sanitize_integrations,
                };
                self.edit_settings(sanitize, |s| {
                    let f = match target {
                        ChatFilterTarget::History => &mut s.history.chat.filter,
                        ChatFilterTarget::Panel => &mut s.integrations.chat.panel,
                    };
                    let slot = match field {
                        ChatFilterField::Text => &mut f.text,
                        ChatFilterField::SuperChat => &mut f.super_chat,
                        ChatFilterField::Gift => &mut f.gift,
                        ChatFilterField::Member => &mut f.member,
                    };
                    *slot = enabled;
                    true
                })
            }
            SettingsMsg::ToggleChatPanelFilterField(field) => {
                self.edit_settings(Settings::sanitize_integrations, |s| {
                    let f = &mut s.integrations.chat.panel;
                    let slot = match field {
                        ChatFilterField::Text => &mut f.text,
                        ChatFilterField::SuperChat => &mut f.super_chat,
                        ChatFilterField::Gift => &mut f.gift,
                        ChatFilterField::Member => &mut f.member,
                    };
                    *slot = !*slot;
                    true
                })
            }
            SettingsMsg::SetHistoryChatMinGiftCoin(coin) => {
                self.edit_settings(Settings::sanitize_history, |s| {
                    s.history.chat.filter.min_gift_coin = coin;
                    true
                })
            }
            SettingsMsg::SetHistoryShowQuote(show) => {
                self.edit_settings(Settings::sanitize_history, |s| {
                    s.history.show_quote = show;
                    true
                })
            }
            SettingsMsg::SetHistoryArchiveEnabled(enabled) => {
                self.edit_settings(Settings::sanitize_history, |s| {
                    s.history.archive.enabled = enabled;
                    true
                })
            }
            SettingsMsg::SetHistorySync(sync) => {
                self.edit_settings(Settings::sanitize_history, |s| {
                    s.history.sync = sync;
                    true
                })
            }
            SettingsMsg::SetHistoryHideLatest(hide) => {
                self.edit_settings(Settings::sanitize_history, |s| {
                    s.history.hide_latest = hide;
                    true
                })
            }
            SettingsMsg::SetHistoryArchiveChat(chat) => {
                self.edit_settings(Settings::sanitize_history, |s| {
                    s.history.archive.chat = chat;
                    true
                })
            }
            SettingsMsg::SetHistoryArchiveKeepDays(days) => {
                self.edit_settings(Settings::sanitize_history, |s| {
                    s.history.archive.keep_days = days;
                    true
                })
            }
            SettingsMsg::SetChatPanelStyle(style) => {
                self.edit_settings(Settings::sanitize_integrations, |s| {
                    s.integrations.chat.panel_style = style;
                    true
                })
            }
            SettingsMsg::SetChatQuoteOnDisplay(quote) => {
                self.edit_settings(Settings::sanitize_integrations, |s| {
                    s.integrations.chat.quote_on_display = quote;
                    true
                })
            }
            SettingsMsg::SetVoteTitle(title) => {
                self.edit_settings(Settings::sanitize_interaction, |s| {
                    s.interaction.vote_title = title;
                    true
                })
            }
            SettingsMsg::SetVoteOptions(options) => {
                self.edit_settings(Settings::sanitize_interaction, |s| {
                    s.interaction.vote_options = options;
                    true
                })
            }
            SettingsMsg::SetVoteSecs(secs) => {
                self.edit_settings(Settings::sanitize_interaction, |s| {
                    s.interaction.vote_secs = secs;
                    true
                })
            }
            SettingsMsg::SetSongsEnabled(enabled) => {
                self.edit_settings(Settings::sanitize_interaction, |s| {
                    s.interaction.songs_enabled = enabled;
                    true
                })
            }
            SettingsMsg::SetSongKeyword(keyword) => {
                self.edit_settings(Settings::sanitize_interaction, |s| {
                    s.interaction.song_keyword = keyword;
                    true
                })
            }
            SettingsMsg::SetSongPerUser(count) => {
                self.edit_settings(Settings::sanitize_interaction, |s| {
                    s.interaction.song_per_user = count;
                    true
                })
            }
            SettingsMsg::SetSongCap(cap) => {
                self.edit_settings(Settings::sanitize_interaction, |s| {
                    s.interaction.song_cap = cap;
                    true
                })
            }
            SettingsMsg::SetSongCancelKeyword(keyword) => {
                self.edit_settings(Settings::sanitize_interaction, |s| {
                    s.interaction.song_cancel_keyword = keyword;
                    true
                })
            }
            SettingsMsg::SetCounterLabel(label) => {
                self.edit_settings(Settings::sanitize_interaction, |s| {
                    s.interaction.counter_label = label;
                    true
                })
            }
            SettingsMsg::SetCounterValue(value) => {
                self.edit_settings(Settings::sanitize_interaction, |s| {
                    s.interaction.counter_value = value;
                    true
                })
            }
            SettingsMsg::ResetCounter => self.edit_settings(Settings::sanitize_interaction, |s| {
                s.interaction.counter_value = 0;
                true
            }),
            SettingsMsg::BumpCounter(delta) => {
                self.edit_settings(Settings::sanitize_interaction, |s| {
                    s.interaction.bump_counter(i64::from(delta));
                    true
                })
            }
            SettingsMsg::SetKeywords(keywords) => {
                self.edit_settings(Settings::sanitize_interaction, |s| {
                    s.interaction.keywords = keywords;
                    true
                })
            }
            SettingsMsg::SetCountdownLabel(label) => {
                self.edit_settings(Settings::sanitize_interaction, |s| {
                    s.interaction.countdown_label = label;
                    true
                })
            }
            SettingsMsg::SetCountdownSecs(secs) => {
                self.edit_settings(Settings::sanitize_interaction, |s| {
                    s.interaction.countdown_secs = secs;
                    true
                })
            }
            SettingsMsg::AddTodo(text) => self.edit_settings(Settings::sanitize_interaction, |s| {
                let trimmed = text.trim();
                if trimmed.is_empty() || s.interaction.todos.len() >= nanatype_settings::MAX_TODOS {
                    return false;
                }
                s.interaction.todos.push(nanatype_settings::TodoItem {
                    text: trimmed.to_owned(),
                    done: false,
                });
                true
            }),
            SettingsMsg::ToggleTodo(index) => {
                self.edit_settings(Settings::sanitize_interaction, |s| {
                    match s.interaction.todos.get_mut(index) {
                        Some(item) => {
                            item.done = !item.done;
                            true
                        }
                        None => false,
                    }
                })
            }
            SettingsMsg::RemoveTodo(index) => {
                self.edit_settings(Settings::sanitize_interaction, |s| {
                    if index >= s.interaction.todos.len() {
                        return false;
                    }
                    s.interaction.todos.remove(index);
                    true
                })
            }
            SettingsMsg::ClearDoneTodos => {
                self.edit_settings(Settings::sanitize_interaction, |s| {
                    s.interaction.todos.retain(|t| !t.done);
                    true
                })
            }
            SettingsMsg::SetCaptionSecs(secs) => {
                self.edit_settings(Settings::sanitize_interaction, |s| {
                    s.interaction.caption_secs = secs;
                    true
                })
            }
            SettingsMsg::SetChatSourceEnabled { source, enabled } => {
                self.edit_settings(Settings::sanitize_integrations, |s| {
                    s.integrations.set_chat_source(source, enabled);
                    true
                })
            }
            SettingsMsg::SetBilibiliSource(source) => {
                self.edit_settings(Settings::sanitize_integrations, |s| {
                    s.integrations.bilibili.source = source;
                    true
                })
            }
            SettingsMsg::SetCometPort(port) => {
                self.edit_settings(Settings::sanitize_integrations, |s| {
                    s.integrations.comet.port = port;
                    true
                })
            }
            SettingsMsg::SetTwitchChannel(channel) => {
                self.edit_settings(Settings::sanitize_integrations, |s| {
                    s.integrations.twitch.enabled = false;
                    s.integrations.twitch.channel = channel;
                    true
                })
            }
            SettingsMsg::SetTwitchThirdPartyEmotes(enabled) => {
                self.edit_settings(Settings::sanitize_integrations, |s| {
                    s.integrations.twitch.third_party_emotes = enabled;
                    true
                })
            }
            SettingsMsg::SetAvatarEnabled { sink, enabled } => {
                self.edit_settings(Settings::sanitize_integrations, |s| match sink {
                    Sink::Vts => {
                        s.integrations.vts.enabled = enabled;
                        true
                    }
                    Sink::NanaLive => {
                        s.integrations.nanalive.enabled = enabled;
                        true
                    }
                    _ => false,
                })
            }
            SettingsMsg::SetAvatarPort { sink, port } => {
                self.edit_settings(Settings::sanitize_integrations, |s| match sink {
                    Sink::Vts => {
                        s.integrations.vts.port = port;
                        true
                    }
                    Sink::NanaLive => {
                        s.integrations.nanalive.port = port;
                        true
                    }
                    _ => false,
                })
            }
            SettingsMsg::SetAvatarLipSync { sink, enabled } => {
                self.edit_settings(Settings::sanitize_integrations, |s| match sink {
                    Sink::Vts => {
                        s.integrations.vts.lip_sync = enabled;
                        true
                    }
                    Sink::NanaLive => {
                        s.integrations.nanalive.lip_sync = enabled;
                        true
                    }
                    _ => false,
                })
            }
            SettingsMsg::SetAvatarMouthParam { sink, param } => {
                self.edit_settings(Settings::sanitize_integrations, |s| match sink {
                    Sink::Vts => {
                        s.integrations.vts.mouth_param = param;
                        true
                    }
                    Sink::NanaLive => {
                        s.integrations.nanalive.mouth_param = param;
                        true
                    }
                    _ => false,
                })
            }
            SettingsMsg::SetAvatarMouthAmp { sink, amp } => {
                self.edit_settings(Settings::sanitize_integrations, |s| match sink {
                    Sink::Vts => {
                        s.integrations.vts.mouth_amp = amp;
                        true
                    }
                    Sink::NanaLive => {
                        s.integrations.nanalive.mouth_amp = amp;
                        true
                    }
                    _ => false,
                })
            }
            SettingsMsg::SetAvatarResetExpressions { sink, reset } => {
                self.edit_settings(Settings::sanitize_integrations, |s| match sink {
                    Sink::Vts => {
                        s.integrations.vts.reset_expressions = reset;
                        true
                    }
                    Sink::NanaLive => {
                        s.integrations.nanalive.reset_expressions = reset;
                        true
                    }
                    _ => false,
                })
            }
            SettingsMsg::SetAvatarExpressionMap {
                sink,
                key,
                hotkey_id,
            } => self.edit_settings(Settings::sanitize_integrations, |s| {
                let avatar = match sink {
                    Sink::Vts => &mut s.integrations.vts,
                    Sink::NanaLive => &mut s.integrations.nanalive,
                    _ => return false,
                };
                if hotkey_id.is_empty() {
                    avatar.expressions.remove(&key);
                } else {
                    avatar.expressions.insert(key, hotkey_id);
                }
                true
            }),
            SettingsMsg::SetOscEnabled(enabled) => {
                self.edit_settings(Settings::sanitize_integrations, |s| {
                    s.integrations.osc.enabled = enabled;
                    true
                })
            }
            SettingsMsg::SetOscHost(host) => {
                self.edit_settings(Settings::sanitize_integrations, |s| {
                    s.integrations.osc.host = host;
                    true
                })
            }
            SettingsMsg::SetOscPort(port) => {
                self.edit_settings(Settings::sanitize_integrations, |s| {
                    s.integrations.osc.port = port;
                    true
                })
            }
            SettingsMsg::SetOscPrefix(prefix) => {
                self.edit_settings(Settings::sanitize_integrations, |s| {
                    s.integrations.osc.prefix = prefix;
                    true
                })
            }
            SettingsMsg::SetWebsocketEnabled(enabled) => {
                self.edit_settings(Settings::sanitize_integrations, |s| {
                    s.integrations.websocket.enabled = enabled;
                    true
                })
            }
            SettingsMsg::SetWebsocketPort(port) => {
                self.edit_settings(Settings::sanitize_integrations, |s| {
                    if port < 1024 {
                        return false;
                    }
                    s.integrations.websocket.port = port;
                    true
                })
            }
            SettingsMsg::SetSpeechMode(mode) => {
                self.edit_settings(Settings::sanitize_speech, |s| {
                    s.speech.mode = mode;
                    true
                })
            }
            SettingsMsg::SetSpeechSilenceSeconds(secs) => {
                self.edit_settings(Settings::sanitize_speech, |s| {
                    s.speech.silence_seconds = secs;
                    true
                })
            }
            SettingsMsg::SetSpeechBackend(backend) => {
                self.edit_settings(Settings::sanitize_speech, |s| {
                    s.speech.backend = backend;
                    if s.speech.backend == SpeechBackend::System
                        && s.speech.language.as_deref() == Some("auto")
                    {
                        s.speech.language = None;
                    }
                    true
                })
            }
            SettingsMsg::SetSpeechPreset(preset) => {
                self.edit_settings(Settings::sanitize_speech, |s| {
                    s.speech.preset = preset;
                    true
                })
            }
            SettingsMsg::SetSpeechDownloadSource(source) => {
                self.edit_settings(Settings::sanitize_speech, |s| {
                    s.speech.download_source = source;
                    true
                })
            }
            SettingsMsg::SetSpeechDevice(device) => {
                self.edit_settings(Settings::sanitize_speech, |s| {
                    s.speech.device = device;
                    true
                })
            }
            SettingsMsg::SetSpeechLanguage(lang) => {
                self.edit_settings(Settings::sanitize_speech, |s| {
                    s.speech.language = lang;
                    true
                })
            }
            SettingsMsg::SetSpeechStyleEnabled(enabled) => {
                self.edit_settings(Settings::sanitize_speech, |s| {
                    s.speech.style.enabled = enabled;
                    true
                })
            }
            SettingsMsg::SetSpeechStyleLearnFromEdits(learn) => {
                self.edit_settings(Settings::sanitize_speech, |s| {
                    s.speech.style.learn_from_edits = learn;
                    true
                })
            }
            SettingsMsg::SetSpeechStyleLearnFromText(learn) => {
                self.edit_settings(Settings::sanitize_speech, |s| {
                    s.speech.style.learn_from_text = learn;
                    true
                })
            }
            SettingsMsg::SetSpeechStyleMaxVocabSize(max_vocab) => {
                self.edit_settings(Settings::sanitize_speech, |s| {
                    s.speech.style.max_vocab_size = max_vocab;
                    true
                })
            }
            SettingsMsg::SetSpeechStyleCleanFillers(clean) => {
                self.edit_settings(Settings::sanitize_speech, |s| {
                    s.speech.style.clean_fillers = clean;
                    true
                })
            }
            SettingsMsg::SetSpeechStyleStripTrailingPeriod(strip) => {
                self.edit_settings(Settings::sanitize_speech, |s| {
                    s.speech.style.strip_trailing_period = strip;
                    true
                })
            }
            SettingsMsg::AddSpeechHotwords(text) => {
                self.edit_settings(Settings::sanitize_speech, |s| {
                    for word in crate::ui::settings::controls::split_terms(&text) {
                        let w: String = word.chars().take(64).collect();
                        if !w.is_empty() && !s.speech.style.custom_hotwords.contains(&w) {
                            s.speech.style.custom_hotwords.push(w);
                        }
                    }
                    if s.speech.style.custom_hotwords.len() > nanatype_settings::MAX_SPEECH_HOTWORDS
                    {
                        s.speech
                            .style
                            .custom_hotwords
                            .truncate(nanatype_settings::MAX_SPEECH_HOTWORDS);
                    }
                    true
                })
            }
            SettingsMsg::RemoveSpeechHotword(word) => {
                self.edit_settings(Settings::sanitize_speech, |s| {
                    s.speech.style.custom_hotwords.retain(|w| w != &word);
                    true
                })
            }
            SettingsMsg::SetTtsEnabled(enabled) => {
                self.edit_settings(Settings::sanitize_tts, |s| {
                    s.tts.enabled = enabled;
                    true
                })
            }
            SettingsMsg::SetTtsVoice(voice) => self.edit_settings(Settings::sanitize_tts, |s| {
                s.tts.voice = voice;
                true
            }),
            SettingsMsg::SetTtsRate(rate) => self.edit_settings(Settings::sanitize_tts, |s| {
                s.tts.rate = rate;
                true
            }),
            SettingsMsg::SetTtsVolume(vol) => self.edit_settings(Settings::sanitize_tts, |s| {
                s.tts.volume = vol;
                true
            }),
            SettingsMsg::SetTtsChat(chat) => self.edit_settings(Settings::sanitize_tts, |s| {
                s.tts.chat = chat;
                true
            }),
            SettingsMsg::SetTtsPaceTyping(pace) => {
                self.edit_settings(Settings::sanitize_tts, |s| {
                    s.tts.pace_typing = pace;
                    true
                })
            }
            SettingsMsg::SetLyricsLocalDir(dir) => {
                self.edit_settings(Settings::sanitize_lyrics, |s| {
                    s.lyrics.local_dir = dir;
                    true
                })
            }
            SettingsMsg::SetLyricsProviderEnabled { provider, enabled } => {
                self.edit_settings(Settings::sanitize_lyrics, |s| {
                    if enabled {
                        if !s.lyrics.providers.contains(&provider) {
                            s.lyrics.providers.push(provider);
                        }
                    } else {
                        s.lyrics.providers.retain(|p| *p != provider);
                    }
                    true
                })
            }
            SettingsMsg::MoveLyricsProvider { provider, delta } => {
                self.edit_settings(Settings::sanitize_lyrics, |s| {
                    if let Some(pos) = s.lyrics.providers.iter().position(|p| *p == provider) {
                        if delta < 0 && pos > 0 {
                            s.lyrics.providers.swap(pos - 1, pos);
                        } else if delta > 0 && pos + 1 < s.lyrics.providers.len() {
                            s.lyrics.providers.swap(pos, pos + 1);
                        }
                    }
                    true
                })
            }
            SettingsMsg::AddLyricsBlockedApp {
                app_id,
                clear_pinned_if_match,
            } => self.edit_settings(Settings::sanitize_lyrics, |s| {
                if !s
                    .lyrics
                    .blocked_apps
                    .iter()
                    .any(|b| b.eq_ignore_ascii_case(&app_id))
                {
                    s.lyrics.blocked_apps.push(app_id.clone());
                }
                if clear_pinned_if_match
                    && s.lyrics
                        .pinned_app
                        .as_deref()
                        .is_some_and(|p| p.eq_ignore_ascii_case(&app_id))
                {
                    s.lyrics.pinned_app = None;
                }
                true
            }),
            SettingsMsg::RemoveLyricsBlockedApp(app_id) => {
                self.edit_settings(Settings::sanitize_lyrics, |s| {
                    s.lyrics
                        .blocked_apps
                        .retain(|item| !item.eq_ignore_ascii_case(&app_id));
                    true
                })
            }
            SettingsMsg::SetLyricsShowNameplate(show) => {
                self.edit_settings(Settings::sanitize_lyrics, |s| {
                    s.lyrics.show_nameplate = show;
                    true
                })
            }
            SettingsMsg::SetLyricsSecondaryLine(line) => {
                self.edit_settings(Settings::sanitize_lyrics, |s| {
                    s.lyrics.secondary_line = line;
                    true
                })
            }
            SettingsMsg::SetLyricsRevealMode(mode) => {
                self.edit_settings(Settings::sanitize_lyrics, |s| {
                    s.lyrics.reveal_mode = mode;
                    true
                })
            }
            SettingsMsg::SetLyricsPauseHideSecs(secs) => {
                self.edit_settings(Settings::sanitize_lyrics, |s| {
                    s.lyrics.pause_hide_secs = secs;
                    true
                })
            }
            SettingsMsg::SetLyricsNoLyrics(behavior) => {
                self.edit_settings(Settings::sanitize_lyrics, |s| {
                    s.lyrics.no_lyrics = behavior;
                    true
                })
            }
            SettingsMsg::SetLyricsInterlude(behavior) => {
                self.edit_settings(Settings::sanitize_lyrics, |s| {
                    s.lyrics.interlude = behavior;
                    true
                })
            }
            SettingsMsg::SetLyricsInterludeGapMs(ms) => {
                self.edit_settings(Settings::sanitize_lyrics, |s| {
                    s.lyrics.interlude_gap_ms = ms;
                    true
                })
            }
            SettingsMsg::SetLyricsFilterBrowsers(filter) => {
                self.edit_settings(Settings::sanitize_lyrics, |s| {
                    s.lyrics.filter_browsers = filter;
                    true
                })
            }
            SettingsMsg::SetLyricsPinnedApp(app) => {
                self.edit_settings(Settings::sanitize_lyrics, |s| {
                    s.lyrics.pinned_app = app;
                    true
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        App, clear_floating_overlay_sizes_in, set_overlay_skin_in, set_overlay_template_in,
        set_overlays_lock_all_in, toggle_all_overlays_in,
    };
    use crate::app::shell::SettingsSections;
    use crate::windows::{AppWindow, OverlayId};
    use nanatype_settings::{Lock, Settings};

    fn edit_overlays_diff(
        settings: &mut Settings,
        edit: impl FnOnce(&mut Settings) -> bool,
    ) -> Option<SettingsSections> {
        let mut next = settings.clone();
        if !edit(&mut next) {
            return None;
        }
        next.sanitize_overlays();
        if next == *settings {
            return None;
        }
        let prev = std::mem::replace(settings, next);
        Some(SettingsSections::diff(&prev, settings))
    }

    #[test]
    fn tray_hint_claims_only_once() {
        let mut settings = Settings::default();
        assert!(!settings.general.tray_hint_shown);
        assert!(App::claim_first_tray_hint(&mut settings));
        assert!(settings.general.tray_hint_shown);
        assert!(!App::claim_first_tray_hint(&mut settings));
    }

    #[test]
    fn set_overlays_lock_all_locks_remaining_overlays_when_partially_locked() {
        let mut settings = Settings::default();
        let cid = settings
            .overlays
            .add_custom(nanatype_template::TEMPLATE_NOW_PLAYING)
            .unwrap();
        settings.overlays.display.lock = Lock::Locked;
        assert!(settings.overlays.any_locked());

        let sections = edit_overlays_diff(&mut settings, |s| set_overlays_lock_all_in(s, true))
            .expect("partial lock must still lock remaining overlays");
        assert!(sections.contains(SettingsSections::CUSTOM_OVERLAY_GEOMETRY));
        assert!(sections.contains(SettingsSections::OVERLAY_WINDOW));
        assert!(!sections.contains(SettingsSections::CUSTOM_OVERLAY_STRUCTURE));
        assert_eq!(settings.overlays.display.lock, Lock::Locked);
        assert_eq!(settings.overlays.history.lock, Lock::Locked);
        assert_eq!(settings.overlays.danmaku.lock, Lock::Locked);
        assert_eq!(settings.overlays.lyrics.lock, Lock::Locked);
        assert_eq!(
            settings
                .overlays
                .custom
                .iter()
                .find(|c| c.id == cid)
                .unwrap()
                .overlay
                .lock,
            Lock::Locked
        );
        assert_eq!(
            edit_overlays_diff(&mut settings, |s| set_overlays_lock_all_in(s, true)),
            None
        );

        let unlocked = edit_overlays_diff(&mut settings, |s| set_overlays_lock_all_in(s, false))
            .expect("unlock all must unlock every overlay");
        assert!(unlocked.contains(SettingsSections::CUSTOM_OVERLAY_GEOMETRY));
        assert!(unlocked.contains(SettingsSections::OVERLAY_WINDOW));
        assert!(!unlocked.contains(SettingsSections::CUSTOM_OVERLAY_STRUCTURE));
        assert!(!settings.overlays.any_locked());
    }

    #[test]
    fn apply_saved_sizes_updates_custom_overlay_bounds() {
        use nana_ui_platform::{WindowId, host::WindowCommand};

        let mut settings = Settings::default();
        let cid = settings
            .overlays
            .add_custom(nanatype_template::TEMPLATE_NOW_PLAYING)
            .unwrap();
        settings.overlays.custom[0].overlay.size = Some([480.0, 210.0]);
        let custom_target = AppWindow::Overlay(OverlayId::Custom(cid.clone()));
        let display_target = AppWindow::Overlay(OverlayId::Display);
        let custom_id = WindowId(crate::windows::CUSTOM_OVERLAY_WINDOW_ID_BASE);
        let display_id = AppWindow::Overlay(OverlayId::Display).fixed_id().unwrap();
        let skin = nanatype_skin::PreparedSkin::default();
        let ext = std::collections::BTreeMap::new();
        let overlay_skins = std::collections::HashMap::new();

        let cmds = super::appearance::saved_overlay_size_commands_with(
            |target| {
                if *target == custom_target {
                    Some((
                        nanatype_settings::Placement {
                            x: 120.0,
                            y: 80.0,
                            w: 320.0,
                            h: 140.0,
                        },
                        custom_id,
                    ))
                } else if *target == display_target {
                    Some((
                        nanatype_settings::Placement {
                            x: 10.0,
                            y: 20.0,
                            w: 400.0,
                            h: 200.0,
                        },
                        display_id,
                    ))
                } else {
                    None
                }
            },
            &skin,
            &ext,
            &overlay_skins,
            &settings,
        );
        assert!(
            cmds.iter().any(|cmd| matches!(
                cmd,
                WindowCommand::SetBounds { id, position, size }
                    if *id == custom_id && *position == (120.0, 80.0) && *size == (480.0, 210.0)
            )),
            "expected SetBounds for custom overlay {cid} at (480, 210), got: {cmds:?}"
        );
        assert!(
            cmds.iter().any(|cmd| matches!(
                cmd,
                WindowCommand::SetBounds { id, .. } if *id == display_id
            )),
            "expected SetBounds for built-in Display overlay, got: {cmds:?}"
        );
    }

    #[test]
    fn custom_overlay_resize_and_lock_emit_geometry_only() {
        let mut settings = Settings::default();
        let cid = settings
            .overlays
            .add_custom(nanatype_template::TEMPLATE_NOW_PLAYING)
            .unwrap();
        // Pre-lock display so locking the custom overlay does not also set OVERLAY_LOCKED_NEWLY.
        settings.overlays.display.lock = Lock::Locked;
        let target = OverlayId::Custom(cid);

        let resize_sections = edit_overlays_diff(&mut settings, |s| {
            target.window_config_mut(s).unwrap().size = Some([512.0, 192.0]);
            true
        })
        .expect("resize must mutate");
        assert_eq!(resize_sections, SettingsSections::CUSTOM_OVERLAY_GEOMETRY);

        let lock_sections = edit_overlays_diff(&mut settings, |s| {
            target.window_config_mut(s).unwrap().lock = Lock::Locked;
            true
        })
        .expect("lock must mutate");
        assert_eq!(lock_sections, SettingsSections::CUSTOM_OVERLAY_GEOMETRY);

        let vis_sections = edit_overlays_diff(&mut settings, |s| {
            target.window_config_mut(s).unwrap().visible = false;
            true
        })
        .expect("visibility toggle must mutate");
        assert_eq!(vis_sections, SettingsSections::CUSTOM_OVERLAY_GEOMETRY);

        let top_sections = edit_overlays_diff(&mut settings, |s| {
            target.window_config_mut(s).unwrap().always_on_top = false;
            true
        })
        .expect("always_on_top must mutate");
        assert_eq!(top_sections, SettingsSections::CUSTOM_OVERLAY_GEOMETRY);
    }

    #[test]
    fn custom_overlay_template_looks_up_skin_package_id_not_overlay_id() {
        use std::collections::{BTreeMap, HashMap};
        use std::sync::Arc;

        let mut settings = Settings::default();
        let cid = settings
            .overlays
            .add_custom(nanatype_template::TEMPLATE_NOW_PLAYING)
            .unwrap();
        settings.overlays.custom[0].overlay.skin = Some("skin.override".into());

        let mut main_skin = nanatype_skin::PreparedSkin::default();
        main_skin.meta.id = settings.skin.id.clone();

        let mut override_skin = nanatype_skin::PreparedSkin::default();
        override_skin.meta.id = "skin.override".into();
        let custom_spec = nanatype_template::TemplateSpec {
            id: "override.now_playing".into(),
            overrides: Some(nanatype_template::TEMPLATE_NOW_PLAYING.into()),
            default_size: [777.0, 222.0],
            ..Default::default()
        };
        override_skin
            .templates
            .insert("override.now_playing".into(), custom_spec);

        let mut bogus_by_overlay_id = nanatype_skin::PreparedSkin::default();
        let bogus_spec = nanatype_template::TemplateSpec {
            id: "bogus.now_playing".into(),
            overrides: Some(nanatype_template::TEMPLATE_NOW_PLAYING.into()),
            default_size: [999.0, 111.0],
            ..Default::default()
        };
        bogus_by_overlay_id
            .templates
            .insert("bogus.now_playing".into(), bogus_spec);

        let mut overlay_skins = HashMap::new();
        overlay_skins.insert(
            "skin.override".into(),
            super::appearance::PreparedOverlaySkin {
                skin: Arc::new(override_skin),
                urls: Arc::new(HashMap::new()),
                default_overflow: nanatype_model::Overflow::Scroll,
                _fonts: nana_ui::HostFontScope::new(),
            },
        );
        overlay_skins.insert(
            cid.clone(),
            super::appearance::PreparedOverlaySkin {
                skin: Arc::new(bogus_by_overlay_id),
                urls: Arc::new(HashMap::new()),
                default_overflow: nanatype_model::Overflow::Scroll,
                _fonts: nana_ui::HostFontScope::new(),
            },
        );

        let ext = BTreeMap::new();
        let resolved = App::resolve_custom_overlay_template(
            &settings.overlays.custom[0],
            &settings,
            &main_skin,
            &overlay_skins,
            &ext,
        )
        .expect("template resolves");
        assert_eq!(resolved.id, "override.now_playing");
        assert_eq!(resolved.default_size, [777.0, 222.0]);

        // Clearing the skin override falls back to main_skin even if `overlay_skins` contains `cid`.
        settings.overlays.custom[0].overlay.skin = None;
        let fallback = App::resolve_custom_overlay_template(
            &settings.overlays.custom[0],
            &settings,
            &main_skin,
            &overlay_skins,
            &ext,
        )
        .expect("fallback template resolves");
        assert_eq!(fallback.id, nanatype_template::TEMPLATE_NOW_PLAYING);
    }

    #[test]
    fn set_overlay_skin_is_symmetric_across_all_five_overlay_kinds() {
        let mut settings = Settings::default();
        let cid = settings
            .overlays
            .add_custom(nanatype_template::TEMPLATE_NOW_PLAYING)
            .unwrap();
        let global_before = settings.skin.id.clone();

        for target in [
            OverlayId::Display,
            OverlayId::History,
            OverlayId::Danmaku,
            OverlayId::Lyrics,
        ] {
            let sections = edit_overlays_diff(&mut settings, |s| {
                set_overlay_skin_in(s, &target, Some("nanatype.night".into()))
            })
            .expect("standard overlay skin override must mutate");
            assert_eq!(settings.skin.id, global_before);
            assert_eq!(target.skin_override(&settings), Some("nanatype.night"));
            assert!(sections.contains(SettingsSections::OVERLAY_SKINS));
            assert!(sections.contains(SettingsSections::OVERLAY_WINDOW));
            assert!(!sections.contains(SettingsSections::SKIN));
        }

        let custom = OverlayId::Custom(cid);
        let custom_sections = edit_overlays_diff(&mut settings, |s| {
            set_overlay_skin_in(s, &custom, Some("nanatype.night".into()))
        })
        .expect("custom overlay skin override must mutate");
        assert_eq!(settings.skin.id, global_before);
        assert_eq!(custom.skin_override(&settings), Some("nanatype.night"));
        assert!(custom_sections.contains(SettingsSections::CUSTOM_OVERLAY_STRUCTURE));
        assert!(!custom_sections.contains(SettingsSections::SKIN));
    }

    #[test]
    fn set_overlay_template_is_symmetric_and_clears_stale_params() {
        let mut settings = Settings::default();
        let cid = settings
            .overlays
            .add_custom(nanatype_template::TEMPLATE_NOW_PLAYING)
            .unwrap();

        for target in [
            OverlayId::Display,
            OverlayId::History,
            OverlayId::Danmaku,
            OverlayId::Lyrics,
        ] {
            target
                .window_config_mut(&mut settings)
                .unwrap()
                .template_params
                .insert("stale".into(), nanatype_model::ParamValue::Bool(true));
            let sections = edit_overlays_diff(&mut settings, |s| {
                set_overlay_template_in(s, &target, Some("custom.tmpl".into()))
            })
            .expect("standard overlay template must mutate");
            assert_eq!(
                target
                    .overlay_settings(&settings)
                    .unwrap()
                    .template
                    .as_deref(),
                Some("custom.tmpl")
            );
            assert!(
                target
                    .window_config(&settings)
                    .unwrap()
                    .template_params
                    .is_empty()
            );
            assert!(sections.contains(SettingsSections::OVERLAY_SKINS));
        }

        let custom = OverlayId::Custom(cid);
        custom
            .window_config_mut(&mut settings)
            .unwrap()
            .template_params
            .insert("old_param".into(), nanatype_model::ParamValue::Bool(true));
        let custom_sections = edit_overlays_diff(&mut settings, |s| {
            set_overlay_template_in(s, &custom, Some(nanatype_template::TEMPLATE_CLOCK.into()))
        })
        .expect("custom template change must mutate");
        assert_eq!(
            settings.overlays.custom[0].template,
            nanatype_template::TEMPLATE_CLOCK
        );
        assert!(
            settings.overlays.custom[0]
                .overlay
                .template_params
                .is_empty()
        );
        assert_eq!(custom_sections, SettingsSections::CUSTOM_OVERLAY_STRUCTURE);
    }

    #[test]
    fn toggle_and_clear_floating_sizes_include_custom_overlays_symmetrically() {
        let mut settings = Settings::default();
        settings.history.chat.separate = true;
        settings.lyrics.enabled = true;
        let cid = settings
            .overlays
            .add_custom(nanatype_template::TEMPLATE_NOW_PLAYING)
            .unwrap();
        let custom = OverlayId::Custom(cid);

        for id in OverlayId::all_in(&settings) {
            let cfg = id.window_config_mut(&mut settings).unwrap();
            cfg.visible = true;
            cfg.size = Some([320.0, 180.0]);
        }

        let hidden = edit_overlays_diff(&mut settings, toggle_all_overlays_in)
            .expect("toggle all must hide every active overlay including custom");
        assert!(hidden.contains(SettingsSections::OVERLAY_WINDOW));
        assert!(hidden.contains(SettingsSections::CUSTOM_OVERLAY_GEOMETRY));
        assert!(!custom.window_config(&settings).unwrap().visible);
        assert!(!settings.overlays.lyrics.visible);

        let cleared = edit_overlays_diff(&mut settings, clear_floating_overlay_sizes_in)
            .expect("clear floating sizes must clear standard and custom overlay sizes");
        assert!(cleared.contains(SettingsSections::OVERLAY_WINDOW));
        assert!(cleared.contains(SettingsSections::CUSTOM_OVERLAY_GEOMETRY));
        for id in OverlayId::all_in(&settings) {
            assert_eq!(id.window_config(&settings).unwrap().size, None);
        }
    }
}
