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
use nana_ui_platform::host::WindowCommand;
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
use crate::windows::{QuickBarState, WindowKind, WindowManager};

pub use appearance::AppearanceState;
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
        self.apply_settings_sections(Some(&prev.performance), prev.general.input_mode, sections);
        true
    }

    pub(crate) fn settings_msg(&mut self, msg: crate::msg::SettingsMsg) -> bool {
        let prev_performance = self.settings.performance.clone();
        let prev_input_mode = self.settings.general.input_mode;
        let Some(sections) = mutate_settings(&mut self.settings, msg) else {
            return false;
        };
        self.apply_settings_sections(Some(&prev_performance), prev_input_mode, sections);
        true
    }

    fn apply_settings_sections(
        &mut self,
        prev_performance: Option<&nanatype_settings::PerformanceSettings>,
        prev_input_mode: nanatype_settings::InputMode,
        sections: SettingsSections,
    ) {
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
            self.refresh_external_template_owners();
            self.apply_saved_sizes();
        }
        if sections.contains(SettingsSections::CUSTOM_OVERLAY_STRUCTURE) {
            self.sync_custom_overlay_skins();
            self.refresh_external_template_owners();
            self.apply_saved_sizes();
            self.scene_tick();
        }
        if sections.any(
            SettingsSections::SKIN_LOOK
                | SettingsSections::SKIN_PROFILE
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
            self.script_mode_changed(prev_input_mode);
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

    pub(crate) fn custom_overlay_template(
        &self,
        id: &str,
    ) -> Option<nanatype_template::TemplateSpec> {
        let cfg = self.settings.overlays.custom.iter().find(|c| c.id == id)?;
        self.ui.external_templates.with_untracked(|ext| {
            Self::resolve_custom_overlay_template(
                cfg,
                &self.settings,
                &self.appearance.skin,
                &self.appearance.overlay_skins,
                ext,
            )
        })
    }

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
                && self.custom_overlay_template(&cfg.id).is_some_and(|spec| {
                    spec.used_namespaces
                        .contains(&nanatype_template::BindingNamespace::Clock)
                })
        });
        let needed = clock_active
            || self.session.chat_scene.vote_timed()
            || self.session.chat_scene.ticking(wall);
        if !needed || self.session.scene_tick {
            return;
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
        let prev = self.settings.overlays.input.visible;
        crate::windows::set_input_visibility(&mut self.settings, &mut input_visible, visible);
        self.shell.input_visible = input_visible;
        if self.settings.overlays.input.visible != prev {
            self.ui.settings.set(Arc::new(self.settings.clone()));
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
            GlobalAction::Continue => self.run(Cmd::Continue),
            GlobalAction::Skip => self.run(Cmd::Skip),
            GlobalAction::Clear => self.run(Cmd::ClearDisplay),
            GlobalAction::ToggleMode => {
                self.settings_msg(crate::msg::SettingsMsg::ToggleInputMode);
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
                self.settings_msg(crate::msg::SettingsMsg::ToggleAllOverlays);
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
            self.settings_msg(crate::msg::SettingsMsg::ClaimFirstTrayHint);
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

pub fn mutate_settings(
    settings: &mut Settings,
    msg: crate::msg::SettingsMsg,
) -> Option<SettingsSections> {
    use crate::msg::{ChatFilterField, ChatFilterTarget, PlaybackAfterKind, SettingsMsg};
    use nanatype_bridge::Sink;
    use nanatype_model::AfterLine;
    use nanatype_settings::{CaptureBackground, InputMode, SpeechBackend};

    let mut sections = SettingsSections::default();
    let changed = match msg {
        SettingsMsg::CycleCharacter(delta) => {
            let before = settings.general.character;
            let prev_active = settings.general.active_character().clone();
            settings.general.cycle_character(i32::from(delta));
            settings.sanitize();
            if settings.general.character == before {
                false
            } else {
                sections.insert(SettingsSections::CORE_CONFIG);
                if settings.general.active_character() != prev_active {
                    sections.insert(SettingsSections::SPEAKER);
                }
                true
            }
        }
        SettingsMsg::SelectCharacter(index) => {
            let before = settings.general.character;
            let prev_active = settings.general.active_character().clone();
            settings.general.select_character(index);
            settings.sanitize();
            if settings.general.character == before {
                false
            } else {
                sections.insert(SettingsSections::CORE_CONFIG);
                if settings.general.active_character() != prev_active {
                    sections.insert(SettingsSections::SPEAKER);
                }
                true
            }
        }
        SettingsMsg::AddCharacter => {
            if settings.general.characters.len() >= nanatype_settings::MAX_CHARACTERS {
                false
            } else {
                let before = settings.general.characters.clone();
                let prev_active = settings.general.active_character().clone();
                settings.general.characters.push(Default::default());
                settings.sanitize();
                if settings.general.characters == before {
                    false
                } else {
                    sections.insert(SettingsSections::HOTKEYS | SettingsSections::CORE_CONFIG);
                    if settings.general.active_character() != prev_active {
                        sections.insert(SettingsSections::SPEAKER);
                    }
                    true
                }
            }
        }
        SettingsMsg::MoveCharacter { index, delta } => {
            let before = (
                settings.general.characters.clone(),
                settings.general.character,
            );
            let prev_active = settings.general.active_character().clone();
            settings.general.move_character(index, i32::from(delta));
            settings.sanitize();
            let after = (&settings.general.characters, settings.general.character);
            if (&before.0, before.1) == after {
                false
            } else {
                if before.0 != settings.general.characters {
                    sections.insert(SettingsSections::HOTKEYS);
                }
                sections.insert(SettingsSections::CORE_CONFIG);
                if settings.general.active_character() != prev_active {
                    sections.insert(SettingsSections::SPEAKER);
                }
                true
            }
        }
        SettingsMsg::RemoveCharacter(index) => {
            let before = (
                settings.general.characters.clone(),
                settings.general.character,
            );
            let prev_active = settings.general.active_character().clone();
            settings.general.remove_character(index);
            settings.sanitize();
            let after = (&settings.general.characters, settings.general.character);
            if (&before.0, before.1) == after {
                false
            } else {
                if before.0 != settings.general.characters {
                    sections.insert(SettingsSections::HOTKEYS);
                }
                sections.insert(SettingsSections::CORE_CONFIG);
                if settings.general.active_character() != prev_active {
                    sections.insert(SettingsSections::SPEAKER);
                }
                true
            }
        }
        SettingsMsg::SetCharacterName { index, name } => {
            let prev_active = settings.general.active_character().clone();
            let before = settings.general.characters.clone();
            if let Some(c) = settings.general.characters.get_mut(index) {
                c.name = name;
            }
            settings.sanitize();
            if settings.general.characters == before {
                false
            } else {
                sections.insert(SettingsSections::HOTKEYS | SettingsSections::CORE_CONFIG);
                if settings.general.active_character() != prev_active {
                    sections.insert(SettingsSections::SPEAKER);
                }
                true
            }
        }
        SettingsMsg::SetActiveCharacterName(name) => {
            let prev_active = settings.general.active_character().clone();
            let before = settings.general.characters.clone();
            let idx = settings.general.character;
            if let Some(c) = settings.general.characters.get_mut(idx) {
                c.name = name;
            }
            settings.sanitize();
            if settings.general.characters == before {
                false
            } else {
                sections.insert(SettingsSections::HOTKEYS | SettingsSections::CORE_CONFIG);
                if settings.general.active_character() != prev_active {
                    sections.insert(SettingsSections::SPEAKER);
                }
                true
            }
        }
        SettingsMsg::SetCharacterAvatar { index, path } => {
            let prev_active = settings.general.active_character().clone();
            let before = settings.general.characters.clone();
            if let Some(c) = settings.general.characters.get_mut(index) {
                c.avatar = Some(path);
            }
            settings.sanitize();
            if settings.general.characters == before {
                false
            } else {
                sections.insert(SettingsSections::HOTKEYS | SettingsSections::CORE_CONFIG);
                if settings.general.active_character() != prev_active {
                    sections.insert(SettingsSections::SPEAKER);
                }
                true
            }
        }
        SettingsMsg::ClearCharacterAvatar(index) => {
            let prev_active = settings.general.active_character().clone();
            let before = settings.general.characters.clone();
            if let Some(c) = settings.general.characters.get_mut(index) {
                c.avatar = None;
            }
            settings.sanitize();
            if settings.general.characters == before {
                false
            } else {
                sections.insert(SettingsSections::HOTKEYS | SettingsSections::CORE_CONFIG);
                if settings.general.active_character() != prev_active {
                    sections.insert(SettingsSections::SPEAKER);
                }
                true
            }
        }
        SettingsMsg::SetCharacterColor { index, color } => {
            let prev_active = settings.general.active_character().clone();
            let before = settings.general.characters.clone();
            if let Some(c) = settings.general.characters.get_mut(index) {
                c.color = color;
            }
            settings.sanitize();
            if settings.general.characters == before {
                false
            } else {
                sections.insert(SettingsSections::HOTKEYS | SettingsSections::CORE_CONFIG);
                if settings.general.active_character() != prev_active {
                    sections.insert(SettingsSections::SPEAKER);
                }
                true
            }
        }
        SettingsMsg::SetCharacterVoice { index, voice } => {
            let prev_active = settings.general.active_character().clone();
            let before = settings.general.characters.clone();
            if let Some(c) = settings.general.characters.get_mut(index) {
                c.voice = voice;
            }
            settings.sanitize();
            if settings.general.characters == before {
                false
            } else {
                sections.insert(SettingsSections::HOTKEYS | SettingsSections::CORE_CONFIG);
                if settings.general.active_character() != prev_active {
                    sections.insert(SettingsSections::SPEAKER);
                }
                true
            }
        }
        SettingsMsg::ToggleInputMode => {
            settings.general.input_mode = match settings.general.input_mode {
                InputMode::Compose => InputMode::Mirror,
                InputMode::Mirror | InputMode::Script => InputMode::Compose,
            };
            settings.sanitize();
            sections.insert(SettingsSections::INPUT_MODE | SettingsSections::CORE_CONFIG);
            true
        }
        SettingsMsg::SetInputMode(mode) => {
            let before = settings.general.input_mode;
            settings.general.input_mode = mode;
            settings.sanitize();
            if settings.general.input_mode == before {
                false
            } else {
                sections.insert(SettingsSections::INPUT_MODE | SettingsSections::CORE_CONFIG);
                true
            }
        }
        SettingsMsg::SetInputPresence(presence) => {
            let before = settings.general.input_presence;
            settings.general.input_presence = presence;
            settings.sanitize();
            if settings.general.input_presence == before {
                false
            } else {
                sections.insert(SettingsSections::INPUT_PRESENCE | SettingsSections::CORE_CONFIG);
                true
            }
        }
        SettingsMsg::SetInputOpacity(opacity) => {
            let before = settings.general.input_opacity;
            settings.general.input_opacity = opacity;
            settings.sanitize();
            settings.general.input_opacity != before
        }
        SettingsMsg::SetInputEdgeSnap(snap) => {
            let before = settings.general.input_edge_snap;
            settings.general.input_edge_snap = snap;
            settings.sanitize();
            if settings.general.input_edge_snap == before {
                false
            } else {
                sections.insert(SettingsSections::INPUT_EDGE_SNAP);
                true
            }
        }
        SettingsMsg::SetQuickOpacity(opacity) => {
            let before = settings.general.quick_opacity;
            settings.general.quick_opacity = opacity;
            settings.sanitize();
            settings.general.quick_opacity != before
        }
        SettingsMsg::SetLocale(locale) => {
            let before_raw = settings.general.locale.clone();
            let before_resolved = locale_of(settings);
            settings.general.locale = locale;
            settings.sanitize();
            if settings.general.locale == before_raw {
                false
            } else {
                if locale_of(settings) != before_resolved {
                    sections.insert(SettingsSections::LOCALE);
                }
                true
            }
        }
        SettingsMsg::SetChromeMode(mode) => {
            let before = settings.accessibility.chrome;
            settings.accessibility.chrome = mode;
            settings.sanitize();
            if settings.accessibility.chrome == before {
                false
            } else {
                sections.insert(SettingsSections::CHROME);
                true
            }
        }
        SettingsMsg::SetChromeAccent(accent) => {
            let before = settings.accessibility.accent;
            settings.accessibility.accent = accent;
            settings.sanitize();
            if settings.accessibility.accent == before {
                false
            } else {
                sections.insert(SettingsSections::CHROME);
                true
            }
        }
        SettingsMsg::SetContrastMode(contrast) => {
            let before = settings.accessibility.contrast;
            settings.accessibility.contrast = contrast;
            settings.sanitize();
            if settings.accessibility.contrast == before {
                false
            } else {
                sections.insert(SettingsSections::CHROME);
                true
            }
        }
        SettingsMsg::SetUiScaleFollowsSystem(follows) => {
            let before = settings.accessibility.ui_scale_follows_system;
            settings.accessibility.ui_scale_follows_system = follows;
            settings.sanitize();
            if settings.accessibility.ui_scale_follows_system == before {
                false
            } else {
                sections.insert(SettingsSections::CHROME | SettingsSections::ZOOM);
                true
            }
        }
        SettingsMsg::SetUiScale(scale) => {
            let before = settings.accessibility.ui_scale;
            settings.accessibility.ui_scale = scale;
            settings.sanitize();
            if settings.accessibility.ui_scale == before {
                false
            } else {
                sections.insert(SettingsSections::CHROME | SettingsSections::ZOOM);
                true
            }
        }
        SettingsMsg::SetCheckUpdates(enabled) => {
            let before = settings.general.check_updates;
            settings.general.check_updates = enabled;
            settings.sanitize();
            settings.general.check_updates != before
        }
        SettingsMsg::SetUpdateProxy(proxy) => {
            let before = settings.update.proxy.clone();
            settings.update.proxy = proxy;
            settings.sanitize();
            settings.update.proxy != before
        }
        SettingsMsg::SetDiagnosticsVerbose(verbose) => {
            let before = settings.diagnostics.verbose;
            settings.diagnostics.verbose = verbose;
            settings.sanitize();
            settings.diagnostics.verbose != before
        }
        SettingsMsg::SetOnboardingStep(step) => {
            let before = settings.general.onboarding_step;
            settings.general.onboarding_step =
                step.min(nanatype_settings::ONBOARDING_STEPS.saturating_sub(1));
            settings.sanitize();
            if settings.general.onboarding_step == before {
                false
            } else {
                sections.insert(SettingsSections::ONBOARDING_STEP);
                true
            }
        }
        SettingsMsg::CompleteOnboarding => {
            let prev_done = settings.general.onboarding_done;
            let prev_step = settings.general.onboarding_step;
            settings.general.onboarding_done = true;
            settings.general.onboarding_step = 0;
            settings.sanitize();
            if settings.general.onboarding_done != prev_done {
                sections.insert(SettingsSections::ONBOARDING_DONE);
            }
            if settings.general.onboarding_step != prev_step {
                sections.insert(SettingsSections::ONBOARDING_STEP);
            }
            settings.general.onboarding_done != prev_done
                || settings.general.onboarding_step != prev_step
        }
        SettingsMsg::SetCloseAction(action) => {
            if settings.general.close_action == action {
                false
            } else {
                settings.general.close_action = action;
                settings.sanitize();
                true
            }
        }
        SettingsMsg::RestartOnboarding => {
            let prev_done = settings.general.onboarding_done;
            let prev_step = settings.general.onboarding_step;
            let prev_vis = settings.overlays.display.visible;
            settings.general.onboarding_done = false;
            settings.general.onboarding_step = 0;
            settings.overlays.display.visible = true;
            settings.sanitize();
            if settings.general.onboarding_done != prev_done {
                sections.insert(SettingsSections::ONBOARDING_DONE);
            }
            if settings.general.onboarding_step != prev_step {
                sections.insert(SettingsSections::ONBOARDING_STEP);
            }
            settings.general.onboarding_done != prev_done
                || settings.general.onboarding_step != prev_step
                || settings.overlays.display.visible != prev_vis
        }
        SettingsMsg::ClaimFirstTrayHint => App::claim_first_tray_hint(settings),
        SettingsMsg::SetActiveProfile(id) => {
            let before = settings.general.profile.clone();
            settings.general.profile = id;
            settings.sanitize();
            settings.general.profile != before
        }
        SettingsMsg::SetProfileHotkeys(keys) => {
            let before = settings.hotkeys.profiles.clone();
            settings.hotkeys.profiles = keys;
            settings.sanitize();
            if settings.hotkeys.profiles == before {
                false
            } else {
                sections.insert(SettingsSections::HOTKEYS);
                true
            }
        }
        SettingsMsg::ToggleAllOverlays => {
            let show = !(settings.overlays.display.visible
                || settings.overlays.history.visible
                || (settings.history.chat.separate && settings.overlays.danmaku.visible));
            let before_d = settings.overlays.display.visible;
            let before_h = settings.overlays.history.visible;
            let before_k = settings.overlays.danmaku.visible;
            settings.overlays.display.visible = show;
            settings.overlays.history.visible = show;
            if settings.history.chat.separate {
                settings.overlays.danmaku.visible = show;
            }
            settings.sanitize();
            settings.overlays.display.visible != before_d
                || settings.overlays.history.visible != before_h
                || settings.overlays.danmaku.visible != before_k
        }
        SettingsMsg::ToggleOverlaysLock => {
            let was_locked = settings.overlays.any_locked();
            let before_custom = settings.overlays.custom.clone();
            let before_overlays = settings.overlays.clone();
            settings.overlays.toggle_lock();
            settings.sanitize();
            if settings.overlays == before_overlays {
                false
            } else {
                if !was_locked && settings.overlays.any_locked() {
                    sections.insert(SettingsSections::OVERLAY_LOCKED_NEWLY);
                }
                if settings.overlays.custom != before_custom {
                    sections.insert(SettingsSections::CUSTOM_OVERLAY_GEOMETRY);
                }
                true
            }
        }
        SettingsMsg::SetOverlaysLockAll(locked) => {
            let target = if locked {
                nanatype_settings::Lock::Locked
            } else {
                nanatype_settings::Lock::Interactive
            };
            let all_match = [
                settings.overlays.display.lock,
                settings.overlays.history.lock,
                settings.overlays.danmaku.lock,
                settings.overlays.lyrics.lock,
            ]
            .into_iter()
            .chain(settings.overlays.custom.iter().map(|c| c.overlay.lock))
            .all(|l| l == target);
            if all_match {
                false
            } else {
                let was_locked = settings.overlays.any_locked();
                let before_custom = settings.overlays.custom.clone();
                let before_overlays = settings.overlays.clone();
                for o in [
                    &mut settings.overlays.display.window,
                    &mut settings.overlays.history.window,
                    &mut settings.overlays.danmaku.window,
                    &mut settings.overlays.lyrics.window,
                ]
                .into_iter()
                .chain(settings.overlays.custom.iter_mut().map(|c| &mut c.overlay))
                {
                    o.lock = target;
                }
                settings.sanitize();
                if settings.overlays == before_overlays {
                    false
                } else {
                    if !was_locked && settings.overlays.any_locked() {
                        sections.insert(SettingsSections::OVERLAY_LOCKED_NEWLY);
                    }
                    if settings.overlays.custom != before_custom {
                        sections.insert(SettingsSections::CUSTOM_OVERLAY_GEOMETRY);
                    }
                    true
                }
            }
        }
        SettingsMsg::ToggleOverlayVisible(kind) => match kind {
            WindowKind::Danmaku => {
                let prev_sep = settings.history.chat.separate;
                let prev_vis = settings.overlays.danmaku.visible;
                if !settings.history.chat.separate {
                    settings.history.chat.separate = true;
                    settings.overlays.danmaku.visible = true;
                } else {
                    settings.overlays.danmaku.visible = !settings.overlays.danmaku.visible;
                }
                settings.sanitize();
                if settings.history.chat.separate != prev_sep {
                    sections.insert(SettingsSections::OUTPUT | SettingsSections::CORE_CONFIG);
                }
                settings.history.chat.separate != prev_sep
                    || settings.overlays.danmaku.visible != prev_vis
            }
            _ => {
                let Some(o) = kind.overlay_mut(settings) else {
                    return None;
                };
                let before = o.visible;
                o.visible = !o.visible;
                settings.sanitize();
                let after = kind.overlay(settings).is_some_and(|o| o.visible);
                if after == before {
                    false
                } else {
                    if kind == WindowKind::Lyrics {
                        sections.insert(SettingsSections::OUTPUT);
                    }
                    true
                }
            }
        },
        SettingsMsg::SetOverlayVisible { target, visible } => {
            let Some(o) = target.window_config_mut(settings) else {
                return None;
            };
            if o.visible == visible {
                return None;
            }
            o.visible = visible;
            settings.sanitize();
            match target {
                crate::windows::OverlayId::Lyrics => sections.insert(SettingsSections::OUTPUT),
                crate::windows::OverlayId::Custom(_) => {
                    sections.insert(SettingsSections::CUSTOM_OVERLAY_GEOMETRY)
                }
                _ => {}
            }
            true
        }
        SettingsMsg::ToggleOverlayVerticalText(target) => {
            let Some(o) = target.window_config_mut(settings) else {
                return None;
            };
            o.vertical_text = !o.vertical_text;
            settings.sanitize();
            true
        }
        SettingsMsg::SetOverlayVerticalText { target, vertical } => {
            let Some(o) = target.window_config_mut(settings) else {
                return None;
            };
            if o.vertical_text == vertical {
                return None;
            }
            o.vertical_text = vertical;
            settings.sanitize();
            true
        }
        SettingsMsg::SetOverlayVerticalNameSide { target, side } => {
            let Some(o) = target.window_config_mut(settings) else {
                return None;
            };
            if o.vertical_name_side == side {
                return None;
            }
            o.vertical_name_side = side;
            settings.sanitize();
            true
        }
        SettingsMsg::ToggleOverlayOnTop(target) => {
            let Some(o) = target.window_config_mut(settings) else {
                return None;
            };
            o.always_on_top = !o.always_on_top;
            settings.sanitize();
            if matches!(target, crate::windows::OverlayId::Custom(_)) {
                sections.insert(SettingsSections::CUSTOM_OVERLAY_GEOMETRY);
            }
            true
        }
        SettingsMsg::SetOverlayOnTop { target, on_top } => {
            let Some(o) = target.window_config_mut(settings) else {
                return None;
            };
            if o.always_on_top == on_top {
                return None;
            }
            o.always_on_top = on_top;
            settings.sanitize();
            if matches!(target, crate::windows::OverlayId::Custom(_)) {
                sections.insert(SettingsSections::CUSTOM_OVERLAY_GEOMETRY);
            }
            true
        }
        SettingsMsg::SetOverlayLock { target, lock } => {
            let was_locked = settings.overlays.any_locked();
            let Some(o) = target.window_config_mut(settings) else {
                return None;
            };
            if o.lock == lock {
                return None;
            }
            o.lock = lock;
            settings.sanitize();
            if !was_locked && settings.overlays.any_locked() {
                sections.insert(SettingsSections::OVERLAY_LOCKED_NEWLY);
            }
            if matches!(target, crate::windows::OverlayId::Custom(_)) {
                sections.insert(SettingsSections::CUSTOM_OVERLAY_GEOMETRY);
            }
            true
        }
        SettingsMsg::SetOverlayForceUniversal { target, force } => {
            let Some(o) = target.window_config_mut(settings) else {
                return None;
            };
            if o.force_universal_template == force {
                return None;
            }
            o.force_universal_template = force;
            settings.sanitize();
            if matches!(target, crate::windows::OverlayId::Custom(_)) {
                sections.insert(SettingsSections::CUSTOM_OVERLAY_STRUCTURE);
            }
            true
        }
        SettingsMsg::SetOverlayBackground { target, background } => {
            let Some(o) = target.window_config_mut(settings) else {
                return None;
            };
            if o.background == background {
                return None;
            }
            o.background = background;
            settings.sanitize();
            true
        }
        SettingsMsg::SetOverlayChromaColor { target, color } => {
            let Some(o) = target.window_config_mut(settings) else {
                return None;
            };
            let next = CaptureBackground::Chroma { color };
            if o.background == next {
                return None;
            }
            o.background = next;
            settings.sanitize();
            true
        }
        SettingsMsg::SetOverlaySkin { target, skin_id } => match &target {
            crate::windows::OverlayId::Lyrics => {
                if settings.overlays.lyrics.skin.as_deref() == Some(skin_id.as_str()) {
                    return None;
                }
                let before = settings.overlays.lyrics.skin.clone();
                settings.overlays.lyrics.skin = Some(skin_id);
                settings.sanitize();
                if settings.overlays.lyrics.skin == before {
                    false
                } else {
                    sections.insert(SettingsSections::LYRICS_SKIN);
                    true
                }
            }
            crate::windows::OverlayId::Custom(cid) => {
                let Some(cfg) = settings.overlays.custom.iter_mut().find(|c| c.id == *cid) else {
                    return None;
                };
                if cfg.overlay.skin.as_deref() == Some(skin_id.as_str()) {
                    return None;
                }
                cfg.overlay.skin = Some(skin_id);
                settings.sanitize();
                sections.insert(SettingsSections::CUSTOM_OVERLAY_STRUCTURE);
                true
            }
            _ => {
                if settings.skin.id == skin_id {
                    return None;
                }
                let prev_profile = settings.skin.personalizations.get(&skin_id).cloned();
                settings.skin.id = skin_id;
                settings.sanitize();
                let next_profile = settings
                    .skin
                    .personalizations
                    .get(&settings.skin.id)
                    .cloned();
                sections.insert(SettingsSections::SKIN);
                if prev_profile != next_profile {
                    sections.insert(SettingsSections::SKIN_PROFILE | SettingsSections::SKIN_LOOK);
                }
                true
            }
        },
        SettingsMsg::SetOverlaySkinOverride { target, skin } => match &target {
            crate::windows::OverlayId::Lyrics => {
                let before = settings.overlays.lyrics.skin.clone();
                settings.overlays.lyrics.skin = skin;
                settings.sanitize();
                if settings.overlays.lyrics.skin == before {
                    false
                } else {
                    sections.insert(SettingsSections::LYRICS_SKIN);
                    true
                }
            }
            crate::windows::OverlayId::Custom(cid) => {
                let Some(cfg) = settings.overlays.custom.iter_mut().find(|c| c.id == *cid) else {
                    return None;
                };
                if cfg.overlay.skin == skin {
                    return None;
                }
                cfg.overlay.skin = skin;
                settings.sanitize();
                sections.insert(SettingsSections::CUSTOM_OVERLAY_STRUCTURE);
                true
            }
            _ => false,
        },
        SettingsMsg::SetOverlayTemplate { target, template } => match &target {
            crate::windows::OverlayId::Lyrics => {
                let before = settings.overlays.lyrics.template.clone();
                if settings.overlays.lyrics.template != template {
                    settings.overlays.lyrics.template = template;
                    settings.overlays.lyrics.template_params.clear();
                }
                settings.sanitize();
                if settings.overlays.lyrics.template == before {
                    false
                } else {
                    sections.insert(SettingsSections::LYRICS_SKIN);
                    true
                }
            }
            crate::windows::OverlayId::Custom(cid) => {
                let Some(template) = template else {
                    return None;
                };
                let Some(cfg) = settings.overlays.custom.iter_mut().find(|c| c.id == *cid) else {
                    return None;
                };
                if cfg.template == template {
                    return None;
                }
                cfg.template = template;
                cfg.overlay.template_params.clear();
                settings.sanitize();
                sections.insert(SettingsSections::CUSTOM_OVERLAY_STRUCTURE);
                true
            }
            _ => false,
        },
        SettingsMsg::SetOverlayTemplateParams { target, params } => {
            let Some(o) = target.window_config_mut(settings) else {
                return None;
            };
            if o.template_params == params {
                return None;
            }
            o.template_params = params;
            settings.sanitize();
            if matches!(target, crate::windows::OverlayId::Custom(_)) {
                sections.insert(SettingsSections::CUSTOM_OVERLAY_STRUCTURE);
            }
            true
        }
        SettingsMsg::SetOverlaySize { target, size } => {
            let before = target.saved_size(settings);
            let Some(o) = target.window_config_mut(settings) else {
                return None;
            };
            if o.size == size {
                return None;
            }
            o.size = size;
            settings.sanitize();
            if target.saved_size(settings) == before {
                false
            } else {
                if matches!(target, crate::windows::OverlayId::Custom(_)) {
                    sections.insert(SettingsSections::CUSTOM_OVERLAY_GEOMETRY);
                }
                true
            }
        }
        SettingsMsg::ClearFloatingOverlaySizes => {
            let before = [
                settings.overlays.display.size,
                settings.overlays.history.size,
                settings.overlays.danmaku.size,
                settings.overlays.lyrics.size,
            ];
            settings.overlays.display.window.size = None;
            settings.overlays.history.window.size = None;
            settings.overlays.danmaku.window.size = None;
            settings.overlays.lyrics.window.size = None;
            settings.sanitize();
            let after = [
                settings.overlays.display.size,
                settings.overlays.history.size,
                settings.overlays.danmaku.size,
                settings.overlays.lyrics.size,
            ];
            before != after
        }
        SettingsMsg::SetInputVisible(visible) => {
            let before = settings.overlays.input.visible;
            settings.overlays.input.visible = visible;
            settings.sanitize();
            settings.overlays.input.visible != before
        }
        SettingsMsg::SetInputAlwaysOnTop(on_top) => {
            let before = settings.overlays.input.always_on_top;
            settings.overlays.input.always_on_top = on_top;
            settings.sanitize();
            settings.overlays.input.always_on_top != before
        }
        SettingsMsg::ToggleInputAlwaysOnTop => {
            settings.overlays.input.always_on_top = !settings.overlays.input.always_on_top;
            settings.sanitize();
            true
        }
        SettingsMsg::SetDanmakuSeparateAndVisible(visible) => {
            let prev_sep = settings.history.chat.separate;
            let prev_vis = settings.overlays.danmaku.visible;
            settings.history.chat.separate = visible;
            settings.overlays.danmaku.visible = visible;
            settings.sanitize();
            if settings.history.chat.separate != prev_sep {
                sections.insert(SettingsSections::OUTPUT | SettingsSections::CORE_CONFIG);
            }
            settings.history.chat.separate != prev_sep
                || settings.overlays.danmaku.visible != prev_vis
        }
        SettingsMsg::AddCustomOverlay { template } => {
            let before_len = settings.overlays.custom.len();
            if settings.overlays.add_custom(&template).is_none() {
                return None;
            }
            settings.sanitize();
            if settings.overlays.custom.len() == before_len {
                false
            } else {
                sections.insert(
                    SettingsSections::CUSTOM_OVERLAY_STRUCTURE
                        | SettingsSections::OUTPUT
                        | SettingsSections::OBS,
                );
                true
            }
        }
        SettingsMsg::RemoveCustomOverlay(cid) => {
            let before_len = settings.overlays.custom.len();
            settings.overlays.custom.retain(|c| c.id != cid);
            settings.output.custom.remove(&cid);
            settings.sanitize();
            if settings.overlays.custom.len() == before_len {
                false
            } else {
                sections.insert(
                    SettingsSections::CUSTOM_OVERLAY_STRUCTURE
                        | SettingsSections::OUTPUT
                        | SettingsSections::OBS,
                );
                true
            }
        }
        SettingsMsg::SetOutputEnabled { target, enabled } => {
            let Some(o) = target.output_mut(settings) else {
                return None;
            };
            if o.enabled == enabled {
                return None;
            }
            o.enabled = enabled;
            settings.sanitize();
            sections.insert(SettingsSections::OUTPUT);
            true
        }
        SettingsMsg::SetOutputStraightAlpha {
            target,
            straight_alpha,
        } => {
            let Some(o) = target.output_mut(settings) else {
                return None;
            };
            if o.straight_alpha == straight_alpha {
                return None;
            }
            o.straight_alpha = straight_alpha;
            settings.sanitize();
            sections.insert(SettingsSections::OUTPUT);
            true
        }
        SettingsMsg::SetOutputSize { target, size } => {
            let Some(o) = target.output_mut(settings) else {
                return None;
            };
            let before = o.size;
            o.size = size;
            settings.sanitize();
            let after = target.output(settings).and_then(|o| o.size);
            if after == before {
                false
            } else {
                sections.insert(SettingsSections::OUTPUT);
                true
            }
        }
        SettingsMsg::AdjustOutputSizeSide {
            target,
            axis,
            value,
        } => {
            let before = target.output(settings)?.size;
            let mut size = before.unwrap_or([1280, 720]);
            let shown = size;
            if let Some(side) = size.get_mut(axis) {
                let next = value.round();
                if next.is_finite() && next >= 0.0 {
                    *side = next as u32;
                }
            }
            let fitted = nanatype_settings::fit_output_size(f64::from(size[0]), f64::from(size[1]))
                .unwrap_or(shown);
            if let Some(o) = target.output_mut(settings) {
                o.size = Some(fitted);
            }
            settings.sanitize();
            let after = target.output(settings).and_then(|o| o.size);
            if after == before {
                false
            } else {
                sections.insert(SettingsSections::OUTPUT);
                true
            }
        }
        SettingsMsg::SetOutputObsSource { target, source } => {
            let Some(o) = target.output_mut(settings) else {
                return None;
            };
            if o.obs_source == source {
                return None;
            }
            o.obs_source = source;
            settings.sanitize();
            sections.insert(SettingsSections::OUTPUT | SettingsSections::OBS);
            true
        }
        SettingsMsg::SetObsEnabled(enabled) => {
            let before = settings.output.obs.enabled;
            settings.output.obs.enabled = enabled;
            settings.sanitize();
            if settings.output.obs.enabled == before {
                false
            } else {
                sections.insert(SettingsSections::OUTPUT | SettingsSections::OBS);
                true
            }
        }
        SettingsMsg::SetObsHost(host) => {
            let before = settings.output.obs.host.clone();
            settings.output.obs.host = host;
            settings.sanitize();
            if settings.output.obs.host == before {
                false
            } else {
                sections.insert(SettingsSections::OUTPUT | SettingsSections::OBS);
                true
            }
        }
        SettingsMsg::SetObsPort(port) => {
            let before = settings.output.obs.port;
            settings.output.obs.port = port;
            settings.sanitize();
            if settings.output.obs.port == before {
                false
            } else {
                sections.insert(SettingsSections::OUTPUT | SettingsSections::OBS);
                true
            }
        }
        SettingsMsg::SetObsCaptions(captions) => {
            let before = settings.output.obs.captions;
            settings.output.obs.captions = captions;
            settings.sanitize();
            if settings.output.obs.captions == before {
                false
            } else {
                sections.insert(SettingsSections::OUTPUT | SettingsSections::OBS);
                true
            }
        }
        SettingsMsg::AddObsSceneProfile { scene, profile } => {
            if settings.output.obs.scene_profiles.len() >= nanatype_settings::MAX_SCENE_PROFILES {
                return None;
            }
            let before = settings.output.obs.scene_profiles.clone();
            settings
                .output
                .obs
                .scene_profiles
                .push(nanatype_settings::SceneProfile { scene, profile });
            settings.sanitize();
            if settings.output.obs.scene_profiles == before {
                false
            } else {
                sections.insert(SettingsSections::OUTPUT | SettingsSections::OBS);
                true
            }
        }
        SettingsMsg::SetObsSceneProfileScene { index, scene } => {
            let before = settings.output.obs.scene_profiles.clone();
            if let Some(r) = settings.output.obs.scene_profiles.get_mut(index) {
                r.scene = scene;
            }
            settings.sanitize();
            if settings.output.obs.scene_profiles == before {
                false
            } else {
                sections.insert(SettingsSections::OUTPUT | SettingsSections::OBS);
                true
            }
        }
        SettingsMsg::SetObsSceneProfileProfile { index, profile } => {
            let before = settings.output.obs.scene_profiles.clone();
            if let Some(r) = settings.output.obs.scene_profiles.get_mut(index) {
                r.profile = profile;
            }
            settings.sanitize();
            if settings.output.obs.scene_profiles == before {
                false
            } else {
                sections.insert(SettingsSections::OUTPUT | SettingsSections::OBS);
                true
            }
        }
        SettingsMsg::RemoveObsSceneProfile(index) => {
            if index >= settings.output.obs.scene_profiles.len() {
                return None;
            }
            settings.output.obs.scene_profiles.remove(index);
            settings.sanitize();
            sections.insert(SettingsSections::OUTPUT | SettingsSections::OBS);
            true
        }
        SettingsMsg::SetPerformanceGpuAdapter(adapter) => {
            let before = settings.performance.gpu_adapter.clone();
            settings.performance.gpu_adapter = adapter;
            settings.sanitize();
            if settings.performance.gpu_adapter == before {
                false
            } else {
                sections.insert(SettingsSections::PERFORMANCE);
                true
            }
        }
        SettingsMsg::SetPerformanceGpuHigh(high) => {
            let before = settings.performance.gpu_high;
            settings.performance.gpu_high = high;
            settings.sanitize();
            if settings.performance.gpu_high == before {
                false
            } else {
                sections.insert(SettingsSections::PERFORMANCE);
                true
            }
        }
        SettingsMsg::SetPerformanceCpuHigh(high) => {
            let before = settings.performance.cpu_high;
            settings.performance.cpu_high = high;
            settings.sanitize();
            if settings.performance.cpu_high == before {
                false
            } else {
                sections.insert(SettingsSections::PERFORMANCE);
                true
            }
        }
        SettingsMsg::SetPerformanceCpuPerformanceCores(pcores) => {
            let before = settings.performance.cpu_performance_cores;
            settings.performance.cpu_performance_cores = pcores;
            settings.sanitize();
            if settings.performance.cpu_performance_cores == before {
                false
            } else {
                sections.insert(SettingsSections::PERFORMANCE);
                true
            }
        }
        SettingsMsg::SetSkin(id) => {
            let before = settings.skin.id.clone();
            let prev_profile = settings.skin.personalizations.get(&id).cloned();
            settings.skin.id = id;
            settings.sanitize();
            if settings.skin.id == before {
                false
            } else {
                sections.insert(SettingsSections::SKIN);
                if settings.skin.personalizations.get(&settings.skin.id) != prev_profile.as_ref() {
                    sections.insert(SettingsSections::SKIN_PROFILE | SettingsSections::SKIN_LOOK);
                }
                true
            }
        }
        SettingsMsg::SetSkinSingleLine(single_line) => {
            let before = settings.skin.single_line;
            settings.skin.single_line = single_line;
            settings.sanitize();
            if settings.skin.single_line == before {
                false
            } else {
                sections.insert(SettingsSections::SKIN_LOOK);
                true
            }
        }
        SettingsMsg::SetSkinOverrideNameColor(color) => {
            let before = settings.skin.overrides.name_color;
            settings.skin.overrides.name_color = color;
            settings.sanitize();
            if settings.skin.overrides.name_color == before {
                false
            } else {
                sections.insert(SettingsSections::SKIN_LOOK);
                true
            }
        }
        SettingsMsg::SetSkinOverrideBoxColor(color) => {
            let before = settings.skin.overrides.box_color;
            settings.skin.overrides.box_color = color;
            settings.sanitize();
            if settings.skin.overrides.box_color == before {
                false
            } else {
                sections.insert(SettingsSections::SKIN_LOOK);
                true
            }
        }
        SettingsMsg::SetSkinOverrideAccent(color) => {
            let before = settings.skin.overrides.accent;
            settings.skin.overrides.accent = color;
            settings.sanitize();
            if settings.skin.overrides.accent == before {
                false
            } else {
                sections.insert(SettingsSections::SKIN_LOOK);
                true
            }
        }
        SettingsMsg::SetSkinOverrideOverflow(overflow) => {
            let before = settings.skin.overrides.overflow;
            settings.skin.overrides.overflow = overflow;
            settings.sanitize();
            if settings.skin.overrides.overflow == before {
                false
            } else {
                sections.insert(SettingsSections::SKIN_LOOK);
                true
            }
        }
        SettingsMsg::SetSkinOverrideOverflowAutoMs(ms) => {
            let before = settings.skin.overrides.overflow_auto_ms;
            settings.skin.overrides.overflow_auto_ms = ms;
            settings.sanitize();
            if settings.skin.overrides.overflow_auto_ms == before {
                false
            } else {
                sections.insert(SettingsSections::SKIN_LOOK);
                true
            }
        }
        SettingsMsg::ResetSkinOverrides => {
            let before = settings.skin.overrides.clone();
            settings.skin.overrides = Default::default();
            settings.sanitize();
            if settings.skin.overrides == before {
                false
            } else {
                sections.insert(SettingsSections::SKIN_LOOK);
                true
            }
        }
        SettingsMsg::SetSkinAdvancedEffects(enabled) => {
            let before = settings.skin.advanced_effects;
            settings.skin.advanced_effects = enabled;
            settings.sanitize();
            if settings.skin.advanced_effects == before {
                false
            } else {
                if !before && settings.skin.advanced_effects {
                    sections.insert(SettingsSections::EFFECTS_RETRY);
                }
                sections.insert(SettingsSections::CORE_CONFIG);
                true
            }
        }
        SettingsMsg::SetSkinMotion(motion) => {
            let before = settings.skin.motion;
            settings.skin.motion = motion;
            settings.sanitize();
            settings.skin.motion != before
        }
        SettingsMsg::SetSkinFrameRate(fps) => {
            let before = settings.skin.frame_rate;
            if nanatype_settings::SKIN_FRAME_RATES.contains(&fps) {
                settings.skin.frame_rate = fps;
            }
            settings.sanitize();
            settings.skin.frame_rate != before
        }
        SettingsMsg::SetSkinHotReload(hot_reload) => {
            let before = settings.skin.hot_reload;
            settings.skin.hot_reload = hot_reload;
            settings.sanitize();
            if settings.skin.hot_reload == before {
                false
            } else {
                sections.insert(SettingsSections::SKIN_WATCH);
                true
            }
        }
        SettingsMsg::SetPlaybackTyping(typing) => {
            let before = settings.playback.typing;
            settings.playback.typing = typing;
            settings.sanitize();
            if settings.playback.typing == before {
                false
            } else {
                sections.insert(SettingsSections::CORE_CONFIG);
                true
            }
        }
        SettingsMsg::SetPlaybackSpeedScale(scale) => {
            let before = settings.playback.speed_scale;
            settings.playback.speed_scale = scale;
            settings.sanitize();
            if settings.playback.speed_scale == before {
                false
            } else {
                sections.insert(SettingsSections::CORE_CONFIG);
                true
            }
        }
        SettingsMsg::SetPlaybackPunctuationPauses(pauses) => {
            let before = settings.playback.punctuation_pauses;
            settings.playback.punctuation_pauses = pauses;
            settings.sanitize();
            if settings.playback.punctuation_pauses == before {
                false
            } else {
                sections.insert(SettingsSections::CORE_CONFIG);
                true
            }
        }
        SettingsMsg::SetPlaybackEntrance(entrance) => {
            let before = settings.playback.entrance;
            settings.playback.entrance = entrance;
            settings.sanitize();
            if settings.playback.entrance == before {
                false
            } else {
                sections.insert(SettingsSections::CORE_CONFIG);
                true
            }
        }
        SettingsMsg::SetPlaybackAfterKind(kind) => {
            let before = settings.playback.after.clone();
            let delay = match settings.playback.after {
                AfterLine::Fade { delay_ms, .. } | AfterLine::Clear { delay_ms } => delay_ms,
                AfterLine::Hold => 3000,
            };
            settings.playback.after = match kind {
                PlaybackAfterKind::Hold => AfterLine::Hold,
                PlaybackAfterKind::Fade => AfterLine::Fade {
                    delay_ms: delay,
                    per_unit_ms: 40,
                },
                PlaybackAfterKind::Clear => AfterLine::Clear { delay_ms: delay },
            };
            settings.sanitize();
            if settings.playback.after == before {
                false
            } else {
                sections.insert(SettingsSections::CORE_CONFIG);
                true
            }
        }
        SettingsMsg::SetPlaybackAfterDelayMs(ms) => {
            let before = settings.playback.after.clone();
            match &mut settings.playback.after {
                AfterLine::Fade { delay_ms, .. } | AfterLine::Clear { delay_ms } => *delay_ms = ms,
                AfterLine::Hold => {}
            }
            settings.sanitize();
            if settings.playback.after == before {
                false
            } else {
                sections.insert(SettingsSections::CORE_CONFIG);
                true
            }
        }
        SettingsMsg::SetPlaybackAutoAdvanceMs(ms) => {
            let before = settings.playback.auto_advance_ms;
            settings.playback.auto_advance_ms = ms;
            settings.sanitize();
            if settings.playback.auto_advance_ms == before {
                false
            } else {
                sections.insert(SettingsSections::CORE_CONFIG);
                true
            }
        }
        SettingsMsg::SetPlaybackQueue(queue) => {
            let before = settings.playback.queue;
            settings.playback.queue = queue;
            settings.sanitize();
            if settings.playback.queue == before {
                false
            } else {
                sections.insert(SettingsSections::CORE_CONFIG);
                true
            }
        }
        SettingsMsg::SetPlaybackReducedMotion(reduced) => {
            let before = settings.playback.reduced_motion;
            settings.playback.reduced_motion = reduced;
            settings.sanitize();
            if settings.playback.reduced_motion == before {
                false
            } else {
                sections.insert(SettingsSections::REDUCED_MOTION | SettingsSections::CORE_CONFIG);
                true
            }
        }
        SettingsMsg::SetPlaybackMirrorStaggerMs(ms) => {
            let before = settings.playback.mirror_stagger_ms;
            settings.playback.mirror_stagger_ms = ms;
            settings.sanitize();
            if settings.playback.mirror_stagger_ms == before {
                false
            } else {
                sections.insert(SettingsSections::CORE_CONFIG);
                true
            }
        }
        SettingsMsg::SetSoundMaster(master) => {
            let before = settings.sound.master;
            settings.sound.master = master;
            settings.sanitize();
            if settings.sound.master == before {
                false
            } else {
                sections.insert(SettingsSections::SOUND_LEVELS);
                true
            }
        }
        SettingsMsg::SetSoundDevice(device) => {
            let before = settings.sound.device.clone();
            settings.sound.device = device;
            settings.sanitize();
            if settings.sound.device == before {
                false
            } else {
                sections.insert(SettingsSections::SOUND_DEVICE);
                true
            }
        }
        SettingsMsg::SetSoundPack(pack) => {
            let before = settings.sound.pack.clone();
            settings.sound.pack = pack;
            settings.sanitize();
            if settings.sound.pack == before {
                false
            } else {
                sections.insert(SettingsSections::SOUND_PACK);
                true
            }
        }
        SettingsMsg::SetSoundEffectsVolume(vol) => {
            let before = settings.sound.effects_volume;
            settings.sound.effects_volume = vol;
            settings.sanitize();
            if settings.sound.effects_volume == before {
                false
            } else {
                sections.insert(SettingsSections::SOUND_LEVELS);
                true
            }
        }
        SettingsMsg::SetSoundTyping(typing) => {
            let before = settings.sound.typing;
            settings.sound.typing = typing;
            settings.sanitize();
            if settings.sound.typing == before {
                false
            } else {
                sections.insert(SettingsSections::CORE_CONFIG);
                true
            }
        }
        SettingsMsg::SetSoundTypingVolume(vol) => {
            let before = settings.sound.typing_volume;
            settings.sound.typing_volume = vol;
            settings.sanitize();
            if settings.sound.typing_volume == before {
                false
            } else {
                sections.insert(SettingsSections::SOUND_LEVELS);
                true
            }
        }
        SettingsMsg::SetSoundKeystroke(keystroke) => {
            let before = settings.sound.keystroke;
            settings.sound.keystroke = keystroke;
            settings.sanitize();
            settings.sound.keystroke != before
        }
        SettingsMsg::SetSoundKeystrokeVolume(vol) => {
            let before = settings.sound.keystroke_volume;
            settings.sound.keystroke_volume = vol;
            settings.sanitize();
            if settings.sound.keystroke_volume == before {
                false
            } else {
                sections.insert(SettingsSections::SOUND_LEVELS);
                true
            }
        }
        SettingsMsg::SetSoundPreventOverlap(prevent) => {
            let before = settings.sound.prevent_overlap;
            settings.sound.prevent_overlap = prevent;
            settings.sanitize();
            if settings.sound.prevent_overlap == before {
                false
            } else {
                sections.insert(SettingsSections::SOUND_LEVELS);
                true
            }
        }
        SettingsMsg::SetStickerScale(scale) => {
            let before = settings.assets.sticker_scale;
            settings.assets.sticker_scale = scale;
            settings.sanitize();
            settings.assets.sticker_scale != before
        }
        SettingsMsg::AddStickerFolders(paths) => {
            let before = settings.assets.sticker_dirs.clone();
            crate::stickers::add_folders(&mut settings.assets.sticker_dirs, &paths);
            settings.sanitize();
            if settings.assets.sticker_dirs == before {
                false
            } else {
                sections.insert(SettingsSections::ASSETS);
                true
            }
        }
        SettingsMsg::AddQuickPhrase => {
            let before = settings.assets.phrases.clone();
            settings
                .assets
                .phrases
                .push(nanatype_settings::QuickPhrase {
                    label: String::new(),
                    markup: String::new(),
                    send: false,
                    hotkey: None,
                });
            settings.sanitize();
            if settings.assets.phrases == before {
                false
            } else {
                sections.insert(SettingsSections::HOTKEYS);
                true
            }
        }
        SettingsMsg::RemoveQuickPhrase(index) => {
            if index >= settings.assets.phrases.len() {
                return None;
            }
            settings.assets.phrases.remove(index);
            settings.sanitize();
            sections.insert(SettingsSections::HOTKEYS);
            true
        }
        SettingsMsg::SetQuickPhraseLabel { index, label } => {
            let before = settings.assets.phrases.clone();
            if let Some(p) = settings.assets.phrases.get_mut(index) {
                p.label = label;
            }
            settings.sanitize();
            if settings.assets.phrases == before {
                false
            } else {
                sections.insert(SettingsSections::HOTKEYS);
                true
            }
        }
        SettingsMsg::SetQuickPhraseMarkup { index, markup } => {
            let before = settings.assets.phrases.clone();
            if let Some(p) = settings.assets.phrases.get_mut(index) {
                p.markup = markup;
            }
            settings.sanitize();
            if settings.assets.phrases == before {
                false
            } else {
                sections.insert(SettingsSections::HOTKEYS);
                true
            }
        }
        SettingsMsg::SetQuickPhraseSend { index, send } => {
            let before = settings.assets.phrases.clone();
            if let Some(p) = settings.assets.phrases.get_mut(index) {
                p.send = send;
            }
            settings.sanitize();
            if settings.assets.phrases == before {
                false
            } else {
                sections.insert(SettingsSections::HOTKEYS);
                true
            }
        }
        SettingsMsg::SetTelegramProxy(proxy) => {
            let before = settings.assets.telegram.proxy.clone();
            settings.assets.telegram.proxy = proxy;
            settings.sanitize();
            settings.assets.telegram.proxy != before
        }
        SettingsMsg::SetTextMatchAlert(alert) => {
            let before = settings.text_match.alert;
            settings.text_match.alert = alert;
            settings.sanitize();
            settings.text_match.alert != before
        }
        SettingsMsg::SetTextMatchSkipSymbols(skip) => {
            let before = settings.text_match.skip_symbols;
            settings.text_match.skip_symbols = skip;
            settings.sanitize();
            settings.text_match.skip_symbols != before
        }
        SettingsMsg::AddAlertWords(text) => {
            let before = settings.text_match.alert_words.clone();
            settings
                .text_match
                .add_words(crate::ui::settings::controls::split_terms(&text));
            settings.sanitize();
            settings.text_match.alert_words != before
        }
        SettingsMsg::RemoveAlertWord(word) => {
            let before = settings.text_match.alert_words.clone();
            settings.text_match.alert_words.retain(|w| w != &word);
            settings.sanitize();
            settings.text_match.alert_words != before
        }
        SettingsMsg::ClearAlertWords => {
            let before = settings.text_match.alert_words.clone();
            settings.text_match.alert_words.clear();
            settings.sanitize();
            settings.text_match.alert_words != before
        }
        SettingsMsg::ClearHotkey(action) => {
            let before_hotkeys = settings.hotkeys.clone();
            let before_chars = settings.general.characters.clone();
            let before_phrases = settings.assets.phrases.clone();
            action.set(settings, None);
            settings.sanitize();
            let changed = before_hotkeys != settings.hotkeys
                || before_chars != settings.general.characters
                || before_phrases != settings.assets.phrases;
            if !changed {
                false
            } else {
                sections.insert(SettingsSections::HOTKEYS);
                if before_chars != settings.general.characters {
                    sections.insert(SettingsSections::CORE_CONFIG);
                }
                true
            }
        }
        SettingsMsg::ResetHotkey(action) => {
            let before_hotkeys = settings.hotkeys.clone();
            let before_chars = settings.general.characters.clone();
            let before_phrases = settings.assets.phrases.clone();
            let default = action.default_binding();
            action.bind(settings, default);
            settings.sanitize();
            let changed = before_hotkeys != settings.hotkeys
                || before_chars != settings.general.characters
                || before_phrases != settings.assets.phrases;
            if !changed {
                false
            } else {
                sections.insert(SettingsSections::HOTKEYS);
                if before_chars != settings.general.characters {
                    sections.insert(SettingsSections::CORE_CONFIG);
                }
                true
            }
        }
        SettingsMsg::SetHistoryDirection(dir) => {
            let before = settings.history.direction;
            settings.history.direction = dir;
            settings.sanitize();
            settings.history.direction != before
        }
        SettingsMsg::SetHistoryVisibleItems(count) => {
            let before = settings.history.visible_items;
            settings.history.visible_items = count;
            settings.sanitize();
            settings.history.visible_items != before
        }
        SettingsMsg::SetHistoryMaxItems(count) => {
            let before = settings.history.max_items;
            settings.history.max_items = count;
            settings.sanitize();
            if settings.history.max_items == before {
                false
            } else {
                sections.insert(SettingsSections::CORE_CONFIG);
                true
            }
        }
        SettingsMsg::SetHistoryFadeAfterS(secs) => {
            let before = settings.history.fade_after_s;
            settings.history.fade_after_s = secs;
            settings.sanitize();
            settings.history.fade_after_s != before
        }
        SettingsMsg::ToggleHistoryAvatar => {
            settings.history.show_avatar = !settings.history.show_avatar;
            settings.sanitize();
            true
        }
        SettingsMsg::ToggleHistoryName => {
            settings.history.show_name = !settings.history.show_name;
            settings.sanitize();
            true
        }
        SettingsMsg::ToggleHistoryTime => {
            settings.history.show_time = !settings.history.show_time;
            settings.sanitize();
            true
        }
        SettingsMsg::SetHistoryAvatar(show) => {
            let before = settings.history.show_avatar;
            settings.history.show_avatar = show;
            settings.sanitize();
            settings.history.show_avatar != before
        }
        SettingsMsg::SetHistoryName(show) => {
            let before = settings.history.show_name;
            settings.history.show_name = show;
            settings.sanitize();
            settings.history.show_name != before
        }
        SettingsMsg::SetHistoryTime(show) => {
            let before = settings.history.show_time;
            settings.history.show_time = show;
            settings.sanitize();
            settings.history.show_time != before
        }
        SettingsMsg::SetHistoryChatSeparate(separate) => {
            let before = settings.history.chat.separate;
            settings.history.chat.separate = separate;
            settings.sanitize();
            if settings.history.chat.separate == before {
                false
            } else {
                sections.insert(SettingsSections::OUTPUT | SettingsSections::CORE_CONFIG);
                true
            }
        }
        SettingsMsg::SetChatFilterField {
            target,
            field,
            enabled,
        } => {
            let f = match target {
                ChatFilterTarget::History => &mut settings.history.chat.filter,
                ChatFilterTarget::Panel => &mut settings.integrations.chat.panel,
            };
            let slot = match field {
                ChatFilterField::Text => &mut f.text,
                ChatFilterField::SuperChat => &mut f.super_chat,
                ChatFilterField::Gift => &mut f.gift,
                ChatFilterField::Member => &mut f.member,
            };
            if *slot == enabled {
                false
            } else {
                *slot = enabled;
                settings.sanitize();
                if target == ChatFilterTarget::Panel {
                    sections.insert(SettingsSections::INTEGRATIONS);
                }
                true
            }
        }
        SettingsMsg::ToggleChatPanelFilterField(field) => {
            let f = &mut settings.integrations.chat.panel;
            let slot = match field {
                ChatFilterField::Text => &mut f.text,
                ChatFilterField::SuperChat => &mut f.super_chat,
                ChatFilterField::Gift => &mut f.gift,
                ChatFilterField::Member => &mut f.member,
            };
            *slot = !*slot;
            settings.sanitize();
            sections.insert(SettingsSections::INTEGRATIONS);
            true
        }
        SettingsMsg::SetHistoryChatMinGiftCoin(coin) => {
            let before = settings.history.chat.filter.min_gift_coin;
            settings.history.chat.filter.min_gift_coin = coin;
            settings.sanitize();
            settings.history.chat.filter.min_gift_coin != before
        }
        SettingsMsg::SetHistoryShowQuote(show) => {
            let before = settings.history.show_quote;
            settings.history.show_quote = show;
            settings.sanitize();
            settings.history.show_quote != before
        }
        SettingsMsg::SetHistoryArchiveEnabled(enabled) => {
            let before = settings.history.archive.enabled;
            settings.history.archive.enabled = enabled;
            settings.sanitize();
            settings.history.archive.enabled != before
        }
        SettingsMsg::SetHistorySync(sync) => {
            let before = settings.history.sync;
            settings.history.sync = sync;
            settings.sanitize();
            if settings.history.sync == before {
                false
            } else {
                sections.insert(SettingsSections::CORE_CONFIG);
                true
            }
        }
        SettingsMsg::SetHistoryHideLatest(hide) => {
            let before = settings.history.hide_latest;
            settings.history.hide_latest = hide;
            settings.sanitize();
            settings.history.hide_latest != before
        }
        SettingsMsg::SetHistoryArchiveChat(chat) => {
            let before = settings.history.archive.chat;
            settings.history.archive.chat = chat;
            settings.sanitize();
            settings.history.archive.chat != before
        }
        SettingsMsg::SetHistoryArchiveKeepDays(days) => {
            let before = settings.history.archive.keep_days;
            settings.history.archive.keep_days = days;
            settings.sanitize();
            settings.history.archive.keep_days != before
        }
        SettingsMsg::SetChatPanelStyle(style) => {
            let before = settings.integrations.chat.panel_style;
            settings.integrations.chat.panel_style = style;
            settings.sanitize();
            if settings.integrations.chat.panel_style == before {
                false
            } else {
                sections.insert(SettingsSections::INTEGRATIONS);
                true
            }
        }
        SettingsMsg::SetChatQuoteOnDisplay(quote) => {
            let before = settings.integrations.chat.quote_on_display;
            settings.integrations.chat.quote_on_display = quote;
            settings.sanitize();
            if settings.integrations.chat.quote_on_display == before {
                false
            } else {
                sections.insert(SettingsSections::INTEGRATIONS);
                true
            }
        }
        SettingsMsg::SetVoteTitle(title) => {
            let before = settings.interaction.vote_title.clone();
            settings.interaction.vote_title = title;
            settings.sanitize();
            if settings.interaction.vote_title == before {
                false
            } else {
                sections.insert(SettingsSections::INTERACTION);
                true
            }
        }
        SettingsMsg::SetVoteOptions(options) => {
            let before = settings.interaction.vote_options.clone();
            settings.interaction.vote_options = options;
            settings.sanitize();
            if settings.interaction.vote_options == before {
                false
            } else {
                sections.insert(SettingsSections::INTERACTION);
                true
            }
        }
        SettingsMsg::SetVoteSecs(secs) => {
            let before = settings.interaction.vote_secs;
            settings.interaction.vote_secs = secs;
            settings.sanitize();
            if settings.interaction.vote_secs == before {
                false
            } else {
                sections.insert(SettingsSections::INTERACTION);
                true
            }
        }
        SettingsMsg::SetSongsEnabled(enabled) => {
            let before = settings.interaction.songs_enabled;
            settings.interaction.songs_enabled = enabled;
            settings.sanitize();
            if settings.interaction.songs_enabled == before {
                false
            } else {
                sections.insert(SettingsSections::INTERACTION);
                true
            }
        }
        SettingsMsg::SetSongKeyword(keyword) => {
            let before = settings.interaction.song_keyword.clone();
            settings.interaction.song_keyword = keyword;
            settings.sanitize();
            if settings.interaction.song_keyword == before {
                false
            } else {
                sections.insert(SettingsSections::INTERACTION);
                true
            }
        }
        SettingsMsg::SetSongPerUser(count) => {
            let before = settings.interaction.song_per_user;
            settings.interaction.song_per_user = count;
            settings.sanitize();
            if settings.interaction.song_per_user == before {
                false
            } else {
                sections.insert(SettingsSections::INTERACTION);
                true
            }
        }
        SettingsMsg::SetSongCap(cap) => {
            let before = settings.interaction.song_cap;
            settings.interaction.song_cap = cap;
            settings.sanitize();
            if settings.interaction.song_cap == before {
                false
            } else {
                sections.insert(SettingsSections::INTERACTION);
                true
            }
        }
        SettingsMsg::SetSongCancelKeyword(keyword) => {
            let before = settings.interaction.song_cancel_keyword.clone();
            settings.interaction.song_cancel_keyword = keyword;
            settings.sanitize();
            if settings.interaction.song_cancel_keyword == before {
                false
            } else {
                sections.insert(SettingsSections::INTERACTION);
                true
            }
        }
        SettingsMsg::SetCounterLabel(label) => {
            let before = settings.interaction.counter_label.clone();
            settings.interaction.counter_label = label;
            settings.sanitize();
            if settings.interaction.counter_label == before {
                false
            } else {
                sections.insert(SettingsSections::INTERACTION);
                true
            }
        }
        SettingsMsg::SetCounterValue(value) => {
            let before = settings.interaction.counter_value;
            settings.interaction.counter_value = value;
            settings.sanitize();
            if settings.interaction.counter_value == before {
                false
            } else {
                sections.insert(SettingsSections::INTERACTION);
                true
            }
        }
        SettingsMsg::ResetCounter => {
            let before = settings.interaction.counter_value;
            settings.interaction.counter_value = 0;
            settings.sanitize();
            if settings.interaction.counter_value == before {
                false
            } else {
                sections.insert(SettingsSections::INTERACTION);
                true
            }
        }
        SettingsMsg::BumpCounter(delta) => {
            let before = settings.interaction.counter_value;
            settings.interaction.bump_counter(i64::from(delta));
            settings.sanitize();
            if settings.interaction.counter_value == before {
                false
            } else {
                sections.insert(SettingsSections::INTERACTION);
                true
            }
        }
        SettingsMsg::SetKeywords(keywords) => {
            let before = settings.interaction.keywords.clone();
            settings.interaction.keywords = keywords;
            settings.sanitize();
            if settings.interaction.keywords == before {
                false
            } else {
                sections.insert(SettingsSections::INTERACTION);
                true
            }
        }
        SettingsMsg::SetCountdownLabel(label) => {
            let before = settings.interaction.countdown_label.clone();
            settings.interaction.countdown_label = label;
            settings.sanitize();
            if settings.interaction.countdown_label == before {
                false
            } else {
                sections.insert(SettingsSections::INTERACTION);
                true
            }
        }
        SettingsMsg::SetCountdownSecs(secs) => {
            let before = settings.interaction.countdown_secs;
            settings.interaction.countdown_secs = secs;
            settings.sanitize();
            if settings.interaction.countdown_secs == before {
                false
            } else {
                sections.insert(SettingsSections::INTERACTION);
                true
            }
        }
        SettingsMsg::AddTodo(text) => {
            let trimmed = text.trim();
            if trimmed.is_empty()
                || settings.interaction.todos.len() >= nanatype_settings::MAX_TODOS
            {
                return None;
            }
            settings
                .interaction
                .todos
                .push(nanatype_settings::TodoItem {
                    text: trimmed.to_owned(),
                    done: false,
                });
            settings.sanitize();
            sections.insert(SettingsSections::INTERACTION);
            true
        }
        SettingsMsg::ToggleTodo(index) => {
            let Some(item) = settings.interaction.todos.get_mut(index) else {
                return None;
            };
            item.done = !item.done;
            settings.sanitize();
            sections.insert(SettingsSections::INTERACTION);
            true
        }
        SettingsMsg::RemoveTodo(index) => {
            if index >= settings.interaction.todos.len() {
                return None;
            }
            settings.interaction.todos.remove(index);
            settings.sanitize();
            sections.insert(SettingsSections::INTERACTION);
            true
        }
        SettingsMsg::ClearDoneTodos => {
            let before = settings.interaction.todos.len();
            settings.interaction.todos.retain(|t| !t.done);
            settings.sanitize();
            if settings.interaction.todos.len() == before {
                false
            } else {
                sections.insert(SettingsSections::INTERACTION);
                true
            }
        }
        SettingsMsg::SetCaptionSecs(secs) => {
            let before = settings.interaction.caption_secs;
            settings.interaction.caption_secs = secs;
            settings.sanitize();
            if settings.interaction.caption_secs == before {
                false
            } else {
                sections.insert(SettingsSections::INTERACTION);
                true
            }
        }
        SettingsMsg::SetChatSourceEnabled { source, enabled } => {
            let before = settings.integrations.clone();
            settings.integrations.set_chat_source(source, enabled);
            settings.sanitize();
            if settings.integrations == before {
                false
            } else {
                sections.insert(SettingsSections::INTEGRATIONS);
                true
            }
        }
        SettingsMsg::SetBilibiliSource(source) => {
            let before = settings.integrations.bilibili.source.clone();
            settings.integrations.bilibili.source = source;
            settings.sanitize();
            if settings.integrations.bilibili.source == before {
                false
            } else {
                sections.insert(SettingsSections::INTEGRATIONS);
                true
            }
        }
        SettingsMsg::SetCometPort(port) => {
            let before = settings.integrations.comet.port;
            settings.integrations.comet.port = port;
            settings.sanitize();
            if settings.integrations.comet.port == before {
                false
            } else {
                sections.insert(SettingsSections::INTEGRATIONS);
                true
            }
        }
        SettingsMsg::SetTwitchChannel(channel) => {
            let before = settings.integrations.clone();
            settings.integrations.twitch.enabled = false;
            settings.integrations.twitch.channel = channel;
            settings.sanitize();
            if settings.integrations == before {
                false
            } else {
                sections.insert(SettingsSections::INTEGRATIONS);
                true
            }
        }
        SettingsMsg::SetTwitchThirdPartyEmotes(enabled) => {
            let before = settings.integrations.twitch.third_party_emotes;
            settings.integrations.twitch.third_party_emotes = enabled;
            settings.sanitize();
            if settings.integrations.twitch.third_party_emotes == before {
                false
            } else {
                sections.insert(SettingsSections::INTEGRATIONS);
                true
            }
        }
        SettingsMsg::SetAvatarEnabled { sink, enabled } => {
            let avatar = match sink {
                Sink::Vts => &mut settings.integrations.vts,
                Sink::NanaLive => &mut settings.integrations.nanalive,
                _ => return None,
            };
            let before = avatar.enabled;
            avatar.enabled = enabled;
            settings.sanitize();
            let after = match sink {
                Sink::Vts => settings.integrations.vts.enabled,
                Sink::NanaLive => settings.integrations.nanalive.enabled,
                _ => return None,
            };
            if after == before {
                false
            } else {
                sections.insert(SettingsSections::INTEGRATIONS);
                true
            }
        }
        SettingsMsg::SetAvatarPort { sink, port } => {
            let avatar = match sink {
                Sink::Vts => &mut settings.integrations.vts,
                Sink::NanaLive => &mut settings.integrations.nanalive,
                _ => return None,
            };
            let before = avatar.port;
            avatar.port = port;
            settings.sanitize();
            let after = match sink {
                Sink::Vts => settings.integrations.vts.port,
                Sink::NanaLive => settings.integrations.nanalive.port,
                _ => return None,
            };
            if after == before {
                false
            } else {
                sections.insert(SettingsSections::INTEGRATIONS);
                true
            }
        }
        SettingsMsg::SetAvatarLipSync { sink, enabled } => {
            let avatar = match sink {
                Sink::Vts => &mut settings.integrations.vts,
                Sink::NanaLive => &mut settings.integrations.nanalive,
                _ => return None,
            };
            let before = avatar.lip_sync;
            avatar.lip_sync = enabled;
            settings.sanitize();
            let after = match sink {
                Sink::Vts => settings.integrations.vts.lip_sync,
                Sink::NanaLive => settings.integrations.nanalive.lip_sync,
                _ => return None,
            };
            if after == before {
                false
            } else {
                sections.insert(SettingsSections::INTEGRATIONS);
                true
            }
        }
        SettingsMsg::SetAvatarMouthParam { sink, param } => {
            let avatar = match sink {
                Sink::Vts => &mut settings.integrations.vts,
                Sink::NanaLive => &mut settings.integrations.nanalive,
                _ => return None,
            };
            let before = avatar.mouth_param.clone();
            avatar.mouth_param = param;
            settings.sanitize();
            let after = match sink {
                Sink::Vts => &settings.integrations.vts.mouth_param,
                Sink::NanaLive => &settings.integrations.nanalive.mouth_param,
                _ => return None,
            };
            if *after == before {
                false
            } else {
                sections.insert(SettingsSections::INTEGRATIONS);
                true
            }
        }
        SettingsMsg::SetAvatarMouthAmp { sink, amp } => {
            let avatar = match sink {
                Sink::Vts => &mut settings.integrations.vts,
                Sink::NanaLive => &mut settings.integrations.nanalive,
                _ => return None,
            };
            let before = avatar.mouth_amp;
            avatar.mouth_amp = amp;
            settings.sanitize();
            let after = match sink {
                Sink::Vts => settings.integrations.vts.mouth_amp,
                Sink::NanaLive => settings.integrations.nanalive.mouth_amp,
                _ => return None,
            };
            if after == before {
                false
            } else {
                sections.insert(SettingsSections::INTEGRATIONS);
                true
            }
        }
        SettingsMsg::SetAvatarResetExpressions { sink, reset } => {
            let avatar = match sink {
                Sink::Vts => &mut settings.integrations.vts,
                Sink::NanaLive => &mut settings.integrations.nanalive,
                _ => return None,
            };
            let before = avatar.reset_expressions;
            avatar.reset_expressions = reset;
            settings.sanitize();
            let after = match sink {
                Sink::Vts => settings.integrations.vts.reset_expressions,
                Sink::NanaLive => settings.integrations.nanalive.reset_expressions,
                _ => return None,
            };
            if after == before {
                false
            } else {
                sections.insert(SettingsSections::INTEGRATIONS);
                true
            }
        }
        SettingsMsg::SetAvatarExpressionMap {
            sink,
            key,
            hotkey_id,
        } => {
            let avatar = match sink {
                Sink::Vts => &mut settings.integrations.vts,
                Sink::NanaLive => &mut settings.integrations.nanalive,
                _ => return None,
            };
            let before = avatar.expressions.clone();
            if hotkey_id.is_empty() {
                avatar.expressions.remove(&key);
            } else {
                avatar.expressions.insert(key, hotkey_id);
            }
            settings.sanitize();
            let after = match sink {
                Sink::Vts => &settings.integrations.vts.expressions,
                Sink::NanaLive => &settings.integrations.nanalive.expressions,
                _ => return None,
            };
            if *after == before {
                false
            } else {
                sections.insert(SettingsSections::INTEGRATIONS);
                true
            }
        }
        SettingsMsg::SetOscEnabled(enabled) => {
            let before = settings.integrations.osc.enabled;
            settings.integrations.osc.enabled = enabled;
            settings.sanitize();
            if settings.integrations.osc.enabled == before {
                false
            } else {
                sections.insert(SettingsSections::INTEGRATIONS);
                true
            }
        }
        SettingsMsg::SetOscHost(host) => {
            let before = settings.integrations.osc.host.clone();
            settings.integrations.osc.host = host;
            settings.sanitize();
            if settings.integrations.osc.host == before {
                false
            } else {
                sections.insert(SettingsSections::INTEGRATIONS);
                true
            }
        }
        SettingsMsg::SetOscPort(port) => {
            let before = settings.integrations.osc.port;
            settings.integrations.osc.port = port;
            settings.sanitize();
            if settings.integrations.osc.port == before {
                false
            } else {
                sections.insert(SettingsSections::INTEGRATIONS);
                true
            }
        }
        SettingsMsg::SetOscPrefix(prefix) => {
            let before = settings.integrations.osc.prefix.clone();
            settings.integrations.osc.prefix = prefix;
            settings.sanitize();
            if settings.integrations.osc.prefix == before {
                false
            } else {
                sections.insert(SettingsSections::INTEGRATIONS);
                true
            }
        }
        SettingsMsg::SetWebsocketEnabled(enabled) => {
            let before = settings.integrations.websocket.enabled;
            settings.integrations.websocket.enabled = enabled;
            settings.sanitize();
            if settings.integrations.websocket.enabled == before {
                false
            } else {
                sections.insert(SettingsSections::INTEGRATIONS);
                true
            }
        }
        SettingsMsg::SetWebsocketPort(port) => {
            if port < 1024 {
                return None;
            }
            let before = settings.integrations.websocket.port;
            settings.integrations.websocket.port = port;
            settings.sanitize();
            if settings.integrations.websocket.port == before {
                false
            } else {
                sections.insert(SettingsSections::INTEGRATIONS);
                true
            }
        }
        SettingsMsg::SetSpeechMode(mode) => {
            let before = settings.speech.mode;
            settings.speech.mode = mode;
            settings.sanitize();
            if settings.speech.mode == before {
                false
            } else {
                sections.insert(SettingsSections::SPEECH);
                true
            }
        }
        SettingsMsg::SetSpeechSilenceSeconds(secs) => {
            let before = settings.speech.silence_seconds;
            settings.speech.silence_seconds = secs;
            settings.sanitize();
            if settings.speech.silence_seconds == before {
                false
            } else {
                sections.insert(SettingsSections::SPEECH);
                true
            }
        }
        SettingsMsg::SetSpeechBackend(backend) => {
            let before = settings.speech.clone();
            settings.speech.backend = backend;
            if settings.speech.backend == SpeechBackend::System
                && settings.speech.language.as_deref() == Some("auto")
            {
                settings.speech.language = None;
            }
            settings.sanitize();
            if settings.speech == before {
                false
            } else {
                sections.insert(SettingsSections::SPEECH);
                true
            }
        }
        SettingsMsg::SetSpeechPreset(preset) => {
            let before = settings.speech.preset;
            settings.speech.preset = preset;
            settings.sanitize();
            if settings.speech.preset == before {
                false
            } else {
                sections.insert(SettingsSections::SPEECH);
                true
            }
        }
        SettingsMsg::SetSpeechDownloadSource(source) => {
            let before = settings.speech.download_source;
            settings.speech.download_source = source;
            settings.sanitize();
            if settings.speech.download_source == before {
                false
            } else {
                sections.insert(SettingsSections::SPEECH);
                true
            }
        }
        SettingsMsg::SetSpeechDownloadProxy(proxy) => {
            let before = settings.speech.download_proxy.clone();
            settings.speech.download_proxy = proxy;
            settings.sanitize();
            if settings.speech.download_proxy == before {
                false
            } else {
                sections.insert(SettingsSections::SPEECH);
                true
            }
        }
        SettingsMsg::SetSpeechDevice(device) => {
            let before = settings.speech.device.clone();
            settings.speech.device = device;
            settings.sanitize();
            if settings.speech.device == before {
                false
            } else {
                sections.insert(SettingsSections::SPEECH);
                true
            }
        }
        SettingsMsg::SetSpeechLanguage(lang) => {
            let before = settings.speech.language.clone();
            settings.speech.language = lang;
            settings.sanitize();
            if settings.speech.language == before {
                false
            } else {
                sections.insert(SettingsSections::SPEECH);
                true
            }
        }
        SettingsMsg::SetSpeechStyleEnabled(enabled) => {
            let before = settings.speech.style.enabled;
            settings.speech.style.enabled = enabled;
            settings.sanitize();
            if settings.speech.style.enabled == before {
                false
            } else {
                sections.insert(SettingsSections::SPEECH);
                true
            }
        }
        SettingsMsg::SetSpeechStyleLearnFromEdits(learn) => {
            let before = settings.speech.style.learn_from_edits;
            settings.speech.style.learn_from_edits = learn;
            settings.sanitize();
            if settings.speech.style.learn_from_edits == before {
                false
            } else {
                sections.insert(SettingsSections::SPEECH);
                true
            }
        }
        SettingsMsg::SetSpeechStyleLearnFromText(learn) => {
            let before = settings.speech.style.learn_from_text;
            settings.speech.style.learn_from_text = learn;
            settings.sanitize();
            if settings.speech.style.learn_from_text == before {
                false
            } else {
                sections.insert(SettingsSections::SPEECH);
                true
            }
        }
        SettingsMsg::SetSpeechStyleMaxVocabSize(max_vocab) => {
            let before = settings.speech.style.max_vocab_size;
            settings.speech.style.max_vocab_size = max_vocab;
            settings.sanitize();
            if settings.speech.style.max_vocab_size == before {
                false
            } else {
                sections.insert(SettingsSections::SPEECH | SettingsSections::SPEECH_STYLE_LIMITS);
                true
            }
        }
        SettingsMsg::SetSpeechStyleCleanFillers(clean) => {
            let before = settings.speech.style.clean_fillers;
            settings.speech.style.clean_fillers = clean;
            settings.sanitize();
            if settings.speech.style.clean_fillers == before {
                false
            } else {
                sections.insert(SettingsSections::SPEECH);
                true
            }
        }
        SettingsMsg::SetSpeechStyleStripTrailingPeriod(strip) => {
            let before = settings.speech.style.strip_trailing_period;
            settings.speech.style.strip_trailing_period = strip;
            settings.sanitize();
            if settings.speech.style.strip_trailing_period == before {
                false
            } else {
                sections.insert(SettingsSections::SPEECH);
                true
            }
        }
        SettingsMsg::AddSpeechHotwords(text) => {
            let before = settings.speech.style.custom_hotwords.clone();
            for word in crate::ui::settings::controls::split_terms(&text) {
                let w: String = word.chars().take(64).collect();
                if !w.is_empty() && !settings.speech.style.custom_hotwords.contains(&w) {
                    settings.speech.style.custom_hotwords.push(w);
                }
            }
            if settings.speech.style.custom_hotwords.len() > nanatype_settings::MAX_SPEECH_HOTWORDS
            {
                settings
                    .speech
                    .style
                    .custom_hotwords
                    .truncate(nanatype_settings::MAX_SPEECH_HOTWORDS);
            }
            settings.sanitize();
            if settings.speech.style.custom_hotwords == before {
                false
            } else {
                sections.insert(SettingsSections::SPEECH);
                true
            }
        }
        SettingsMsg::RemoveSpeechHotword(word) => {
            let before = settings.speech.style.custom_hotwords.clone();
            settings.speech.style.custom_hotwords.retain(|w| w != &word);
            settings.sanitize();
            if settings.speech.style.custom_hotwords == before {
                false
            } else {
                sections.insert(SettingsSections::SPEECH);
                true
            }
        }
        SettingsMsg::SetTtsEnabled(enabled) => {
            let before = settings.tts.enabled;
            settings.tts.enabled = enabled;
            settings.sanitize();
            if settings.tts.enabled == before {
                false
            } else {
                if before && !settings.tts.enabled {
                    sections.insert(SettingsSections::TTS_OFF);
                }
                true
            }
        }
        SettingsMsg::SetTtsVoice(voice) => {
            let before = settings.tts.voice.clone();
            settings.tts.voice = voice;
            settings.sanitize();
            settings.tts.voice != before
        }
        SettingsMsg::SetTtsRate(rate) => {
            let before = settings.tts.rate;
            settings.tts.rate = rate;
            settings.sanitize();
            settings.tts.rate != before
        }
        SettingsMsg::SetTtsVolume(volume) => {
            let before = settings.tts.volume;
            settings.tts.volume = volume;
            settings.sanitize();
            settings.tts.volume != before
        }
        SettingsMsg::SetTtsChat(chat) => {
            let before = settings.tts.chat;
            settings.tts.chat = chat;
            settings.sanitize();
            settings.tts.chat != before
        }
        SettingsMsg::SetTtsPaceTyping(pace) => {
            let before = settings.tts.pace_typing;
            settings.tts.pace_typing = pace;
            settings.sanitize();
            settings.tts.pace_typing != before
        }
        SettingsMsg::SetLyricsLocalDir(dir) => {
            let before = settings.lyrics.local_dir.clone();
            settings.lyrics.local_dir = dir;
            settings.sanitize();
            if settings.lyrics.local_dir == before {
                false
            } else {
                sections.insert(SettingsSections::LYRICS);
                true
            }
        }
        SettingsMsg::SetLyricsProviderEnabled { provider, enabled } => {
            let before = settings.lyrics.providers.clone();
            if enabled {
                if !settings.lyrics.providers.contains(&provider) {
                    settings.lyrics.providers.push(provider);
                }
            } else {
                settings.lyrics.providers.retain(|p| *p != provider);
            }
            settings.sanitize();
            if settings.lyrics.providers == before {
                false
            } else {
                sections.insert(SettingsSections::LYRICS);
                true
            }
        }
        SettingsMsg::MoveLyricsProvider { provider, delta } => {
            let before = settings.lyrics.providers.clone();
            if let Some(pos) = settings
                .lyrics
                .providers
                .iter()
                .position(|p| *p == provider)
            {
                if delta < 0 && pos > 0 {
                    settings.lyrics.providers.swap(pos - 1, pos);
                } else if delta > 0 && pos + 1 < settings.lyrics.providers.len() {
                    settings.lyrics.providers.swap(pos, pos + 1);
                }
            }
            settings.sanitize();
            if settings.lyrics.providers == before {
                false
            } else {
                sections.insert(SettingsSections::LYRICS);
                true
            }
        }
        SettingsMsg::AddLyricsBlockedApp {
            app_id,
            clear_pinned_if_match,
        } => {
            let before = settings.lyrics.clone();
            if !settings
                .lyrics
                .blocked_apps
                .iter()
                .any(|b| b.eq_ignore_ascii_case(&app_id))
            {
                settings.lyrics.blocked_apps.push(app_id.clone());
            }
            if clear_pinned_if_match
                && settings
                    .lyrics
                    .pinned_app
                    .as_deref()
                    .is_some_and(|p| p.eq_ignore_ascii_case(&app_id))
            {
                settings.lyrics.pinned_app = None;
            }
            settings.sanitize();
            if settings.lyrics == before {
                false
            } else {
                sections.insert(SettingsSections::LYRICS);
                true
            }
        }
        SettingsMsg::RemoveLyricsBlockedApp(app_id) => {
            let before = settings.lyrics.blocked_apps.clone();
            settings
                .lyrics
                .blocked_apps
                .retain(|item| !item.eq_ignore_ascii_case(&app_id));
            settings.sanitize();
            if settings.lyrics.blocked_apps == before {
                false
            } else {
                sections.insert(SettingsSections::LYRICS);
                true
            }
        }
        SettingsMsg::SetLyricsSingleLine(mode) => {
            let before = settings.lyrics.single_line;
            settings.lyrics.single_line = mode;
            settings.sanitize();
            if settings.lyrics.single_line == before {
                false
            } else {
                sections.insert(SettingsSections::LYRICS | SettingsSections::LYRICS_SKIN);
                true
            }
        }
        SettingsMsg::SetLyricsShowNameplate(show) => {
            let before = settings.lyrics.show_nameplate;
            settings.lyrics.show_nameplate = show;
            settings.sanitize();
            if settings.lyrics.show_nameplate == before {
                false
            } else {
                sections.insert(SettingsSections::LYRICS);
                true
            }
        }
        SettingsMsg::SetLyricsSecondaryLine(line) => {
            let before = settings.lyrics.secondary_line;
            settings.lyrics.secondary_line = line;
            settings.sanitize();
            if settings.lyrics.secondary_line == before {
                false
            } else {
                sections.insert(SettingsSections::LYRICS);
                true
            }
        }
        SettingsMsg::SetLyricsRevealMode(mode) => {
            let before = settings.lyrics.reveal_mode;
            settings.lyrics.reveal_mode = mode;
            settings.sanitize();
            if settings.lyrics.reveal_mode == before {
                false
            } else {
                sections.insert(SettingsSections::LYRICS);
                true
            }
        }
        SettingsMsg::SetLyricsPauseHideSecs(secs) => {
            let before = settings.lyrics.pause_hide_secs;
            settings.lyrics.pause_hide_secs = secs;
            settings.sanitize();
            if settings.lyrics.pause_hide_secs == before {
                false
            } else {
                sections.insert(SettingsSections::LYRICS);
                true
            }
        }
        SettingsMsg::SetLyricsNoLyrics(behavior) => {
            let before = settings.lyrics.no_lyrics;
            settings.lyrics.no_lyrics = behavior;
            settings.sanitize();
            if settings.lyrics.no_lyrics == before {
                false
            } else {
                sections.insert(SettingsSections::LYRICS);
                true
            }
        }
        SettingsMsg::SetLyricsInterlude(behavior) => {
            let before = settings.lyrics.interlude;
            settings.lyrics.interlude = behavior;
            settings.sanitize();
            if settings.lyrics.interlude == before {
                false
            } else {
                sections.insert(SettingsSections::LYRICS);
                true
            }
        }
        SettingsMsg::SetLyricsInterludeGapMs(ms) => {
            let before = settings.lyrics.interlude_gap_ms;
            settings.lyrics.interlude_gap_ms = ms;
            settings.sanitize();
            if settings.lyrics.interlude_gap_ms == before {
                false
            } else {
                sections.insert(SettingsSections::LYRICS);
                true
            }
        }
        SettingsMsg::SetLyricsFilterBrowsers(filter) => {
            let before = settings.lyrics.filter_browsers;
            settings.lyrics.filter_browsers = filter;
            settings.sanitize();
            if settings.lyrics.filter_browsers == before {
                false
            } else {
                sections.insert(SettingsSections::LYRICS);
                true
            }
        }
        SettingsMsg::SetLyricsPinnedApp(app) => {
            let before = settings.lyrics.pinned_app.clone();
            settings.lyrics.pinned_app = app;
            settings.sanitize();
            if settings.lyrics.pinned_app == before {
                false
            } else {
                sections.insert(SettingsSections::LYRICS);
                true
            }
        }
    };
    changed.then_some(sections)
}

#[cfg(test)]
mod tests {
    use super::{App, mutate_settings};
    use crate::app::shell::SettingsSections;
    use crate::msg::SettingsMsg;
    use crate::windows::{OverlayId, WindowKind};
    use nanatype_settings::{CloseAction, Lock, SceneOverlayConfig, Settings};

    #[test]
    fn tray_hint_claims_only_once() {
        let mut settings = Settings::default();
        assert!(!settings.general.tray_hint_shown);
        assert!(App::claim_first_tray_hint(&mut settings));
        assert!(settings.general.tray_hint_shown);
        assert!(!App::claim_first_tray_hint(&mut settings));
    }

    #[test]
    fn mutate_settings_matches_diff_sections_for_every_variant() {
        let mut base = Settings::default();
        base.general.characters.push(Default::default());
        base.overlays.custom.push(SceneOverlayConfig {
            id: "scene-1".into(),
            ..Default::default()
        });
        base.overlays.display.size = Some([800.0, 200.0]);
        base.overlays.lyrics.visible = true;
        base.general.onboarding_done = true;
        base.general.onboarding_step = 2;
        let sticker_dir = tempfile::tempdir().unwrap();

        let cases = vec![
            SettingsMsg::CycleCharacter(1),
            SettingsMsg::SelectCharacter(1),
            SettingsMsg::SetCharacterAvatar {
                index: 0,
                path: "a.png".into(),
            },
            SettingsMsg::ToggleInputMode,
            SettingsMsg::SetCloseAction(CloseAction::Quit),
            SettingsMsg::RestartOnboarding,
            SettingsMsg::ClaimFirstTrayHint,
            SettingsMsg::SetActiveProfile(Some("p1".into())),
            SettingsMsg::SetProfileHotkeys(vec![nanatype_settings::ProfileHotkey {
                id: "p1".into(),
                name: "One".into(),
                hotkey: None,
            }]),
            SettingsMsg::ToggleAllOverlays,
            SettingsMsg::ToggleOverlaysLock,
            SettingsMsg::ToggleOverlayVisible(WindowKind::Danmaku),
            SettingsMsg::ToggleOverlayVisible(WindowKind::Lyrics),
            SettingsMsg::SetOverlayVisible {
                target: OverlayId::Custom("scene-1".into()),
                visible: true,
            },
            SettingsMsg::ToggleOverlayVerticalText(OverlayId::Display),
            SettingsMsg::ToggleOverlayVerticalText(OverlayId::Custom("scene-1".into())),
            SettingsMsg::ToggleOverlayOnTop(OverlayId::Custom("scene-1".into())),
            SettingsMsg::SetOverlayLock {
                target: OverlayId::Display,
                lock: Lock::Locked,
            },
            SettingsMsg::SetOverlaySkin {
                target: OverlayId::Display,
                skin_id: "nanatype.night".into(),
            },
            SettingsMsg::SetOverlaySkin {
                target: OverlayId::Lyrics,
                skin_id: "nanatype.night".into(),
            },
            SettingsMsg::SetOverlaySkin {
                target: OverlayId::Custom("scene-1".into()),
                skin_id: "nanatype.night".into(),
            },
            SettingsMsg::SetOverlayLock {
                target: OverlayId::Custom("scene-1".into()),
                lock: Lock::Locked,
            },
            SettingsMsg::SetOverlayTemplateParams {
                target: OverlayId::Custom("scene-1".into()),
                params: std::collections::BTreeMap::from([(
                    "accent".into(),
                    nanatype_model::ParamValue::Bool(true),
                )]),
            },
            SettingsMsg::SetOverlaySize {
                target: OverlayId::Display,
                size: Some([600.0, 220.0]),
            },
            SettingsMsg::SetOverlaySize {
                target: OverlayId::Custom("scene-1".into()),
                size: Some([500.0, 180.0]),
            },
            SettingsMsg::ClearFloatingOverlaySizes,
            SettingsMsg::SetSkin("nanatype.night".into()),
            SettingsMsg::SetSoundPack(Some(nanatype_settings::BUILTIN_SOUND_PACK_BUBBLE.into())),
            SettingsMsg::AddStickerFolders(vec![sticker_dir.path().to_path_buf()]),
            SettingsMsg::SetLyricsLocalDir(Some("lyrics".into())),
            SettingsMsg::ToggleHistoryAvatar,
            SettingsMsg::ToggleHistoryName,
            SettingsMsg::ToggleHistoryTime,
            SettingsMsg::BumpCounter(1),
            SettingsMsg::AddCharacter,
            SettingsMsg::MoveCharacter { index: 0, delta: 1 },
            SettingsMsg::RemoveCharacter(1),
            SettingsMsg::SetCharacterName {
                index: 0,
                name: "Miku".into(),
            },
            SettingsMsg::SetActiveCharacterName("Rin".into()),
            SettingsMsg::SetCharacterColor {
                index: 0,
                color: Some(nanatype_model::Rgba8::rgb(10, 20, 30)),
            },
            SettingsMsg::SetCharacterVoice {
                index: 0,
                voice: Some("voice-1".into()),
            },
            SettingsMsg::SetInputMode(nanatype_settings::InputMode::Mirror),
            SettingsMsg::SetInputPresence(nanatype_settings::InputPresence::Summon),
            SettingsMsg::SetInputOpacity(0.8),
            SettingsMsg::SetInputEdgeSnap(!base.general.input_edge_snap),
            SettingsMsg::SetQuickOpacity(0.75),
            SettingsMsg::SetLocale(Some("en-US".into())),
            SettingsMsg::SetChromeMode(nanatype_settings::ChromeMode::Dark),
            SettingsMsg::SetChromeAccent(nanatype_settings::ChromeAccent::Pink),
            SettingsMsg::SetContrastMode(nanatype_settings::ContrastMode::On),
            SettingsMsg::SetUiScaleFollowsSystem(!base.accessibility.ui_scale_follows_system),
            SettingsMsg::SetUiScale(125),
            SettingsMsg::SetCheckUpdates(!base.general.check_updates),
            SettingsMsg::SetUpdateProxy("https://mirror.example/".into()),
            SettingsMsg::SetDiagnosticsVerbose(!base.diagnostics.verbose),
            SettingsMsg::SetOnboardingStep(1),
            SettingsMsg::CompleteOnboarding,
            SettingsMsg::SetOverlaysLockAll(true),
            SettingsMsg::SetOverlayVerticalText {
                target: OverlayId::Custom("scene-1".into()),
                vertical: true,
            },
            SettingsMsg::SetOverlayVerticalNameSide {
                target: OverlayId::Display,
                side: nanatype_settings::NameSide::Left,
            },
            SettingsMsg::SetOverlayVerticalNameSide {
                target: OverlayId::Custom("scene-1".into()),
                side: nanatype_settings::NameSide::Left,
            },
            SettingsMsg::SetOverlayOnTop {
                target: OverlayId::Custom("scene-1".into()),
                on_top: false,
            },
            SettingsMsg::SetOverlayForceUniversal {
                target: OverlayId::Custom("scene-1".into()),
                force: true,
            },
            SettingsMsg::SetOverlayBackground {
                target: OverlayId::Custom("scene-1".into()),
                background: nanatype_settings::CaptureBackground::Chroma {
                    color: nanatype_model::Rgba8::rgb(0, 255, 0),
                },
            },
            SettingsMsg::SetOverlayChromaColor {
                target: OverlayId::Display,
                color: nanatype_model::Rgba8::rgb(0, 0, 255),
            },
            SettingsMsg::SetOverlayChromaColor {
                target: OverlayId::Custom("scene-1".into()),
                color: nanatype_model::Rgba8::rgb(0, 0, 255),
            },
            SettingsMsg::SetOverlaySkinOverride {
                target: OverlayId::Lyrics,
                skin: Some("nanatype.night".into()),
            },
            SettingsMsg::SetOverlaySkinOverride {
                target: OverlayId::Custom("scene-1".into()),
                skin: Some("nanatype.night".into()),
            },
            SettingsMsg::SetOverlayTemplate {
                target: OverlayId::Lyrics,
                template: Some(nanatype_template::TEMPLATE_LYRICS.into()),
            },
            SettingsMsg::SetOverlayTemplate {
                target: OverlayId::Custom("scene-1".into()),
                template: Some(nanatype_template::TEMPLATE_CLOCK.into()),
            },
            SettingsMsg::SetInputVisible(!base.overlays.input.visible),
            SettingsMsg::SetInputAlwaysOnTop(!base.overlays.input.always_on_top),
            SettingsMsg::ToggleInputAlwaysOnTop,
            SettingsMsg::SetDanmakuSeparateAndVisible(true),
            SettingsMsg::AddCustomOverlay {
                template: nanatype_template::TEMPLATE_NOW_PLAYING.into(),
            },
            SettingsMsg::RemoveCustomOverlay("scene-1".into()),
            SettingsMsg::SetOutputEnabled {
                target: OverlayId::Display,
                enabled: true,
            },
            SettingsMsg::SetOutputStraightAlpha {
                target: OverlayId::Display,
                straight_alpha: !base.output.display.straight_alpha,
            },
            SettingsMsg::SetOutputSize {
                target: OverlayId::Display,
                size: Some([1280, 720]),
            },
            SettingsMsg::AdjustOutputSizeSide {
                target: OverlayId::Display,
                axis: 0,
                value: 1600.0,
            },
            SettingsMsg::SetOutputObsSource {
                target: OverlayId::Display,
                source: "NanaDisplay".into(),
            },
            SettingsMsg::SetObsEnabled(!base.output.obs.enabled),
            SettingsMsg::SetObsHost("127.0.0.2".into()),
            SettingsMsg::SetObsPort(4466),
            SettingsMsg::SetObsCaptions(!base.output.obs.captions),
            SettingsMsg::AddObsSceneProfile {
                scene: "Main".into(),
                profile: "p1".into(),
            },
            SettingsMsg::SetPerformanceGpuAdapter(Some("GPU0".into())),
            SettingsMsg::SetPerformanceGpuHigh(!base.performance.gpu_high),
            SettingsMsg::SetPerformanceCpuHigh(!base.performance.cpu_high),
            SettingsMsg::SetPerformanceCpuPerformanceCores(!base.performance.cpu_performance_cores),
            SettingsMsg::SetSkinSingleLine(!base.skin.single_line),
            SettingsMsg::SetSkinOverrideNameColor(Some(nanatype_model::Rgba8::rgb(1, 2, 3))),
            SettingsMsg::SetSkinOverrideBoxColor(Some(nanatype_model::Rgba8::rgb(4, 5, 6))),
            SettingsMsg::SetSkinOverrideAccent(Some(nanatype_model::Rgba8::rgb(7, 8, 9))),
            SettingsMsg::SetSkinOverrideOverflow(Some(nanatype_model::Overflow::Scroll)),
            SettingsMsg::SetSkinOverrideOverflowAutoMs(Some(2500)),
            SettingsMsg::SetSkinAdvancedEffects(!base.skin.advanced_effects),
            SettingsMsg::SetSkinMotion(!base.skin.motion),
            SettingsMsg::SetSkinFrameRate(60),
            SettingsMsg::SetSkinHotReload(!base.skin.hot_reload),
            SettingsMsg::SetPlaybackTyping(!base.playback.typing),
            SettingsMsg::SetPlaybackSpeedScale(1.5),
            SettingsMsg::SetPlaybackPunctuationPauses(!base.playback.punctuation_pauses),
            SettingsMsg::SetPlaybackEntrance(Some(nanatype_model::EntranceKind::Pop)),
            SettingsMsg::SetPlaybackAfterKind(crate::msg::PlaybackAfterKind::Clear),
            SettingsMsg::SetPlaybackAutoAdvanceMs(Some(1500)),
            SettingsMsg::SetPlaybackQueue(nanatype_playback::QueuePolicy::Queue),
            SettingsMsg::SetPlaybackReducedMotion(!base.playback.reduced_motion),
            SettingsMsg::SetPlaybackMirrorStaggerMs(25),
            SettingsMsg::SetSoundMaster(0.5),
            SettingsMsg::SetSoundDevice(Some("Speakers".into())),
            SettingsMsg::SetSoundEffectsVolume(0.4),
            SettingsMsg::SetSoundTyping(!base.sound.typing),
            SettingsMsg::SetSoundTypingVolume(0.4),
            SettingsMsg::SetSoundKeystroke(!base.sound.keystroke),
            SettingsMsg::SetSoundKeystrokeVolume(0.4),
            SettingsMsg::SetSoundPreventOverlap(!base.sound.prevent_overlap),
            SettingsMsg::SetStickerScale(1.5),
            SettingsMsg::AddQuickPhrase,
            SettingsMsg::SetTelegramProxy("socks5://127.0.0.1:7890".into()),
            SettingsMsg::SetTextMatchAlert(!base.text_match.alert),
            SettingsMsg::SetTextMatchSkipSymbols(!base.text_match.skip_symbols),
            SettingsMsg::AddAlertWords("foo,bar".into()),
            SettingsMsg::ClearHotkey(crate::msg::Shortcut::Global(
                crate::msg::GlobalAction::Summon,
            )),
            SettingsMsg::SetHistoryDirection(nanatype_settings::HistoryDirection::BottomToTop),
            SettingsMsg::SetHistoryVisibleItems(12),
            SettingsMsg::SetHistoryMaxItems(120),
            SettingsMsg::SetHistoryFadeAfterS(Some(45)),
            SettingsMsg::SetHistoryChatSeparate(!base.history.chat.separate),
            SettingsMsg::SetChatFilterField {
                target: crate::msg::ChatFilterTarget::Panel,
                field: crate::msg::ChatFilterField::Gift,
                enabled: !base.integrations.chat.panel.gift,
            },
            SettingsMsg::ToggleChatPanelFilterField(crate::msg::ChatFilterField::Text),
            SettingsMsg::SetHistoryChatMinGiftCoin(5000),
            SettingsMsg::SetHistoryShowQuote(!base.history.show_quote),
            SettingsMsg::SetHistoryArchiveEnabled(!base.history.archive.enabled),
            SettingsMsg::SetHistorySync(nanatype_settings::HistorySync::OnSubmit),
            SettingsMsg::SetHistoryHideLatest(nanatype_settings::HideLatest::Always),
            SettingsMsg::SetHistoryArchiveChat(!base.history.archive.chat),
            SettingsMsg::SetHistoryArchiveKeepDays(60),
            SettingsMsg::SetChatPanelStyle(nanatype_settings::ChatPanelStyle::History),
            SettingsMsg::SetChatQuoteOnDisplay(!base.integrations.chat.quote_on_display),
            SettingsMsg::SetVoteTitle("Vote?".into()),
            SettingsMsg::SetVoteOptions("A\nB".into()),
            SettingsMsg::SetVoteSecs(base.interaction.vote_secs + 10),
            SettingsMsg::SetSongsEnabled(!base.interaction.songs_enabled),
            SettingsMsg::SetSongKeyword("!song".into()),
            SettingsMsg::SetSongPerUser(base.interaction.song_per_user + 1),
            SettingsMsg::SetSongCap(base.interaction.song_cap + 5),
            SettingsMsg::SetSongCancelKeyword("!cancel".into()),
            SettingsMsg::SetCounterLabel("Deaths".into()),
            SettingsMsg::SetCounterValue(42),
            SettingsMsg::SetKeywords("gg,lol".into()),
            SettingsMsg::SetCountdownLabel("Timer".into()),
            SettingsMsg::SetCountdownSecs(base.interaction.countdown_secs + 30),
            SettingsMsg::AddTodo("First task".into()),
            SettingsMsg::SetCaptionSecs(base.interaction.caption_secs + 2),
            SettingsMsg::SetChatSourceEnabled {
                source: nanatype_settings::ChatSource::Twitch,
                enabled: true,
            },
            SettingsMsg::SetBilibiliSource(nanatype_settings::BilibiliSource::Comet),
            SettingsMsg::SetCometPort(base.integrations.comet.port + 1),
            SettingsMsg::SetTwitchChannel("streamer".into()),
            SettingsMsg::SetTwitchThirdPartyEmotes(!base.integrations.twitch.third_party_emotes),
            SettingsMsg::SetAvatarEnabled {
                sink: nanatype_bridge::Sink::Vts,
                enabled: true,
            },
            SettingsMsg::SetAvatarPort {
                sink: nanatype_bridge::Sink::Vts,
                port: 8002,
            },
            SettingsMsg::SetAvatarLipSync {
                sink: nanatype_bridge::Sink::Vts,
                enabled: !base.integrations.vts.lip_sync,
            },
            SettingsMsg::SetAvatarMouthParam {
                sink: nanatype_bridge::Sink::Vts,
                param: "MouthY".into(),
            },
            SettingsMsg::SetAvatarMouthAmp {
                sink: nanatype_bridge::Sink::Vts,
                amp: 0.7,
            },
            SettingsMsg::SetAvatarResetExpressions {
                sink: nanatype_bridge::Sink::Vts,
                reset: nanatype_model::VtsReset::Off,
            },
            SettingsMsg::SetAvatarExpressionMap {
                sink: nanatype_bridge::Sink::Vts,
                key: "smile".into(),
                hotkey_id: "hk1".into(),
            },
            SettingsMsg::SetOscEnabled(!base.integrations.osc.enabled),
            SettingsMsg::SetOscHost("127.0.0.2".into()),
            SettingsMsg::SetOscPort(9001),
            SettingsMsg::SetOscPrefix("/test".into()),
            SettingsMsg::SetWebsocketEnabled(!base.integrations.websocket.enabled),
            SettingsMsg::SetWebsocketPort(9100),
            SettingsMsg::SetSpeechMode(nanatype_settings::SpeechMode::Auto),
            SettingsMsg::SetSpeechSilenceSeconds(base.speech.silence_seconds + 2),
            SettingsMsg::SetSpeechBackend(nanatype_settings::SpeechBackend::Web),
            SettingsMsg::SetSpeechPreset(nanatype_settings::SpeechModelPreset::WhisperBaseInt8),
            SettingsMsg::SetSpeechDownloadSource(nanatype_settings::SpeechDownloadSource::Direct),
            SettingsMsg::SetSpeechDownloadProxy("http://127.0.0.1:7890".into()),
            SettingsMsg::SetSpeechDevice(Some("Mic".into())),
            SettingsMsg::SetSpeechLanguage(Some("en-US".into())),
            SettingsMsg::SetSpeechStyleEnabled(!base.speech.style.enabled),
            SettingsMsg::SetSpeechStyleLearnFromEdits(!base.speech.style.learn_from_edits),
            SettingsMsg::SetSpeechStyleLearnFromText(!base.speech.style.learn_from_text),
            SettingsMsg::SetSpeechStyleMaxVocabSize(base.speech.style.max_vocab_size + 50),
            SettingsMsg::SetSpeechStyleCleanFillers(!base.speech.style.clean_fillers),
            SettingsMsg::SetSpeechStyleStripTrailingPeriod(Some(true)),
            SettingsMsg::AddSpeechHotwords("NanaType".into()),
            SettingsMsg::SetTtsEnabled(!base.tts.enabled),
            SettingsMsg::SetTtsVoice(Some("voice-1".into())),
            SettingsMsg::SetTtsRate(1.2),
            SettingsMsg::SetTtsVolume(0.7),
            SettingsMsg::SetTtsChat(!base.tts.chat),
            SettingsMsg::SetTtsPaceTyping(!base.tts.pace_typing),
            SettingsMsg::SetLyricsProviderEnabled {
                provider: nanatype_settings::LyricsProvider::Netease,
                enabled: false,
            },
            SettingsMsg::MoveLyricsProvider {
                provider: nanatype_settings::LyricsProvider::QqMusic,
                delta: -1,
            },
            SettingsMsg::AddLyricsBlockedApp {
                app_id: "vlc.exe".into(),
                clear_pinned_if_match: true,
            },
            SettingsMsg::SetLyricsSingleLine(nanatype_settings::LyricsSingleLineMode::On),
            SettingsMsg::SetLyricsShowNameplate(!base.lyrics.show_nameplate),
            SettingsMsg::SetLyricsSecondaryLine(nanatype_settings::LyricsSecondaryLine::Romaji),
            SettingsMsg::SetLyricsRevealMode(nanatype_settings::LyricsRevealMode::Line),
            SettingsMsg::SetLyricsPauseHideSecs(15),
            SettingsMsg::SetLyricsNoLyrics(nanatype_settings::LyricsNoLyricsBehavior::Hide),
            SettingsMsg::SetLyricsInterlude(nanatype_settings::LyricsInterludeBehavior::MusicNote),
            SettingsMsg::SetLyricsInterludeGapMs(6000),
            SettingsMsg::SetLyricsFilterBrowsers(!base.lyrics.filter_browsers),
            SettingsMsg::SetLyricsPinnedApp(Some("spotify.exe".into())),
        ];

        for msg in cases {
            let mut next = base.clone();
            let got = mutate_settings(&mut next, msg.clone());
            let diff = SettingsSections::diff(&base, &next);
            assert_eq!(got, Some(diff), "section mask mismatch for {msg:?}");
        }
    }

    #[test]
    fn set_overlays_lock_all_locks_remaining_overlays_when_partially_locked() {
        let mut settings = Settings::default();
        let cid = settings
            .overlays
            .add_custom(nanatype_template::TEMPLATE_NOW_PLAYING)
            .unwrap();
        settings.overlays.display.lock = nanatype_settings::Lock::Locked;
        assert!(settings.overlays.any_locked());

        let sections = mutate_settings(&mut settings, SettingsMsg::SetOverlaysLockAll(true))
            .expect("partial lock must still lock remaining overlays");
        assert!(sections.contains(SettingsSections::CUSTOM_OVERLAY_GEOMETRY));
        assert!(!sections.contains(SettingsSections::CUSTOM_OVERLAY_STRUCTURE));
        assert_eq!(
            settings.overlays.display.lock,
            nanatype_settings::Lock::Locked
        );
        assert_eq!(
            settings.overlays.history.lock,
            nanatype_settings::Lock::Locked
        );
        assert_eq!(
            settings.overlays.danmaku.lock,
            nanatype_settings::Lock::Locked
        );
        assert_eq!(
            settings.overlays.lyrics.lock,
            nanatype_settings::Lock::Locked
        );
        assert_eq!(
            settings
                .overlays
                .custom
                .iter()
                .find(|c| c.id == cid)
                .unwrap()
                .overlay
                .lock,
            nanatype_settings::Lock::Locked
        );
        assert_eq!(
            mutate_settings(&mut settings, SettingsMsg::SetOverlaysLockAll(true)),
            None
        );

        let unlocked = mutate_settings(&mut settings, SettingsMsg::SetOverlaysLockAll(false))
            .expect("unlock all must unlock every overlay");
        assert!(unlocked.contains(SettingsSections::CUSTOM_OVERLAY_GEOMETRY));
        assert!(!unlocked.contains(SettingsSections::CUSTOM_OVERLAY_STRUCTURE));
        assert!(!settings.overlays.any_locked());
    }

    #[test]
    fn apply_saved_sizes_updates_custom_overlay_bounds() {
        use nana_ui_platform::WindowId;
        use nana_ui_platform::host::WindowCommand;

        let mut settings = Settings::default();
        let cid = settings
            .overlays
            .add_custom(nanatype_template::TEMPLATE_NOW_PLAYING)
            .unwrap();
        settings.overlays.custom[0].overlay.size = Some([480.0, 210.0]);
        let custom_target =
            crate::windows::ManagedWindow::Overlay(crate::windows::OverlayId::Custom(cid.clone()));
        let display_target =
            crate::windows::ManagedWindow::from(crate::windows::WindowKind::Display);
        let custom_id = WindowId(crate::windows::CUSTOM_OVERLAY_WINDOW_ID_BASE);
        let display_id = crate::windows::WindowKind::Display.id();
        let skin = nanatype_skin::PreparedSkin::default();
        let ext = std::collections::BTreeMap::new();
        let custom_skins = std::collections::HashMap::new();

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
            &skin,
            &ext,
            &custom_skins,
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

        let resize_sections = mutate_settings(
            &mut settings,
            SettingsMsg::SetOverlaySize {
                target: OverlayId::Custom(cid.clone()),
                size: Some([512.0, 192.0]),
            },
        )
        .expect("resize must mutate");
        assert_eq!(resize_sections, SettingsSections::CUSTOM_OVERLAY_GEOMETRY);

        let lock_sections = mutate_settings(
            &mut settings,
            SettingsMsg::SetOverlayLock {
                target: OverlayId::Custom(cid.clone()),
                lock: Lock::Locked,
            },
        )
        .expect("lock must mutate");
        assert_eq!(lock_sections, SettingsSections::CUSTOM_OVERLAY_GEOMETRY);

        let vis_sections = mutate_settings(
            &mut settings,
            SettingsMsg::SetOverlayVisible {
                target: OverlayId::Custom(cid.clone()),
                visible: false,
            },
        )
        .expect("visibility toggle must mutate");
        assert_eq!(vis_sections, SettingsSections::CUSTOM_OVERLAY_GEOMETRY);

        let top_sections = mutate_settings(
            &mut settings,
            SettingsMsg::SetOverlayOnTop {
                target: OverlayId::Custom(cid),
                on_top: false,
            },
        )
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
    fn set_overlay_skin_for_lyrics_updates_override_without_changing_global_skin() {
        let mut settings = Settings::default();
        let global_before = settings.skin.id.clone();
        let sections = mutate_settings(
            &mut settings,
            SettingsMsg::SetOverlaySkin {
                target: OverlayId::Lyrics,
                skin_id: "nanatype.night".into(),
            },
        )
        .expect("lyrics skin override must mutate");
        assert_eq!(settings.skin.id, global_before);
        assert_eq!(
            settings.overlays.lyrics.skin.as_deref(),
            Some("nanatype.night")
        );
        assert!(sections.contains(SettingsSections::LYRICS_SKIN));
        assert!(!sections.contains(SettingsSections::SKIN));
    }

    #[test]
    fn set_overlay_template_for_custom_clears_stale_template_params() {
        let mut settings = Settings::default();
        let cid = settings
            .overlays
            .add_custom(nanatype_template::TEMPLATE_NOW_PLAYING)
            .unwrap();
        settings.overlays.custom[0]
            .overlay
            .template_params
            .insert("old_param".into(), nanatype_model::ParamValue::Bool(true));

        let sections = mutate_settings(
            &mut settings,
            SettingsMsg::SetOverlayTemplate {
                target: OverlayId::Custom(cid),
                template: Some(nanatype_template::TEMPLATE_CLOCK.into()),
            },
        )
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
        assert_eq!(sections, SettingsSections::CUSTOM_OVERLAY_STRUCTURE);
    }
}
