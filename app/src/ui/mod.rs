//! Views. Every window reads the same [`Ui`] signals, so the input preview,
//! the typewriter and the history list always agree on how a line looks. The
//! skin renderer itself lives in `nanatype-frame` and reads the [`Stage`]
//! inside [`Ui`].

pub mod bilibili;
pub mod danmaku;
pub mod dialogue;
pub mod empty_state;
pub mod history;
pub mod input;
pub mod link_text;
pub mod playbook;
pub mod plugins;
pub mod quick;
pub mod settings;
pub mod sources;
pub(crate) mod speech;
pub mod tray_hint;
pub mod twitch;

pub use nanatype_frame::ui::{
    I18N, MONO, Source, Stage, avatar, c, collect_effect_garbage, controls, editor_view, feedback,
    kit, materials, mono, motion, overflow, pipeline, plugin_view, preview, quote, restyle, rich,
    shader_effects, surface, sweep, text_light, text_scramble, tnum,
};

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, Weak};

use nana_ui::runtime::view::{Computed, NodeRef, Signal, computed, node_ref, signal};
use nanatype_blive::BliveStatus;
use nanatype_i18n::Locale;
use nanatype_model::ChatRef;
use nanatype_settings::{CloseAction, Settings};
use nanatype_theme::Skin;

use crate::msg::{GlobalAction, Msg, Shortcut, WindowMsg};
use crate::output::{OutputStatuses, RuntimeOutputSizes};
use crate::services::hotkeys::HotkeyState;

/// Edit the value behind a `Signal<Arc<T>>` in place; it is copied only
/// while a view still holds the previous one.
pub trait EditShared<T> {
    fn edit(&self, f: impl FnOnce(&mut T));
}

impl<T: Clone + 'static> EditShared<T> for Signal<Arc<T>> {
    #[track_caller]
    fn edit(&self, f: impl FnOnce(&mut T)) {
        self.update(|shared| f(Arc::make_mut(shared)));
    }
}

/// A notice, shown as a toast (see [`feedback`]).
#[derive(Debug, Clone, PartialEq)]
pub struct Notice {
    pub id: u64,
    pub text: String,
    pub error: bool,
}

/// Where an outbound link (VTube Studio, OSC, WebSocket, Spout) stands.
/// `Connected` and `Error` carry the text to show; the other states are
/// labelled in the viewer's locale when drawn.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum LinkState {
    #[default]
    Off,
    Connecting,
    Connected(String),
    NeedsAuth,
    Error(String),
}

/// Audio device status and enumerated output devices.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AudioStatusUi {
    pub label: String,
    pub devices: Vec<String>,
}

/// Outbound integration link states (VTube Studio, NanaLive, OSC,
/// WebSocket, OBS).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LinkStatus {
    pub vts: LinkState,
    pub vts_hotkeys: Vec<(String, String)>,
    pub nanalive: LinkState,
    /// NanaLive's hotkeys: id and name.
    pub nanalive_hotkeys: Vec<(String, String)>,
    pub osc: LinkState,
    pub ws: LinkState,
    pub obs: LinkState,
}

impl LinkStatus {
    pub fn any_connecting(&self) -> bool {
        [&self.vts, &self.nanalive, &self.osc, &self.ws, &self.obs]
            .into_iter()
            .any(|l| *l == LinkState::Connecting)
    }
}

/// Which Bilibili-shaped chat feed a slot in [`ChatSourceUi`] describes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BliveFeedKind {
    Blivechat,
    Laplace,
    Comet,
}

impl BliveFeedKind {
    pub const ALL: [Self; 3] = [Self::Blivechat, Self::Laplace, Self::Comet];

    pub fn index(self) -> usize {
        match self {
            Self::Blivechat => 0,
            Self::Laplace => 1,
            Self::Comet => 2,
        }
    }

    pub fn platform(self) -> crate::chat::Platform {
        match self {
            Self::Blivechat => crate::chat::Platform::Blivechat,
            Self::Laplace => crate::chat::Platform::Laplace,
            Self::Comet => crate::chat::Platform::Comet,
        }
    }
}

/// Runtime state for one Bilibili-shaped chat feed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BliveFeedState {
    pub status: BliveStatus,
    pub secret_saved: bool,
    pub text: String,
    pub link: danmaku::Link,
}

/// Unified chat-source runtime state across `blivechat`, `LAPLACE`, and `彗星号`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ChatSourceUi {
    pub feeds: [BliveFeedState; 3],
}

impl ChatSourceUi {
    pub fn get(&self, kind: BliveFeedKind) -> &BliveFeedState {
        &self.feeds[kind.index()]
    }

    pub fn get_mut(&mut self, kind: BliveFeedKind) -> &mut BliveFeedState {
        &mut self.feeds[kind.index()]
    }

    pub fn any_connecting(&self) -> bool {
        self.feeds
            .iter()
            .any(|f| f.link == danmaku::Link::Connecting)
    }
}

/// What the scheduling preferences achieved, for the Output page's hints.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Performance {
    /// The raised GPU priority is in effect.
    pub gpu_high: bool,
    pub cpu: nanatype_scheduling::Status,
    /// The GPUs on offer and the choice startup handed the renderer.
    pub gpu: nanatype_scheduling::GpuChoice,
    /// The GPU the renderer is on, once it has a device.
    pub gpu_running: Option<String>,
    /// Whether the active renderer GPU is an integrated GPU.
    pub gpu_integrated: bool,
}

impl Performance {
    /// Multi-GPU device running on integrated graphics: Spout2 cannot share
    /// textures across adapters if OBS runs on the discrete GPU.
    pub fn multi_gpu_integrated(&self) -> bool {
        self.gpu_integrated && self.gpu.adapters.len() > 1
    }
}

/// Why a CPU preference is not in effect, in the UI's language.
pub fn problem_text(ui: Ui, problem: &nanatype_scheduling::Problem) -> String {
    use nanatype_scheduling::Problem;
    let detail = |key, detail: &str| ui.tr(key, &[("detail", detail.into())]);
    match problem {
        Problem::Priority(error) => detail("perf-error-priority", error),
        Problem::Affinity(error) => detail("perf-error-affinity", error),
        Problem::Topology(Some(error)) => detail("perf-error-topology-detail", error),
        Problem::Topology(None) => ui.tr("perf-error-topology", &[]),
        Problem::TopologyIncomplete => ui.tr("perf-error-topology-incomplete", &[]),
        Problem::NoHybrid => ui.tr("perf-no-hybrid", &[]),
        Problem::NoPerformanceCores => ui.tr("perf-no-performance-cores", &[]),
        Problem::Unsupported => ui.tr("perf-unsupported", &[]),
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SkinRow {
    pub id: String,
    pub name: String,
    pub description: String,
    /// The skin's chrome is dark.
    pub dark: bool,
    pub tags: Vec<String>,
    /// The loaded skin, for the picker's preview.
    pub skin: Option<Arc<Skin>>,
    pub author: String,
    pub version: String,
    pub builtin: bool,
    pub error: Option<String>,
    pub folder: Option<std::path::PathBuf>,
    pub image_urls: Arc<HashMap<String, String>>,
    pub accent: [f32; 4],
    pub box_color: [f32; 4],
    pub text_color: [f32; 4],
    /// None of the skin's body fonts is installed, bundled or embedded by
    /// NanaUI, so its text shows in a stand-in
    /// ([`crate::skin_theme::uses_fallback_font`]).
    pub fallback_font: bool,
}

/// One installed sound pack, for the picker on the Playback page.
#[derive(Debug, Clone, PartialEq)]
pub struct SoundPackRow {
    pub id: String,
    pub name: String,
    pub author: String,
    pub error: Option<String>,
    pub folder: Option<std::path::PathBuf>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StickerRow {
    pub asset: String,
    pub name: String,
    pub lib: String,
    pub url: String,
    pub height_em: f32,
    pub pack_title: String,
}

/// How the Windows / Command key is spelled on a keycap.
pub const META_LABEL: &str = if cfg!(target_os = "macos") {
    "⌘"
} else {
    "Win"
};

/// Floating popup panel hosted inside the independent `WindowKind::InputPopup`
/// above (or below) the Input Workbench.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum InputPopupPanel {
    #[default]
    None,
    Stickers,
    Phrases,
    Effects,
    VoiceOptions,
    Color,
    Size,
    Font,
    Align,
    Stroke,
    Ruby,
    CheatSheet,
    MoreTools,
    Appearance,
    Output,
    QuickSettings,
    Mode,
    Character,
    Playbook,
}

impl InputPopupPanel {
    pub const fn is_open(self) -> bool {
        !matches!(self, Self::None)
    }

    const fn trigger_keys(self) -> &'static [&'static str] {
        match self {
            Self::None => &[],
            Self::Stickers => &["input-tb-stickers"],
            Self::Phrases => &["input-tb-phrases"],
            Self::Effects => &["input-tb-effects"],
            Self::VoiceOptions => &["input-tb-voice-options"],
            Self::Color => &["input-tb-color"],
            Self::Size => &["input-tb-size", "input-tb-more"],
            Self::Font => &["input-tb-font", "input-tb-more"],
            Self::Align => &["input-tb-align", "input-tb-more"],
            Self::Stroke => &["input-tb-stroke", "input-tb-more"],
            Self::Ruby => &["input-tb-ruby", "input-tb-more"],
            Self::CheatSheet => &["input-tb-cheatsheet", "input-tb-more"],
            Self::MoreTools => &["input-tb-more"],
            Self::Appearance => &["input-status-appearance"],
            Self::Output => &["input-status-output"],
            Self::QuickSettings => &["input-status-settings"],
            Self::Mode => &["input-status-mode"],
            Self::Character => &["input-character-picker"],
            Self::Playbook => &["onboard-open-target-btn", "input-status-settings"],
        }
    }

    /// Show this panel in the popup window; [`Self::None`] closes it. The
    /// views read the signal, which changes at once; the message has the
    /// host open, place or hide the window.
    pub fn show<V: nana_ui::runtime::View>(
        self,
        ui: Ui,
        cx: &mut nana_ui::runtime::ViewContext<'_, V>,
    ) {
        cx.dispatch_program_all(self.show_msg(ui));
    }

    /// [`Self::show`] for a caller that sends the message itself.
    pub fn show_msg(self, ui: Ui) -> Msg {
        ui.input_popup.set(self);
        Msg::Window(WindowMsg::SetInputPopup(self))
    }

    /// Show this panel, or close the popup when it is the one shown.
    pub fn toggle<V: nana_ui::runtime::View>(
        self,
        ui: Ui,
        cx: &mut nana_ui::runtime::ViewContext<'_, V>,
    ) {
        self.toggled(ui).show(ui, cx);
    }

    /// What toggling this panel shows: it, or nothing when it is the one
    /// shown.
    pub fn toggled(self, ui: Ui) -> Self {
        if ui.input_popup.get_untracked() == self {
            Self::None
        } else {
            self
        }
    }

    /// Logical `(width, height)` for each floating popup mode at `1.0x` zoom.
    pub const fn size(self) -> (f32, f32) {
        match self {
            Self::Stickers | Self::Phrases | Self::Effects | Self::None => (460.0, 320.0),
            Self::VoiceOptions => (320.0, 176.0),
            Self::Color => (260.0, 270.0),
            Self::Size => (280.0, 360.0),
            Self::Font => (300.0, 320.0),
            Self::Align => (220.0, 230.0),
            Self::Stroke => (280.0, 200.0),
            Self::Ruby => (280.0, 160.0),
            Self::CheatSheet => (680.0, 380.0),
            Self::MoreTools => (240.0, 400.0),
            Self::Appearance => (600.0, 460.0),
            Self::Output => (420.0, 460.0),
            Self::QuickSettings => (440.0, 310.0),
            Self::Mode => (340.0, 240.0),
            Self::Character => (320.0, 280.0),
            Self::Playbook => (540.0, 420.0),
        }
    }
}

/// Active panel for `WindowKind::InputPopup`.
pub fn effective_input_popup(ui: Ui) -> InputPopupPanel {
    ui.input_popup.get()
}

/// Untracked variant of [`effective_input_popup`] for host/window sync.
pub fn effective_input_popup_untracked(ui: Ui) -> InputPopupPanel {
    ui.input_popup.get_untracked()
}

/// Resolve `(button_rect, input_width)` in `Input`'s unzoomed client coordinates
/// from the trigger button's assembly key so `InputPopup` anchors above it.
pub fn popup_button_anchor(
    doc: &nana_ui::runtime::RuntimeDocument,
    panel: InputPopupPanel,
) -> Option<([f32; 4], f32)> {
    let keys = panel.trigger_keys();
    if keys.is_empty() {
        return None;
    }
    let cx = doc.context();
    let world = cx.world();
    let nodes = world.document_order(doc.document());
    for &key in keys {
        for &id in &nodes {
            if cx
                .assembly_path(id)
                .is_some_and(|p| p.rsplit('/').next() == Some(key))
                && let Some(b) = world.presentation_input_bounds(id)
                && b.width > 0.0
                && b.height > 0.0
            {
                let mut root = id;
                let mut visible = true;
                while let Some(parent) = world.parent_id(root) {
                    if world
                        .layout_box(parent)
                        .is_none_or(|p| p.width <= 0.0 || p.height <= 0.0)
                    {
                        visible = false;
                        break;
                    }
                    root = parent;
                }
                if visible
                    && let Some(iw) = world
                        .layout_box(root)
                        .map(|r| r.width)
                        .filter(|&w| w > 0.0)
                {
                    return Some((
                        [b.x.round(), b.y.round(), b.width.round(), b.height.round()],
                        iw.round(),
                    ));
                }
            }
        }
    }
    None
}

/// Localized copy for the in-window Input close confirmation card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClosePromptCopy {
    pub title: String,
    pub body: String,
    pub quit: String,
    pub tray: String,
    pub remember: String,
    pub cancel: String,
}

/// Read localized copy for the in-window close confirmation card.
pub fn close_prompt_copy(ui: Ui) -> ClosePromptCopy {
    ClosePromptCopy {
        title: ui.now_t("close-prompt-title"),
        body: ui.now_t("close-prompt-body"),
        quit: ui.now_t("close-prompt-quit"),
        tray: ui.now_t("close-prompt-tray"),
        remember: ui.now_t("close-prompt-remember"),
        cancel: ui.now_t("close-prompt-cancel"),
    }
}

/// Locale key describing a [`CloseAction`] choice in Settings.
pub fn close_action_label_key(action: CloseAction) -> &'static str {
    match action {
        CloseAction::Ask => "close-action-ask",
        CloseAction::MinimizeToTray => "close-action-tray",
        CloseAction::Quit => "close-action-quit",
    }
}

/// Shared reactive state. `Copy`: views capture it freely. The skin
/// renderer's part is the [`Stage`] it derefs to.
#[derive(Clone, Copy)]
pub struct Ui {
    pub speech: Signal<Arc<crate::app::speech::State>>,
    /// The script being read; `None` without one.
    pub script: Signal<Option<Arc<crate::app::script::View>>>,
    /// The script import form, while it is open.
    pub script_form: Signal<Option<Arc<crate::app::script::Form>>>,
    /// The system's voices for reading aloud, once listed.
    pub tts_voices: Signal<Arc<Vec<nanatype_tts::Voice>>>,
    /// The font families imported into NanaType's font folder.
    pub user_fonts: Signal<Arc<Vec<crate::fonts::Family>>>,
    /// Every family the font pickers offer: built-in, installed (once
    /// scanned) and imported.
    pub font_catalog: Signal<Arc<Vec<crate::fonts::Family>>>,
    pub stage: Stage,
    pub packages: Signal<Arc<Vec<crate::plugins::PackageRow>>>,
    pub plugin_errors: Signal<Arc<HashMap<String, String>>>,
    pub plugin_activation: Signal<Option<Arc<crate::plugins::ActivationReview>>>,
    pub plugin_source_trusted: Signal<bool>,
    pub plugin_activation_busy: Signal<bool>,
    pub plugin_activation_error: Signal<Option<String>>,
    pub twitch: Signal<Arc<crate::app::twitch::State>>,
    /// Unified Bilibili-shaped chat feed status (`blivechat`, `LAPLACE`, `彗星号`).
    pub chat_source: Signal<Arc<ChatSourceUi>>,
    /// The OBS link and its program scene.
    pub obs: Signal<Arc<crate::app::obs::State>>,
    /// Live OBS bounding-box sizes per output window (never stored in Settings).
    pub runtime_output_sizes: Signal<RuntimeOutputSizes>,
    /// The OBS Spout2 plugin installer download.
    pub spout_plugin: Signal<Arc<crate::services::spout_plugin::State>>,
    #[cfg(feature = "updates")]
    pub update: Signal<Arc<crate::app::update::State>>,
    /// Kept only in memory and cleared after import; never serialized with settings.
    /// The platform the live-platforms settings page shows.
    pub platform_tab: Signal<sources::PlatformTab>,
    /// Actual input client width, published by its layout (also in headless views).
    pub input_width: Signal<f32>,
    /// The sidebar's panel, pinned chat and fold state.
    pub input_dock: Signal<nanatype_settings::InputDockLayout>,
    pub diagnostics: Signal<Arc<Vec<String>>>,
    /// Monotonic draft mutation & IME composition fence shared across routing,
    /// `DraftController`, and speech dictation.
    pub draft_fence: Signal<crate::app::draft::DraftFence>,
    /// Skin previews animate only on the Skins page.
    pub page: Signal<settings::Page>,
    /// Independent domain status signals (replacing the coarse `Status` struct).
    pub notices: Signal<Arc<Vec<Notice>>>,
    pub queued: Signal<usize>,
    pub audio_status: Signal<Arc<AudioStatusUi>>,
    pub links: Signal<Arc<LinkStatus>>,
    pub output_status: Signal<Arc<OutputStatuses>>,
    pub performance: Signal<Arc<Performance>>,
    pub skins: Signal<Arc<Vec<SkinRow>>>,
    /// The skin preview's prepared stage, kept while the page is away so
    /// coming back shows it at once.
    pub skin_preview: Signal<Option<Arc<SkinPreview>>>,
    pub sound_packs: Signal<Arc<Vec<SoundPackRow>>>,
    pub stickers: Signal<Arc<Vec<StickerRow>>>,
    pub sticker_packs: Signal<Arc<Vec<crate::stickers::PackRow>>>,
    pub telegram: Signal<Arc<crate::stickers::telegram::State>>,
    pub recording: Signal<Option<Shortcut>>,
    pub hotkeys: Signal<Arc<HashMap<GlobalAction, HotkeyState>>>,
    /// The system's text size as a factor, as last reported; `None` where it
    /// has none (macOS, Linux), which hides "Follow system" for the UI scale.
    pub system_text_scale: Signal<Option<f32>>,
    /// Whether the input window is shown by the application's presence policy.
    pub input_shown: Signal<bool>,
    /// The first-run guide's step, 0-based; kept while the user visits other
    /// pages (its "Connect OBS" goes to Output).
    pub onboard_step: Signal<u8>,
    pub settings_pulse_ms: Signal<u64>,
    /// Live chat, oldest first (capped).
    pub chat: Signal<Arc<Vec<Arc<crate::chat::ChatMessage>>>>,
    /// O(1) index of `chat` messages by `seq`.
    pub chat_index: Computed<Arc<HashMap<u64, usize>>>,
    /// The sensitive words in the draft, as the list spells them; empty
    /// while the alert is off.
    pub draft_alerts: Computed<Arc<Vec<String>>>,
    /// The chat message the next sent line answers.
    pub reply: Signal<Option<ChatRef>>,
    /// The sidebar chat's width, so its rows can lay text out to it.
    pub chat_width: Signal<f32>,
    /// Last chat action, retained while editing its reply.
    pub chat_target: Signal<Option<u64>>,
    /// The `@` / `/` list open over the editor.
    pub completion: Signal<Option<Arc<crate::completion::CompletionView>>>,
    /// Where the list shows in the input window (left, top), placed by the
    /// host from the editor's layout; none until it has been.
    pub completion_at: Signal<Option<[f32; 2]>>,
    pub(crate) completion_node: NodeRef,
    /// Actual input client height, beside `input_width`.
    pub input_height: Signal<f32>,
    /// The skin library shows cards (`true`) or the list; kept while the
    /// user visits other pages.
    pub skins_grid: Signal<bool>,
    /// The Skins page shows its skin library, a page under it, instead of
    /// the page itself; navigating to a page closes it.
    pub skins_library: Signal<bool>,
    /// Which packages the Packages page lists; kept while the user visits
    /// other pages.
    pub packages_filter: Signal<plugins::PackageFilter>,
    /// The quick input bar's line, cleared once sent or dismissed.
    pub quick_text: Signal<String>,
    /// Saved history sessions and the one open in the viewer.
    pub archive: Signal<Arc<crate::archive::View>>,
    /// Settings export, import, backup and profiles.
    pub backup: Signal<Arc<crate::app::backup::View>>,
    /// Active floating panel inside `WindowKind::InputPopup`.
    pub input_popup: Signal<InputPopupPanel>,
    /// Whether the QQ-style live chat pane is expanded above the Input composer.
    pub input_chat_open: Signal<bool>,
    /// Whether the in-window close confirmation card is open on Input.
    pub close_prompt_open: Signal<bool>,
    /// Shown when `Cmd::Send` runs while both display overlay and display output are off.
    pub input_no_output_hint: Signal<bool>,
    /// Search query in the Settings window.
    pub settings_search: Signal<String>,
    /// Active sub-tab index within a Settings section.
    pub settings_subtab: Signal<usize>,
    /// Whether the advanced settings section/drawer is expanded.
    pub settings_advanced_open: Signal<bool>,
    /// Whether the OBS/stream playbook sheet is open.
    pub playbook_open: Signal<bool>,
    /// Whether the standalone Script companion window is currently wanted open.
    pub script_window_open: Signal<bool>,
}

impl std::ops::Deref for Ui {
    type Target = Stage;
    fn deref(&self) -> &Stage {
        &self.stage
    }
}

impl Ui {
    pub fn new(settings: Arc<Settings>, skin: Arc<Skin>, locale: Locale) -> Self {
        let page = signal(settings::Page::General);
        // The guide reopens on the step it was left at.
        let onboard_step = signal(settings.general.onboarding_step);
        let settings_search = signal(String::new());
        let settings_subtab = signal(0);
        let settings_advanced_open = signal(false);
        let playbook_open = signal(false);
        let mut stage = Stage::new(settings, skin, locale);
        stage.live_preview = computed(move || {
            page.get() == settings::Page::LookPlayback
                && settings_subtab.get() == 0
                && !playbook_open.get()
                && settings_search.with(String::is_empty)
        });
        let chat = signal(Arc::new(Vec::<Arc<crate::chat::ChatMessage>>::new()));
        let chat_index = computed(move || {
            Arc::new(chat.with(|rows| rows.iter().enumerate().map(|(i, m)| (m.seq, i)).collect()))
        });
        let draft_alerts = draft_alerts(stage.settings, stage.draft);
        Self {
            stage,
            packages: signal(Arc::new(Vec::new())),
            plugin_errors: signal(Arc::new(HashMap::new())),
            plugin_activation: signal(None),
            plugin_source_trusted: signal(false),
            plugin_activation_busy: signal(false),
            plugin_activation_error: signal(None),
            speech: signal(Arc::new(crate::app::speech::State::default())),
            script: signal(None),
            script_form: signal(None),
            tts_voices: signal(Arc::new(Vec::new())),
            user_fonts: signal(Arc::new(Vec::new())),
            font_catalog: signal(Arc::new(crate::fonts::catalog(&[], &[]))),
            twitch: signal(Arc::new(crate::app::twitch::State::default())),
            chat_source: signal(Arc::new(ChatSourceUi::default())),
            obs: signal(Arc::new(crate::app::obs::State::default())),
            runtime_output_sizes: signal(RuntimeOutputSizes::default()),
            spout_plugin: signal(Arc::new(crate::services::spout_plugin::State::default())),
            #[cfg(feature = "updates")]
            update: signal(Arc::new(crate::app::update::State::default())),
            input_width: signal(crate::windows::INPUT_SIZE.0),
            input_dock: signal(nanatype_settings::InputDockLayout::default()),
            platform_tab: signal(sources::PlatformTab::ALL[0]),
            diagnostics: signal(Arc::new(Vec::new())),
            draft_fence: signal(crate::app::draft::DraftFence::default()),
            page,
            notices: signal(Arc::new(Vec::new())),
            queued: signal(0),
            audio_status: signal(Arc::new(AudioStatusUi::default())),
            links: signal(Arc::new(LinkStatus::default())),
            output_status: signal(Arc::new(OutputStatuses::default())),
            performance: signal(Arc::new(Performance::default())),
            skins: signal(Arc::new(Vec::new())),
            skin_preview: signal(None),
            sound_packs: signal(Arc::new(Vec::new())),
            stickers: signal(Arc::new(Vec::new())),
            sticker_packs: signal(Arc::new(Vec::new())),
            telegram: signal(Arc::new(Default::default())),
            recording: signal(None),
            hotkeys: signal(Arc::new(HashMap::new())),
            system_text_scale: signal(None),
            input_shown: signal(true),
            onboard_step,
            settings_pulse_ms: signal(0),
            chat,
            chat_index,
            draft_alerts,
            reply: signal(None),
            chat_width: signal(400.0),
            chat_target: signal(None),
            completion: signal(None),
            completion_at: signal(None),
            completion_node: node_ref(),
            input_height: signal(crate::windows::INPUT_SIZE.1),
            skins_grid: signal(true),
            skins_library: signal(false),
            packages_filter: signal(plugins::PackageFilter::All),
            quick_text: signal(String::new()),
            archive: signal(Arc::new(crate::archive::View::default())),
            backup: signal(Arc::new(crate::app::backup::View::default())),
            input_popup: signal(InputPopupPanel::None),
            input_chat_open: signal(false),
            close_prompt_open: signal(false),
            input_no_output_hint: signal(false),
            settings_search,
            settings_subtab,
            settings_advanced_open,
            playbook_open,
            script_window_open: signal(false),
        }
    }
}

fn picker_image_urls(entry: &nanatype_theme::SkinEntry) -> Arc<HashMap<String, String>> {
    type Cached = (Weak<Skin>, Arc<HashMap<String, String>>);
    static BUILTIN_IMAGES: LazyLock<Mutex<HashMap<String, Cached>>> =
        LazyLock::new(|| Mutex::new(HashMap::new()));
    let (Some(skin), Some(files)) = (&entry.skin, entry.files()) else {
        return Arc::default();
    };
    // Cache only immutable embedded resources. Directory edits must always
    // produce fresh content URLs, even when file length/mtime do not change.
    if entry.is_builtin() && crate::services::media::global().is_some() {
        let mut cache = BUILTIN_IMAGES.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((previous, urls)) = cache.get(&entry.id)
            && previous.upgrade().is_some_and(|s| Arc::ptr_eq(&s, skin))
        {
            return urls.clone();
        }
        let urls = Arc::new(crate::assets::skin_preview_urls(skin, files));
        cache.insert(entry.id.clone(), (Arc::downgrade(skin), urls.clone()));
        urls
    } else {
        Arc::new(crate::assets::skin_preview_urls(skin, files))
    }
}

/// The skin picker's static rows, built-ins first.
pub fn skin_rows(registry: &nanatype_theme::SkinRegistry, locale: Locale) -> Vec<SkinRow> {
    registry
        .entries()
        .iter()
        .map(|e| {
            let mut row = SkinRow {
                id: e.id.clone(),
                name: e.id.clone(),
                description: String::new(),
                dark: false,
                tags: Vec::new(),
                author: e.author.clone(),
                version: e.version.clone(),
                builtin: e.is_builtin(),
                error: e.errors.first().map(|d| d.to_string()),
                folder: match &e.origin {
                    nanatype_theme::SkinOrigin::Directory(p) => Some(p.clone()),
                    _ => None,
                },
                image_urls: picker_image_urls(e),
                accent: [0.5; 4],
                box_color: [0.5; 4],
                text_color: [0.5; 4],
                fallback_font: false,
                skin: e.prepared_skin().cloned().or_else(|| e.skin.clone()),
            };
            if let Some(s) = &e.skin {
                let b = &s.dialogue.box_;
                row.name = s.display_name(locale.tag());
                row.description = s.description(locale.tag());
                row.dark = s.chrome.appearance == nanatype_theme::Appearance::Dark;
                row.tags = (s.meta.tags.iter())
                    .filter(|t| nanatype_theme::SKIN_TAGS.contains(&t.as_str()))
                    .cloned()
                    .collect();
                row.accent = c(s.chrome.accent);
                // A gradient box shows its first stop.
                let first = b.shape.gradient.as_ref().and_then(|g| g.stops.first());
                row.box_color = c(first.map_or(b.color, |(_, col)| s.color(*col)));
                row.text_color = c(s.dialogue.text.color);
                row.fallback_font = crate::skin_theme::uses_fallback_font(s);
            }
            row
        })
        .collect()
}

pub fn sound_pack_rows(
    registry: &nanatype_theme::SkinRegistry,
    locale: Locale,
) -> Vec<SoundPackRow> {
    registry
        .sound_packs()
        .iter()
        .map(|p| SoundPackRow {
            id: p.id.clone(),
            name: nanatype_theme::localized(&p.name, locale.tag(), &p.id),
            author: p.author.clone(),
            error: p.errors.first().map(|d| d.to_string()),
            folder: match &p.origin {
                nanatype_theme::SkinOrigin::Directory(path) => Some(path.clone()),
                _ => None,
            },
        })
        .collect()
}

/// Prepare only the playing preview, preserving the active skin and the
/// other catalogue models. A row change rebuilds this one preview once.
/// The skin preview's prepared stage, and what it was prepared from: a
/// newer catalogue model or another language asks for a new one.
pub struct SkinPreview {
    pub id: String,
    pub source: Arc<Skin>,
    pub language: String,
    pub assets: Arc<preview::StageAssets>,
}

impl SkinPreview {
    /// Whether this is the stage of `row` in `language`.
    pub fn shows(&self, row: &SkinRow, language: &str) -> bool {
        self.id == row.id
            && self.language == language
            && row
                .skin
                .as_ref()
                .is_some_and(|s| Arc::ptr_eq(s, &self.source))
    }
}

/// A skin preview to prepare: what the UI thread knows, for the loading,
/// font registration and theming [`PreviewJob::run`] does on any thread.
pub struct PreviewJob {
    id: String,
    play: bool,
    effects: bool,
    materials: bool,
    row: Option<SkinRow>,
    language: String,
}

/// The fully loaded skin, with its preview images when not built in.
type LoadedPreview = (Arc<Skin>, Option<HashMap<String, String>>);

/// A prepared skin preview, for [`apply_skin_preview`] on the UI thread.
pub struct PreparedPreview {
    id: String,
    animate: bool,
    loaded: Option<LoadedPreview>,
    errors: Vec<nanatype_theme::SkinDiagnostic>,
    preview: Option<SkinPreview>,
}

impl PreviewJob {
    pub fn new(ui: Ui, id: &str, play: bool) -> Self {
        Self {
            id: id.to_owned(),
            play,
            effects: shader_effects::enabled(*ui),
            materials: materials::enabled(*ui),
            row: ui
                .skins
                .with_untracked(|rows| rows.iter().find(|r| r.id == id).cloned()),
            language: ui.locale.get_untracked().tag().to_owned(),
        }
    }

    pub fn run(self, registry: &nanatype_theme::SkinRegistry) -> PreparedPreview {
        let id = self.id.as_str();
        let catalogued = registry.entry(id).and_then(|e| e.skin.as_ref());
        // Only effects, static shader fallbacks and materials need the
        // fully loaded skin; everything else draws from the catalogue.
        let load = self.effects
            || catalogued.is_some_and(|s| s.shaders.values().any(|s| s.static_fallback))
            || (self.materials && catalogued.is_some_and(|s| !s.materials.is_empty()));
        let row_skin = self.row.as_ref().and_then(|r| r.skin.clone());
        let builtin = self.row.as_ref().is_none_or(|r| r.builtin);
        let (loaded, errors, animate) = match load.then(|| registry.load(id)) {
            None => (None, Vec::new(), false),
            Some(Err(errors)) => (None, errors, false),
            Some(Ok(loaded)) => {
                let skin = &loaded.skin;
                let animate = self.play
                    && self.effects
                    && (skin
                        .dialogue
                        .shader_effects
                        .iter()
                        .any(|e| skin.shaders.get(&e.shader).is_some_and(|s| s.animated))
                        || skin.dialogue.reveal.light.is_some()
                        || skin.entrance_needs_text_layout()
                        || skin.dialogue.reveal.scramble.is_some()
                        || skin.dialogue.decor.iter().any(|d| d.shader.is_some()));
                let urls =
                    (!builtin).then(|| crate::assets::skin_preview_urls(skin, &*loaded.files));
                (Some((loaded.skin.clone(), urls)), Vec::new(), animate)
            }
        };
        let source = loaded.as_ref().map(|(s, _)| s.clone()).or(row_skin);
        let folder = self.row.and_then(|r| r.folder);
        let preview = source.map(|source| SkinPreview {
            assets: Arc::new(preview::StageAssets::prepare(
                (*source).clone(),
                |file| {
                    folder
                        .as_ref()
                        .and_then(|dir| std::fs::read(dir.join(file)).ok())
                },
                &self.language,
            )),
            id: self.id.clone(),
            source,
            language: self.language,
        });
        PreparedPreview {
            id: self.id,
            animate,
            loaded,
            errors,
            preview,
        }
    }
}

impl PreparedPreview {
    /// Let go of a preview that was asked for again before it was ready.
    pub fn discard(self, ui: Ui) {
        if let Some((_, Some(urls))) = self.loaded {
            retire_skin_urls(ui, urls.into_values());
        }
    }
}

/// Show `prepared`: the loaded skin in its catalogue row, its stage, and
/// whether its effects play. Returns the errors loading it reported.
pub fn apply_skin_preview(
    ui: Ui,
    prepared: PreparedPreview,
) -> Result<(), Vec<nanatype_theme::SkinDiagnostic>> {
    let id = prepared.id.as_str();
    if let Some((skin, urls)) = prepared.loaded {
        // A built-in skin loads to the same model each time: leave the
        // catalogue, and the library drawn from it, alone.
        let changed = urls.is_some()
            || ui.skins.with_untracked(|rows| {
                rows.iter()
                    .find(|r| r.id == id)
                    .is_some_and(|r| !r.skin.as_ref().is_some_and(|s| Arc::ptr_eq(s, &skin)))
            });
        if changed {
            let previous = ui.skins.with_untracked(|rows| {
                rows.iter()
                    .find(|r| r.id == id)
                    .map(|r| r.image_urls.values().cloned().collect::<Vec<_>>())
                    .unwrap_or_default()
            });
            ui.skins.edit(|rows| {
                if let Some(row) = rows.iter_mut().find(|r| r.id == id) {
                    if let Some(urls) = urls {
                        row.image_urls = Arc::new(urls);
                    }
                    row.skin = Some(skin);
                }
            });
            retire_skin_urls(ui, previous);
        }
    }
    ui.shader_preview.set(prepared.animate);
    if let Some(preview) = prepared.preview {
        // Keep the stage on screen when it already shows this skin.
        let current = ui.skin_preview.with_untracked(|p| {
            p.as_ref().is_some_and(|p| {
                p.id == preview.id
                    && p.language == preview.language
                    && Arc::ptr_eq(&p.source, &preview.source)
            })
        });
        if !current {
            ui.skin_preview.set(Some(Arc::new(preview)));
        }
    }
    if prepared.errors.is_empty() {
        Ok(())
    } else {
        Err(prepared.errors)
    }
}

/// Prepare skin `id`'s preview on this thread; see [`PreviewJob`].
pub fn prepare_skin_preview(
    ui: Ui,
    registry: &nanatype_theme::SkinRegistry,
    id: &str,
    play: bool,
) -> Result<(), Vec<nanatype_theme::SkinDiagnostic>> {
    apply_skin_preview(ui, PreviewJob::new(ui, id, play).run(registry))
}

/// A character's name, or "Character n" while it has none.
pub fn character_name(ui: Ui, i: usize, c: &nanatype_settings::Character) -> String {
    let name = c.name.trim();
    if name.is_empty() {
        ui.tr("general-character-unnamed", &[("n", (i as u64 + 1).into())])
    } else {
        name.to_owned()
    }
}

pub fn retire_skin_urls(ui: Ui, previous: impl IntoIterator<Item = String>) {
    let Some(media) = crate::services::media::global() else {
        return;
    };
    let mut keep: std::collections::HashSet<String> = ui
        .asset_urls
        .with_untracked(|u| u.values().cloned().collect());
    ui.skins.with_untracked(|rows| {
        keep.extend(rows.iter().flat_map(|r| r.image_urls.values().cloned()))
    });
    ui.portraits
        .with_untracked(|urls| keep.extend(urls.values().cloned()));
    let avatars: Vec<String> = ui.settings.with_untracked(|s| {
        s.general
            .characters
            .iter()
            .filter_map(|c| c.avatar.clone())
            .collect()
    });
    for path in avatars {
        if let Some(url) = crate::services::media::url(std::path::Path::new(&path), None) {
            keep.insert(url);
        }
    }
    media.retire_urls(previous, &keep);
}

/// The sensitive words in `draft`. The word list compiles again only when
/// it (or how it matches) changes, not on every other settings edit.
fn draft_alerts(
    settings: Signal<Arc<Settings>>,
    draft: Signal<Arc<nanatype_model::Document>>,
) -> Computed<Arc<Vec<String>>> {
    use nanatype_textmatch::{Matcher, Options};
    // Settings change often (every slider step); the list itself rarely.
    let list = computed(move || {
        settings.with(|s| {
            let t = &s.text_match;
            t.alert
                .then(|| (t.alert_words.clone(), t.skip_symbols))
                .filter(|(words, _)| !words.is_empty())
        })
    });
    let matcher = computed(move || {
        Arc::new(list.with(|list| match list {
            Some((words, skip_symbols)) => Matcher::new(
                words,
                Options {
                    skip_symbols: *skip_symbols,
                },
            ),
            None => Matcher::default(),
        }))
    });
    computed(move || {
        let matcher = matcher.get();
        if matcher.is_empty() {
            return Arc::new(Vec::new());
        }
        let text = draft.with(|d| d.plain_text());
        Arc::new(
            matcher
                .found_words(&text)
                .into_iter()
                .map(str::to_owned)
                .collect(),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::Performance;
    use nanatype_scheduling::GpuChoice;

    #[test]
    fn multi_gpu_integrated_requires_integrated_and_multiple_adapters() {
        let mut perf = Performance {
            gpu_integrated: true,
            gpu: GpuChoice {
                adapters: vec!["Intel(R) UHD Graphics".into()],
                ..Default::default()
            },
            ..Default::default()
        };
        assert!(!perf.multi_gpu_integrated());

        perf.gpu.adapters.push("NVIDIA GeForce RTX 4060".into());
        assert!(perf.multi_gpu_integrated());

        perf.gpu_integrated = false;
        assert!(!perf.multi_gpu_integrated());
    }
}
