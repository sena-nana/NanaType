//! Views. Every window reads the same [`Ui`] signals, so the input preview,
//! the typewriter and the history list always agree on how a line looks.

pub mod avatar;
pub mod bilibili;
pub mod controls;
pub mod danmaku;
pub mod dialogue;
pub mod editor_view;
mod effect_uniforms;
mod effects;
pub mod empty_state;
pub mod feedback;
mod handwriting;
pub mod history;
pub mod input;
pub mod kit;
pub mod link_text;
pub mod materials;
pub mod motion;
pub mod overflow;
pub mod param_controls;
pub mod pipeline;
pub mod playbook;
pub mod plugin_view;
pub mod plugins;
pub mod preview;
pub mod quick;
pub mod quote;
pub mod rich;
pub mod scene;
pub mod settings;
pub mod shader_effects;
mod shader_guard;
pub mod sources;
pub(crate) mod speech;
pub mod stage;
pub mod state;
pub mod surface;
pub mod sweep;
pub mod text_light;
pub mod text_scramble;
pub mod tray_hint;
pub mod twitch;

pub use stage::{
    I18N, MONO, SceneFrameDemand, Stage, c, collect_effect_garbage, mono, restyle, settle_effects,
    tnum,
};
pub use state::{ChatUi, InputUi, MediaUi, OnboardingUi, PluginsUi, SettingsUi, StatusUi, Ui};

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, Weak};

use crate::i18n::Locale;
use nana_ui::runtime::view::Signal;
use nanatype_blive::BliveStatus;
use nanatype_settings::CloseAction;
use nanatype_theme::Skin;

use crate::msg::{Msg, WindowMsg};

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
    pub cpu: crate::scheduling::Status,
    /// The GPUs on offer and the choice startup handed the renderer.
    pub gpu: crate::scheduling::GpuChoice,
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
pub fn problem_text(ui: Ui, problem: &crate::scheduling::Problem) -> String {
    use crate::scheduling::Problem;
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

/// Active floating panel inside the Input Workbench (anchored [`Popover`]s
/// or the modal [`Dialog`] for [`Self::Playbook`]).
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum InputPopupPanel {
    #[default]
    None = 0,
    Stickers = 1,
    Phrases = 2,
    Effects = 3,
    VoiceOptions = 4,
    Color = 5,
    Size = 6,
    Font = 7,
    Align = 8,
    Stroke = 9,
    Ruby = 10,
    CheatSheet = 11,
    MoreTools = 12,
    Appearance = 13,
    Output = 14,
    QuickSettings = 15,
    Mode = 16,
    Character = 17,
    Playbook = 18,
    ChatFilter = 19,
    Lyrics = 20,
}

impl InputPopupPanel {
    pub(crate) const ALL: [Self; 21] = [
        Self::None,
        Self::Stickers,
        Self::Phrases,
        Self::Effects,
        Self::VoiceOptions,
        Self::Color,
        Self::Size,
        Self::Font,
        Self::Align,
        Self::Stroke,
        Self::Ruby,
        Self::CheatSheet,
        Self::MoreTools,
        Self::Appearance,
        Self::Output,
        Self::QuickSettings,
        Self::Mode,
        Self::Character,
        Self::Playbook,
        Self::ChatFilter,
        Self::Lyrics,
    ];

    pub const fn is_open(self) -> bool {
        !matches!(self, Self::None)
    }

    /// Show this panel in the Input Workbench; [`Self::None`] closes it.
    pub fn show<V: nana_ui::runtime::View>(self, cx: &mut nana_ui::runtime::ViewContext<'_, V>) {
        cx.dispatch_program_all(self.show_msg());
    }

    /// Record onboarding progress for panel-driven authoring tools.
    pub fn mark_onboard_panel(self, ui: Ui) {
        let bit = match self {
            Self::Stickers
            | Self::Phrases
            | Self::Effects
            | Self::VoiceOptions
            | Self::Playbook => 1 << 3,
            _ => 0,
        };
        if bit != 0 {
            let next = ui.onboarding.completed.get_untracked() | bit;
            ui.onboarding.completed.set_if_changed(next);
        }
    }

    /// [`Self::show`] for a caller that sends the message itself.
    pub fn show_msg(self) -> Msg {
        Msg::Window(WindowMsg::SetInputPopup(self))
    }

    /// Show this panel, or close the popup when it is the one shown.
    pub fn toggle<V: nana_ui::runtime::View>(
        self,
        ui: Ui,
        cx: &mut nana_ui::runtime::ViewContext<'_, V>,
    ) {
        self.toggled(ui).show(cx);
    }

    /// What toggling this panel shows: it, or nothing when it is the one
    /// shown.
    pub fn toggled(self, ui: Ui) -> Self {
        if ui.input.popup.get_untracked() == self {
            Self::None
        } else {
            self
        }
    }

    /// Logical `(width, max_height)` for each floating popup mode at `1.0x` zoom.
    pub const fn size(self) -> (f32, f32) {
        match self {
            Self::Stickers | Self::Phrases | Self::Effects | Self::None => (460.0, 320.0),
            Self::VoiceOptions => (320.0, 240.0),
            Self::Color => (260.0, 270.0),
            Self::Size => (280.0, 360.0),
            Self::Font => (300.0, 320.0),
            Self::Align => (220.0, 230.0),
            Self::Stroke => (280.0, 200.0),
            Self::Ruby => (280.0, 160.0),
            Self::CheatSheet => (680.0, 380.0),
            Self::MoreTools => (240.0, 400.0),
            Self::Appearance => (600.0, 460.0),
            Self::Output => (460.0, 496.0),
            Self::QuickSettings => (440.0, 460.0),
            Self::Mode => (340.0, 260.0),
            Self::Character => (340.0, 420.0),
            Self::Playbook => (540.0, 420.0),
            Self::ChatFilter => (320.0, 176.0),
            Self::Lyrics => (380.0, 440.0),
        }
    }
}

/// Active floating panel inside the Input Workbench.
pub fn effective_input_popup(ui: Ui) -> InputPopupPanel {
    ui.input.popup.get()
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

fn picker_image_urls(entry: &nanatype_theme::SkinEntry) -> Arc<HashMap<String, String>> {
    type Cached = (Weak<Skin>, Arc<HashMap<String, String>>);
    static BUILTIN_IMAGES: LazyLock<Mutex<HashMap<String, Cached>>> =
        LazyLock::new(|| Mutex::new(HashMap::new()));
    let (Some(skin), Some(files)) = (&entry.skin, entry.files()) else {
        return Arc::default();
    };
    // Cache only immutable embedded resources. Directory edits must always
    // produce fresh content URLs, even when file length/mtime do not change.
    if entry.is_builtin() && crate::media::global().is_some() {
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
                .media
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
            || ui.media.skins.with_untracked(|rows| {
                rows.iter()
                    .find(|r| r.id == id)
                    .is_some_and(|r| !r.skin.as_ref().is_some_and(|s| Arc::ptr_eq(s, &skin)))
            });
        if changed {
            let previous = ui.media.skins.with_untracked(|rows| {
                rows.iter()
                    .find(|r| r.id == id)
                    .map(|r| r.image_urls.values().cloned().collect::<Vec<_>>())
                    .unwrap_or_default()
            });
            ui.media.skins.edit(|rows| {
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
        let current = ui.media.skin_preview.with_untracked(|p| {
            p.as_ref().is_some_and(|p| {
                p.id == preview.id
                    && p.language == preview.language
                    && Arc::ptr_eq(&p.source, &preview.source)
            })
        });
        if !current {
            ui.media.skin_preview.set(Some(Arc::new(preview)));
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
    let Some(media) = crate::media::global() else {
        return;
    };
    let mut keep: std::collections::HashSet<String> = ui
        .asset_urls
        .with_untracked(|u| u.values().cloned().collect());
    ui.media.skins.with_untracked(|rows| {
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
        if let Some(url) = crate::media::url(std::path::Path::new(&path), None) {
            keep.insert(url);
        }
    }
    media.retire_urls(previous, &keep);
}

#[cfg(test)]
mod tests {
    use super::Performance;
    use crate::scheduling::GpuChoice;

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
