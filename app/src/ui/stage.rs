//! Shared skin and dialogue views. Every skin surface reads the same [`Stage`]
//! signals, so the input preview, the typewriter and the history list always
//! agree on how a line looks.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, LazyLock};

use crate::i18n::{Arg, I18n, Locale};
use nana_ui::runtime::view::{
    Computed, Const, NodeRef, Signal, computed, constant, node_ref, signal,
};
use nanatype_core::{DisplayView, HistoryRow};
use nanatype_model::{Document, Entrance, EntranceKind};
use nanatype_settings::Settings;
use nanatype_skin::PreparedSkin;
use nanatype_template::TemplateSpec;

use crate::canvas::Canvas;

/// Every UI string in NanaType.
pub static I18N: LazyLock<I18n> = LazyLock::new(I18n::new);

/// The mono type role: text typed literally (markup source, ports, OSC
/// addresses, hex colours), so `[b]`, `0` and `O` read as written.
pub const MONO: &str = "Cascadia Mono, Consolas, JetBrains Mono, monospace";

/// Tabular figures (`tnum`), for numbers that change in place (fields,
/// slider readouts, counts and times) so the digits do not jitter.
pub fn tnum(l: &mut nana_ui_core::LayoutStyle) {
    l.text_ext.font_features = Some(vec![nana_ui_core::FontFeatureSetting::new(*b"tnum", 1)]);
}

/// [`MONO`] with tabular figures, for a field holding a literal value.
pub fn mono(l: &mut nana_ui_core::LayoutStyle) {
    l.text_ext.font_family = Some(MONO.into());
    tnum(l);
}

/// Frame scheduling demand reported by a scene (`dialogue` or `history`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SceneFrameDemand {
    /// Whether the scene's animation clock must advance on this frame.
    pub tick_clock: bool,
    /// Whether visual-only render effects need frames even when the scene's own
    /// clock does not advance.
    pub render_only: bool,
    /// Earliest scheduled wakeup timestamp on the host monotonic clock (ms).
    pub next_at: Option<u64>,
}

pub type CustomSkinAssets = (Arc<PreparedSkin>, Arc<HashMap<String, String>>);
pub type CustomOverlaySkins = HashMap<String, CustomSkinAssets>;
pub type PluginStateMap = BTreeMap<(String, String), Signal<super::scene::BindingValue>>;
pub type PluginCanvasMap = BTreeMap<(String, String), Signal<Arc<nanatype_plugins::CanvasBuffer>>>;

/// What the skin renderer reads. `Copy`: views capture it freely.
///
/// The app keeps one for its windows; the skin preview builds a private one
/// per sample, so a preview never writes the live draft, history or display.
#[derive(Clone, Copy)]
pub struct Stage {
    pub speaker: Signal<nanatype_model::Speaker>,
    pub locale: Signal<Locale>,
    pub settings: Signal<Arc<Settings>>,
    /// Unsaved personalization fields of the skin previews, by skin id.
    pub skin_drafts: Signal<HashMap<String, super::preview::Draft>>,
    pub display_canvas: Canvas,
    pub log_canvas: Canvas,
    pub history_width: Signal<f32>,
    pub history_height: Signal<f32>,
    pub danmaku_width: Signal<f32>,
    pub danmaku_height: Signal<f32>,
    pub skin: Signal<Arc<PreparedSkin>>,
    /// Resolved application appearance, independent of the selected skin.
    pub chrome_dark: Signal<bool>,
    /// Accent colour palette of the application's own windows.
    pub chrome_accent: Signal<nanatype_settings::ChromeAccent>,
    /// The application's own windows paint in high contrast (never a skin).
    pub chrome_contrast: Signal<bool>,
    pub display: Signal<Arc<DisplayView>>,
    /// Owned per-track presence/exit state for `display` (pure reactive reads).
    pub track: super::dialogue::DisplayTrackState,
    /// A private display snapshot used by isolated skin previews. It keeps
    /// the preview on the same dialogue renderer without touching the live
    /// typewriter state.
    pub preview_display: Signal<Arc<DisplayView>>,
    /// How long the preview sample's text exit runs, in milliseconds. Zero
    /// means the line clears without a disappearance.
    pub preview_text_exit_ms: Signal<u16>,
    /// Speaker label used by the isolated display preview.
    pub preview_name: Signal<String>,
    /// Animation clock (ms); advanced every frame while something moves.
    pub now: Signal<u64>,
    /// History-sample playback: messages revealed, and the wall time of the
    /// latest step. A zero time means playback has not started.
    pub preview_playback: Signal<(u64, u64)>,
    pub history_now: Signal<u64>,
    pub history: Signal<Arc<Vec<Arc<HistoryRow>>>>,
    /// Reactive row source read by the history renderer (equals `history` in the
    /// app, or a `Computed` playback view in previews).
    pub history_rows: Computed<Arc<Vec<Arc<HistoryRow>>>>,
    /// The history window's search: `None` while folded away. It filters
    /// that window only, and only while [`history::search_allowed`].
    pub history_search: Signal<Option<String>>,
    /// The search field, which takes the caret as it unfolds.
    pub history_search_field: NodeRef,
    pub history_index: Computed<Arc<HashMap<u64, usize>>>,
    pub danmaku_now: Signal<u64>,
    pub danmaku: Signal<Arc<Vec<Arc<HistoryRow>>>>,
    pub danmaku_rows: Computed<Arc<Vec<Arc<HistoryRow>>>>,
    pub danmaku_search: Signal<Option<String>>,
    pub danmaku_search_field: NodeRef,
    pub danmaku_index: Computed<Arc<HashMap<u64, usize>>>,
    /// The draft being typed, and the editor around it.
    pub draft: Signal<Arc<Document>>,
    /// The rich editor's document, as the program last set or received it.
    pub editor_value: Signal<nana_ui_core::RichText>,
    /// Suppress the native text-only intermediate of a rich-fragment insertion.
    pub editor_transaction: Signal<bool>,
    /// An IME composition is open in the draft; its preedit is not in `draft`.
    pub composing: Signal<bool>,
    /// Attributes at the editor's selection (toolbar pressed states).
    pub sel_attrs: Signal<nana_ui::runtime::RichSelectionAttrs>,
    /// Asset reference → `file://` URL, for documents' atoms.
    pub asset_urls: Signal<Arc<HashMap<String, String>>>,
    /// Portrait variant → `file://` URL for the active skin.
    pub portraits: Signal<Arc<HashMap<String, String>>>,
    /// Motion is reduced by the app's reduce-motion setting.
    pub reduced_motion: Signal<bool>,
    pub shader_preview: Signal<bool>,
    /// Skin previews are on screen, so their effects may animate (derived from
    /// what the open windows show).
    pub live_preview: Computed<bool>,
    /// Advances when background layout materials finish (stroke-time maps).
    pub layout_epoch: Signal<u64>,
    /// Advances when shader policy state changes (disabled, throttled, retried).
    pub shader_epoch: Signal<u64>,
    /// The typewriter's text node and the box it is clipped to, read back by
    /// the host to follow long text.
    pub text_node: NodeRef,
    pub text_port: NodeRef,
    /// How far the typewriter's text is scrolled up, and slid back along a
    /// ticker's line (logical px).
    pub text_scroll: Signal<super::overflow::Scroll>,
    pub display_size: Signal<[f32; 2]>,
    pub text_area_height: Signal<f32>,
    /// Independent display track signals for the Lyrics window (`Canvas::Lyrics`).
    pub lyrics_skin: Signal<Arc<PreparedSkin>>,
    pub lyrics_urls: Signal<Arc<HashMap<String, String>>>,
    pub lyrics_display: Signal<Arc<DisplayView>>,
    pub lyrics_track: super::dialogue::DisplayTrackState,
    pub lyrics_now: Signal<u64>,
    pub lyrics_size: Signal<[f32; 2]>,
    pub lyrics_text_area_height: Signal<f32>,
    pub lyrics_text_node: NodeRef,
    pub lyrics_text_port: NodeRef,
    pub lyrics_text_scroll: Signal<super::overflow::Scroll>,
    /// Per-custom-overlay resolved skins & URLs (`id` -> `(skin, asset_urls)`).
    pub custom_overlay_skins: Signal<Arc<CustomOverlaySkins>>,
    /// Last measured logical sizes for open dynamic custom overlays.
    pub custom_overlay_sizes: Signal<Arc<HashMap<String, [f32; 2]>>>,
    /// Live media & lyrics data contexts for universal scene templates.
    pub media_scene: Signal<Arc<super::scene::MediaSceneState>>,
    pub lyrics_scene: Signal<Arc<super::scene::LyricsSceneState>>,
    /// Live chat digest and wall clock for `chat.*` / `clock.*` bindings.
    pub chat_scene: Signal<Arc<super::scene::ChatSceneState>>,
    pub clock_scene: Signal<super::scene::ClockSceneState>,
    /// Merged scene templates from enabled external template packages.
    pub external_templates: Signal<Arc<BTreeMap<String, TemplateSpec>>>,
    /// Template ID -> owning package ID for external templates (`state.*` / `NanaCanvas`).
    pub external_template_owners: Signal<Arc<BTreeMap<String, String>>>,
    /// Fine-grained per-field reactive state signals for scripted `.vue` packages (`(package_id, key)`).
    pub plugin_state: Const<Arc<std::sync::Mutex<PluginStateMap>>>,
    /// Fine-grained per-canvas draw buffers for scripted `.vue` packages (`(package_id, canvas_id)`).
    pub plugin_canvases: Const<Arc<std::sync::Mutex<PluginCanvasMap>>>,
    /// Declared local commands for running scripted `.vue` packages (`package_id -> commands`).
    pub plugin_commands: Signal<Arc<BTreeMap<String, Vec<nanatype_plugins::PluginCommand>>>>,
}

/// Logical display/typewriter signals slice of [`Stage`].
#[derive(Clone, Copy)]
pub struct DisplayStage {
    pub canvas: Canvas,
    pub skin: Signal<Arc<PreparedSkin>>,
    pub display: Signal<Arc<DisplayView>>,
    pub track: super::dialogue::DisplayTrackState,
    pub now: Signal<u64>,
    pub size: Signal<[f32; 2]>,
    pub text_area_height: Signal<f32>,
    pub text_node: NodeRef,
    pub text_port: NodeRef,
    pub text_scroll: Signal<super::overflow::Scroll>,
    pub asset_urls: Signal<Arc<HashMap<String, String>>>,
    pub portraits: Signal<Arc<HashMap<String, String>>>,
}

/// Logical history/danmaku log signals slice of [`Stage`].
#[derive(Clone, Copy)]
pub struct LogStage {
    pub canvas: Canvas,
    pub width: Signal<f32>,
    pub height: Signal<f32>,
    pub now: Signal<u64>,
    pub rows_raw: Signal<Arc<Vec<Arc<HistoryRow>>>>,
    pub rows: Computed<Arc<Vec<Arc<HistoryRow>>>>,
    pub search: Signal<Option<String>>,
    pub search_field: NodeRef,
    pub index: Computed<Arc<HashMap<u64, usize>>>,
}

/// Logical lyrics-window signals slice of [`Stage`].
#[derive(Clone, Copy)]
pub struct LyricsStage {
    pub skin: Signal<Arc<PreparedSkin>>,
    pub urls: Signal<Arc<HashMap<String, String>>>,
    pub display: Signal<Arc<DisplayView>>,
    pub track: super::dialogue::DisplayTrackState,
    pub now: Signal<u64>,
    pub size: Signal<[f32; 2]>,
    pub text_area_height: Signal<f32>,
    pub text_node: NodeRef,
    pub text_port: NodeRef,
    pub text_scroll: Signal<super::overflow::Scroll>,
}

/// Logical editor-state slice of [`Stage`].
#[derive(Clone, Copy)]
pub struct EditorStage {
    pub draft: Signal<Arc<Document>>,
    pub value: Signal<nana_ui_core::RichText>,
    pub transaction: Signal<bool>,
    pub composing: Signal<bool>,
    pub sel_attrs: Signal<nana_ui::runtime::RichSelectionAttrs>,
}

/// Logical scene-binding / custom-overlay slice of [`Stage`].
#[derive(Clone, Copy)]
pub struct SceneStage {
    pub custom_overlay_skins: Signal<Arc<CustomOverlaySkins>>,
    pub custom_overlay_sizes: Signal<Arc<HashMap<String, [f32; 2]>>>,
    pub media_scene: Signal<Arc<super::scene::MediaSceneState>>,
    pub lyrics_scene: Signal<Arc<super::scene::LyricsSceneState>>,
    pub chat_scene: Signal<Arc<super::scene::ChatSceneState>>,
    pub clock_scene: Signal<super::scene::ClockSceneState>,
    pub external_templates: Signal<Arc<BTreeMap<String, TemplateSpec>>>,
    pub external_template_owners: Signal<Arc<BTreeMap<String, String>>>,
}

/// Logical application-chrome & global reactive config slice of [`Stage`].
#[derive(Clone, Copy)]
pub struct ChromeStage {
    pub locale: Signal<Locale>,
    pub settings: Signal<Arc<Settings>>,
    pub speaker: Signal<nanatype_model::Speaker>,
    pub chrome_dark: Signal<bool>,
    pub chrome_accent: Signal<nanatype_settings::ChromeAccent>,
    pub chrome_contrast: Signal<bool>,
    pub reduced_motion: Signal<bool>,
    pub shader_preview: Signal<bool>,
    pub live_preview: Computed<bool>,
    pub layout_epoch: Signal<u64>,
    pub shader_epoch: Signal<u64>,
}

/// Logical skin-preview slice of [`Stage`].
#[derive(Clone, Copy)]
pub struct PreviewStage {
    pub skin_drafts: Signal<HashMap<String, super::preview::Draft>>,
    pub display: Signal<Arc<DisplayView>>,
    pub text_exit_ms: Signal<u16>,
    pub name: Signal<String>,
    pub playback: Signal<(u64, u64)>,
}

/// Logical plugin-runtime slice of [`Stage`].
#[derive(Clone, Copy)]
pub struct PluginStage {
    pub state: Const<Arc<std::sync::Mutex<PluginStateMap>>>,
    pub canvases: Const<Arc<std::sync::Mutex<PluginCanvasMap>>>,
    pub commands: Signal<Arc<BTreeMap<String, Vec<nanatype_plugins::PluginCommand>>>>,
}

impl ChromeStage {
    /// How the application's own chrome paints now (tracked): its colours.
    pub fn chrome(self) -> super::kit::theme::Chrome {
        super::kit::theme::Chrome {
            dark: self.chrome_dark.get(),
            accent: self.chrome_accent.get(),
            high_contrast: self.chrome_contrast.get(),
        }
    }

    /// [`Self::chrome`], untracked.
    pub fn chrome_untracked(self) -> super::kit::theme::Chrome {
        super::kit::theme::Chrome {
            dark: self.chrome_dark.get_untracked(),
            accent: self.chrome_accent.get_untracked(),
            high_contrast: self.chrome_contrast.get_untracked(),
        }
    }

    /// A string that follows the language setting.
    pub fn t(self, key: &'static str) -> impl Fn() -> String + Send + 'static {
        let locale = self.locale;
        move || I18N.t_in(locale.get(), key)
    }

    pub fn now_t(self, key: &str) -> String {
        I18N.t_in(self.locale.get_untracked(), key)
    }

    pub fn tr(self, key: &str, args: &[(&str, Arg<'_>)]) -> String {
        I18N.tr_in(self.locale.get(), key, args)
    }
}

impl PluginStage {
    /// Return (or lazily create) the per-field reactive signal for `(package, key)`.
    pub fn state_signal(&self, package: &str, key: &str) -> Signal<super::scene::BindingValue> {
        self.state.with(|map| {
            let mut guard = map.lock().unwrap_or_else(|e| e.into_inner());
            *guard
                .entry((package.to_owned(), key.to_owned()))
                .or_insert_with(|| signal(super::scene::BindingValue::None))
        })
    }

    /// Update a single `(package, key)` reactive state signal without invalidating other fields.
    pub fn set_state(&self, package: &str, key: &str, value: super::scene::BindingValue) {
        let sig = self.state_signal(package, key);
        sig.set_if_changed(value);
    }

    /// Reset all reactive `state.*` entries belonging to `package` in place.
    ///
    /// Keeps existing `Signal` handles in the map so already-mounted overlays
    /// continue receiving updates if the plugin restarts.
    pub fn clear_state(&self, package: &str) {
        let signals: Vec<Signal<super::scene::BindingValue>> = self.state.with(|map| {
            let guard = map.lock().unwrap_or_else(|e| e.into_inner());
            guard
                .iter()
                .filter(|((pkg, _), _)| pkg == package)
                .map(|(_, sig)| *sig)
                .collect()
        });
        for sig in signals {
            sig.set_if_changed(super::scene::BindingValue::None);
        }
    }

    /// Return (or lazily create) the per-canvas reactive signal for `(package, canvas_id)`.
    pub fn canvas_signal(
        &self,
        package: &str,
        canvas_id: &str,
    ) -> Signal<Arc<nanatype_plugins::CanvasBuffer>> {
        self.canvases.with(|map| {
            let mut guard = map.lock().unwrap_or_else(|e| e.into_inner());
            *guard
                .entry((package.to_owned(), canvas_id.to_owned()))
                .or_insert_with(|| {
                    signal(Arc::new(nanatype_plugins::CanvasBuffer {
                        id: canvas_id.to_owned(),
                        width: 0.0,
                        height: 0.0,
                        commands: Vec::new(),
                    }))
                })
        })
    }

    /// Update a single `(package, canvas_id)` draw buffer signal without invalidating siblings.
    pub fn set_canvas(&self, package: &str, buffer: nanatype_plugins::CanvasBuffer) {
        let sig = self.canvas_signal(package, &buffer.id);
        sig.set_if_changed(Arc::new(buffer));
    }

    /// Reset all `NanaCanvas` draw command buffers belonging to `package` in place.
    ///
    /// Keeps existing `Signal` handles in the map so already-mounted overlays
    /// continue receiving updates if the plugin restarts.
    pub fn clear_canvases(&self, package: &str) {
        let entries: Vec<(String, Signal<Arc<nanatype_plugins::CanvasBuffer>>)> =
            self.canvases.with(|map| {
                let guard = map.lock().unwrap_or_else(|e| e.into_inner());
                guard
                    .iter()
                    .filter(|((pkg, _), _)| pkg == package)
                    .map(|((_, id), sig)| (id.clone(), *sig))
                    .collect()
            });
        for (id, sig) in entries {
            sig.set_if_changed(Arc::new(nanatype_plugins::CanvasBuffer {
                id,
                width: 0.0,
                height: 0.0,
                commands: Vec::new(),
            }));
        }
    }

    /// Reset and remove all `state.*`, `NanaCanvas`, and command entries belonging
    /// to `package` when the package is uninstalled or removed.
    pub fn prune_package(&self, package: &str) {
        let state_signals: Vec<Signal<super::scene::BindingValue>> = self.state.with(|map| {
            let mut guard = map.lock().unwrap_or_else(|e| e.into_inner());
            let keys: Vec<(String, String)> = guard
                .keys()
                .filter(|(pkg, _)| pkg == package)
                .cloned()
                .collect();
            keys.into_iter().filter_map(|k| guard.remove(&k)).collect()
        });
        for sig in state_signals {
            sig.set_if_changed(super::scene::BindingValue::None);
        }

        let canvas_entries: Vec<(String, Signal<Arc<nanatype_plugins::CanvasBuffer>>)> =
            self.canvases.with(|map| {
                let mut guard = map.lock().unwrap_or_else(|e| e.into_inner());
                let keys: Vec<(String, String)> = guard
                    .keys()
                    .filter(|(pkg, _)| pkg == package)
                    .cloned()
                    .collect();
                keys.into_iter()
                    .filter_map(|k| {
                        let sig = guard.remove(&k)?;
                        Some((k.1, sig))
                    })
                    .collect()
            });
        for (id, sig) in canvas_entries {
            sig.set_if_changed(Arc::new(nanatype_plugins::CanvasBuffer {
                id,
                width: 0.0,
                height: 0.0,
                commands: Vec::new(),
            }));
        }

        super::EditShared::edit(&self.commands, |cmds| {
            cmds.remove(package);
        });
    }
}

impl LyricsStage {
    /// View this lyrics stage as a [`DisplayStage`] sharing the supplied portrait map.
    pub const fn as_display_stage(
        self,
        portraits: Signal<Arc<HashMap<String, String>>>,
    ) -> DisplayStage {
        DisplayStage {
            canvas: Canvas::Lyrics,
            skin: self.skin,
            display: self.display,
            track: self.track,
            now: self.now,
            size: self.size,
            text_area_height: self.text_area_height,
            text_node: self.text_node,
            text_port: self.text_port,
            text_scroll: self.text_scroll,
            asset_urls: self.urls,
            portraits,
        }
    }
}

impl DisplayStage {
    pub fn vertical_text(self, chrome: ChromeStage) -> bool {
        self.skin
            .with(|skin| chrome.settings.with(|s| self.canvas.vertical_text(s, skin)))
    }

    pub fn canvas_size(
        self,
        scene: SceneStage,
        chrome: ChromeStage,
        skin: &PreparedSkin,
    ) -> [f32; 2] {
        let size = self.size.get();
        if size[0] > 0.0 && size[1] > 0.0 {
            return size;
        }
        let (w, h) = scene.external_templates.with_untracked(|ext| {
            crate::canvas::size_of_with_templates(
                self.canvas,
                skin,
                &chrome.settings.get(),
                Some(&**ext),
            )
        });
        [w, h]
    }
}

impl SceneStage {
    /// The resolved template `canvas` renders for `skin` (see [`Canvas::template`]).
    pub fn resolve_canvas_template(
        self,
        chrome: ChromeStage,
        canvas: Canvas,
        skin: &PreparedSkin,
    ) -> (String, Arc<TemplateSpec>) {
        let (id, spec, _) = self.resolve_canvas_template_with_owner(chrome, canvas, skin);
        (id, spec)
    }

    /// Resolve `canvas`'s active template together with the script-owning package
    /// (`None` when the resolved template is built-in or owns no runtime script).
    pub fn resolve_canvas_template_with_owner(
        self,
        chrome: ChromeStage,
        canvas: Canvas,
        skin: &PreparedSkin,
    ) -> (String, Arc<TemplateSpec>, Option<String>) {
        let external = self.external_templates.get();
        let owners = self.external_template_owners.get();
        chrome.settings.with_untracked(|s| {
            let resolved = canvas.template_with_owners(s, skin, Some(&*external), Some(&*owners));
            let owner = Self::script_package_for_resolved(skin, &resolved, &owners);
            (resolved.id, Arc::new(resolved.spec.clone()), owner)
        })
    }

    pub fn script_package_for_resolved(
        skin: &PreparedSkin,
        resolved: &nanatype_template::ResolvedTemplate<'_>,
        external_owners: &BTreeMap<String, String>,
    ) -> Option<String> {
        let owner = resolved.owner_package.as_ref()?;
        if !matches!(
            resolved.spec.script,
            nanatype_template::ScriptArtifact::None
        ) {
            return Some(owner.clone());
        }
        if owner == &skin.meta.id
            && skin
                .templates
                .values()
                .any(|t| !matches!(t.script, nanatype_template::ScriptArtifact::None))
        {
            return Some(owner.clone());
        }
        external_owners
            .get(&resolved.id)
            .filter(|o| *o == owner)
            .cloned()
    }

    pub fn script_package_for(self, skin: &PreparedSkin, template_id: &str) -> Option<String> {
        if let Some(spec) = skin.template_override(template_id) {
            if !matches!(spec.script, nanatype_template::ScriptArtifact::None) {
                return Some(skin.meta.id.clone());
            }
            return self
                .external_template_owners
                .with_untracked(|owners| owners.get(template_id).cloned())
                .filter(|owner| owner == &skin.meta.id);
        }
        self.external_template_owners
            .with_untracked(|owners| owners.get(template_id).cloned())
    }
}

impl Stage {
    pub fn new(settings: Arc<Settings>, skin: Arc<PreparedSkin>, locale: Locale) -> Self {
        let entrance = Entrance {
            kind: EntranceKind::None,
            ms: 0,
        };
        let history = signal(Arc::new(Vec::<Arc<HistoryRow>>::new()));
        let history_rows = computed(move || history.get());
        let history_index = computed(move || {
            Arc::new(
                history_rows
                    .with(|rows| rows.iter().enumerate().map(|(i, r)| (r.key, i)).collect()),
            )
        });
        let danmaku = signal(Arc::new(Vec::<Arc<HistoryRow>>::new()));
        let danmaku_rows = computed(move || danmaku.get());
        let danmaku_index = computed(move || {
            Arc::new(
                danmaku_rows
                    .with(|rows| rows.iter().enumerate().map(|(i, r)| (r.key, i)).collect()),
            )
        });
        let speaker = settings.general.active_character().speaker();
        let preview_name = speaker.name.clone();
        let entrance_view = Arc::new(DisplayView::empty(entrance));
        let track = super::dialogue::DisplayTrackState::new(entrance_view.clone());
        let lyrics_view = Arc::new(DisplayView::empty(entrance));
        let lyrics_track = super::dialogue::DisplayTrackState::new(lyrics_view.clone());
        Self {
            speaker: signal(speaker),
            chrome_dark: signal(crate::skin_theme::dark_mode(
                settings.accessibility.chrome,
                false,
            )),
            chrome_accent: signal(settings.accessibility.accent),
            chrome_contrast: signal(settings.accessibility.high_contrast(false)),
            locale: signal(locale),
            settings: signal(settings),
            skin_drafts: signal(HashMap::new()),
            display_canvas: Canvas::Display,
            log_canvas: Canvas::History,
            history_width: signal(0.0),
            history_height: signal(0.0),
            danmaku_width: signal(0.0),
            danmaku_height: signal(0.0),
            skin: signal(skin.clone()),
            display: signal(entrance_view),
            track,
            preview_display: signal(Arc::new(DisplayView::empty(entrance))),
            preview_text_exit_ms: signal(0),
            preview_name: signal(preview_name),
            now: signal(crate::clock::now_ms()),
            preview_playback: signal((0, 0)),
            history_now: signal(crate::clock::now_ms()),
            history,
            history_rows,
            history_search: signal(None),
            history_search_field: node_ref(),
            history_index,
            danmaku_now: signal(crate::clock::now_ms()),
            danmaku,
            danmaku_rows,
            danmaku_search: signal(None),
            danmaku_search_field: node_ref(),
            danmaku_index,
            draft: signal(Arc::new(Document::new())),
            editor_value: signal(nana_ui_core::RichText::new("")),
            editor_transaction: signal(false),
            composing: signal(false),
            sel_attrs: signal(nana_ui::runtime::RichSelectionAttrs::default()),
            asset_urls: signal(Arc::new(HashMap::new())),
            portraits: signal(Arc::new(HashMap::new())),
            reduced_motion: signal(false),
            shader_preview: signal(false),
            live_preview: computed(|| false),
            layout_epoch: signal(0),
            shader_epoch: signal(super::shader_effects::policy_epoch()),
            text_node: node_ref(),
            text_port: node_ref(),
            text_scroll: signal(super::overflow::Scroll::default()),
            display_size: signal([0.0; 2]),
            text_area_height: signal(0.),
            lyrics_skin: signal(skin),
            lyrics_urls: signal(Arc::new(HashMap::new())),
            lyrics_display: signal(lyrics_view),
            lyrics_track,
            lyrics_now: signal(crate::clock::now_ms()),
            lyrics_size: signal([0.0; 2]),
            lyrics_text_area_height: signal(0.),
            lyrics_text_node: node_ref(),
            lyrics_text_port: node_ref(),
            lyrics_text_scroll: signal(super::overflow::Scroll::default()),
            custom_overlay_skins: signal(Arc::new(HashMap::new())),
            custom_overlay_sizes: signal(Arc::new(HashMap::new())),
            media_scene: signal(Arc::new(super::scene::MediaSceneState::default())),
            lyrics_scene: signal(Arc::new(super::scene::LyricsSceneState::default())),
            chat_scene: signal(Arc::new(super::scene::ChatSceneState::default())),
            clock_scene: signal(super::scene::ClockSceneState::now()),
            external_templates: signal(Arc::new(BTreeMap::new())),
            external_template_owners: signal(Arc::new(BTreeMap::new())),
            plugin_state: constant(Arc::new(std::sync::Mutex::new(BTreeMap::new()))),
            plugin_canvases: constant(Arc::new(std::sync::Mutex::new(BTreeMap::new()))),
            plugin_commands: signal(Arc::new(BTreeMap::new())),
        }
    }

    pub const fn display_stage(&self) -> DisplayStage {
        DisplayStage {
            canvas: self.display_canvas,
            skin: self.skin,
            display: self.display,
            track: self.track,
            now: self.now,
            size: self.display_size,
            text_area_height: self.text_area_height,
            text_node: self.text_node,
            text_port: self.text_port,
            text_scroll: self.text_scroll,
            asset_urls: self.asset_urls,
            portraits: self.portraits,
        }
    }

    pub const fn log_stage(&self) -> LogStage {
        LogStage {
            canvas: self.log_canvas,
            width: self.history_width,
            height: self.history_height,
            now: self.history_now,
            rows_raw: self.history,
            rows: self.history_rows,
            search: self.history_search,
            search_field: self.history_search_field,
            index: self.history_index,
        }
    }

    pub const fn lyrics_stage(&self) -> LyricsStage {
        LyricsStage {
            skin: self.lyrics_skin,
            urls: self.lyrics_urls,
            display: self.lyrics_display,
            track: self.lyrics_track,
            now: self.lyrics_now,
            size: self.lyrics_size,
            text_area_height: self.lyrics_text_area_height,
            text_node: self.lyrics_text_node,
            text_port: self.lyrics_text_port,
            text_scroll: self.lyrics_text_scroll,
        }
    }

    pub const fn editor_stage(&self) -> EditorStage {
        EditorStage {
            draft: self.draft,
            value: self.editor_value,
            transaction: self.editor_transaction,
            composing: self.composing,
            sel_attrs: self.sel_attrs,
        }
    }

    pub const fn scene_stage(&self) -> SceneStage {
        SceneStage {
            custom_overlay_skins: self.custom_overlay_skins,
            custom_overlay_sizes: self.custom_overlay_sizes,
            media_scene: self.media_scene,
            lyrics_scene: self.lyrics_scene,
            chat_scene: self.chat_scene,
            clock_scene: self.clock_scene,
            external_templates: self.external_templates,
            external_template_owners: self.external_template_owners,
        }
    }

    pub const fn chrome_stage(&self) -> ChromeStage {
        ChromeStage {
            locale: self.locale,
            settings: self.settings,
            speaker: self.speaker,
            chrome_dark: self.chrome_dark,
            chrome_accent: self.chrome_accent,
            chrome_contrast: self.chrome_contrast,
            reduced_motion: self.reduced_motion,
            shader_preview: self.shader_preview,
            live_preview: self.live_preview,
            layout_epoch: self.layout_epoch,
            shader_epoch: self.shader_epoch,
        }
    }

    pub const fn preview_stage(&self) -> PreviewStage {
        PreviewStage {
            skin_drafts: self.skin_drafts,
            display: self.preview_display,
            text_exit_ms: self.preview_text_exit_ms,
            name: self.preview_name,
            playback: self.preview_playback,
        }
    }

    pub const fn plugin_stage(&self) -> PluginStage {
        PluginStage {
            state: self.plugin_state,
            canvases: self.plugin_canvases,
            commands: self.plugin_commands,
        }
    }

    /// View of this state whose history log draws the separate viewer danmaku
    /// buffer on [`Canvas::Danmaku`].
    pub fn danmaku_log(self) -> Self {
        Self {
            log_canvas: Canvas::Danmaku,
            history: self.danmaku,
            history_rows: self.danmaku_rows,
            history_index: self.danmaku_index,
            history_now: self.danmaku_now,
            history_width: self.danmaku_width,
            history_height: self.danmaku_height,
            history_search: self.danmaku_search,
            history_search_field: self.danmaku_search_field,
            ..self
        }
    }

    /// View of this state for a further window that shows the same line and
    /// logs (a custom scene overlay): its dialogue box and message logs lay
    /// out, scroll and search on their own, so they never resize or steer the
    /// display, history and danmaku windows'.
    pub fn mirror(self) -> Self {
        Self {
            history_width: signal(0.0),
            history_height: signal(0.0),
            history_search: signal(None),
            history_search_field: node_ref(),
            danmaku_width: signal(0.0),
            danmaku_height: signal(0.0),
            danmaku_search: signal(None),
            danmaku_search_field: node_ref(),
            track: super::dialogue::DisplayTrackState::new(self.display.get_untracked()),
            text_node: node_ref(),
            text_port: node_ref(),
            text_scroll: signal(super::overflow::Scroll::default()),
            display_size: signal([0.0; 2]),
            text_area_height: signal(0.),
            ..self
        }
    }

    /// View of this state whose dialogue box draws the lyrics stream on [`Canvas::Lyrics`].
    pub fn lyrics_display(self) -> Self {
        Self {
            display_canvas: Canvas::Lyrics,
            skin: self.lyrics_skin,
            asset_urls: self.lyrics_urls,
            display: self.lyrics_display,
            track: self.lyrics_track,
            now: self.lyrics_now,
            display_size: self.lyrics_size,
            text_area_height: self.lyrics_text_area_height,
            text_node: self.lyrics_text_node,
            text_port: self.lyrics_text_port,
            text_scroll: self.lyrics_text_scroll,
            ..self
        }
    }

    /// How the application's own chrome paints now (tracked): its colours.
    pub fn chrome(self) -> super::kit::theme::Chrome {
        self.chrome_stage().chrome()
    }

    /// [`Self::chrome`], untracked.
    pub fn chrome_untracked(self) -> super::kit::theme::Chrome {
        self.chrome_stage().chrome_untracked()
    }

    /// A string that follows the language setting.
    pub fn t(self, key: &'static str) -> impl Fn() -> String + Send + 'static {
        self.chrome_stage().t(key)
    }

    pub fn now_t(self, key: &str) -> String {
        self.chrome_stage().now_t(key)
    }

    pub fn tr(self, key: &str, args: &[(&str, Arg<'_>)]) -> String {
        self.chrome_stage().tr(key, args)
    }

    /// Return (or lazily create) the per-field reactive signal for `(package, key)`.
    pub fn plugin_state_signal(
        &self,
        package: &str,
        key: &str,
    ) -> Signal<super::scene::BindingValue> {
        self.plugin_stage().state_signal(package, key)
    }

    /// Update a single `(package, key)` reactive state signal without invalidating other fields.
    pub fn set_plugin_state(&self, package: &str, key: &str, value: super::scene::BindingValue) {
        self.plugin_stage().set_state(package, key, value);
    }

    /// Reset all reactive `state.*` entries belonging to `package` in place.
    pub fn clear_plugin_state(&self, package: &str) {
        self.plugin_stage().clear_state(package);
    }

    /// Return (or lazily create) the per-canvas reactive signal for `(package, canvas_id)`.
    pub fn plugin_canvas_signal(
        &self,
        package: &str,
        canvas_id: &str,
    ) -> Signal<Arc<nanatype_plugins::CanvasBuffer>> {
        self.plugin_stage().canvas_signal(package, canvas_id)
    }

    /// Update a single `(package, canvas_id)` draw buffer signal without invalidating siblings.
    pub fn set_plugin_canvas(&self, package: &str, buffer: nanatype_plugins::CanvasBuffer) {
        self.plugin_stage().set_canvas(package, buffer);
    }

    /// Reset all `NanaCanvas` draw command buffers belonging to `package` in place.
    pub fn clear_plugin_canvases(&self, package: &str) {
        self.plugin_stage().clear_canvases(package);
    }
}

/// Rewrite a bound stack's layout in place.
pub fn restyle(s: &mut nana_ui::runtime::Stack, f: impl FnOnce(&mut nana_ui_core::LayoutStyle)) {
    f(s.layout_mut());
}

/// `[r, g, b, a]` in 0..=1 from a skin colour.
pub fn c(color: nanatype_model::Rgba8) -> [f32; 4] {
    crate::skin_theme::rgba(color)
}

/// After an update: release dead effects, then take what the shader
/// sandbox has to tell the user.
pub fn settle_effects() -> Vec<String> {
    collect_effect_garbage();
    super::shader_effects::take_notices()
}

/// Release GPU resources of every custom effect whose material is gone.
pub fn collect_effect_garbage() {
    super::effects::collect_garbage();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::scene::BindingValue;
    use nanatype_plugins::{CanvasBuffer, DrawCommand};

    fn test_stage() -> Stage {
        Stage::new(
            Arc::new(Settings::default()),
            Arc::new(PreparedSkin::default()),
            Locale::EnUs,
        )
    }

    #[test]
    fn clear_state_retains_existing_signals_across_restart() {
        let stage = test_stage();
        let plugins = stage.plugin_stage();
        let count_sig = plugins.state_signal("pkg.a", "count");
        let other_sig = plugins.state_signal("pkg.b", "count");

        plugins.set_state("pkg.a", "count", BindingValue::Number(1.0));
        plugins.set_state("pkg.b", "count", BindingValue::Number(9.0));
        assert_eq!(count_sig.get_untracked(), BindingValue::Number(1.0));

        plugins.clear_state("pkg.a");
        assert_eq!(count_sig.get_untracked(), BindingValue::None);
        assert_eq!(other_sig.get_untracked(), BindingValue::Number(9.0));

        plugins.set_state("pkg.a", "count", BindingValue::Number(42.0));
        assert_eq!(count_sig.get_untracked(), BindingValue::Number(42.0));
    }

    #[test]
    fn clear_canvases_retains_existing_signals_across_restart() {
        let stage = test_stage();
        let plugins = stage.plugin_stage();
        let canvas_sig = plugins.canvas_signal("pkg.a", "viz");
        let other_sig = plugins.canvas_signal("pkg.b", "viz");

        plugins.set_canvas(
            "pkg.a",
            CanvasBuffer {
                id: "viz".into(),
                width: 120.0,
                height: 60.0,
                commands: vec![DrawCommand::Clear {
                    color: [1, 2, 3, 255],
                }],
            },
        );
        plugins.set_canvas(
            "pkg.b",
            CanvasBuffer {
                id: "viz".into(),
                width: 80.0,
                height: 40.0,
                commands: vec![DrawCommand::Clear {
                    color: [9, 9, 9, 255],
                }],
            },
        );
        assert_eq!(canvas_sig.get_untracked().commands.len(), 1);

        plugins.clear_canvases("pkg.a");
        let cleared = canvas_sig.get_untracked();
        assert_eq!(cleared.id, "viz");
        assert_eq!(cleared.width, 0.0);
        assert_eq!(cleared.height, 0.0);
        assert!(cleared.commands.is_empty());
        assert_eq!(other_sig.get_untracked().commands.len(), 1);

        plugins.set_canvas(
            "pkg.a",
            CanvasBuffer {
                id: "viz".into(),
                width: 240.0,
                height: 120.0,
                commands: vec![DrawCommand::Circle {
                    center: [10.0, 10.0],
                    radius: 5.0,
                    color: [255, 0, 0, 255],
                }],
            },
        );
        let restarted = canvas_sig.get_untracked();
        assert_eq!(restarted.width, 240.0);
        assert_eq!(restarted.commands.len(), 1);
    }

    #[test]
    fn prune_package_removes_entries_and_resets_signals() {
        let stage = test_stage();
        let plugins = stage.plugin_stage();
        let old_state = plugins.state_signal("pkg.a", "status");
        let old_canvas = plugins.canvas_signal("pkg.a", "viz");
        let keep_state = plugins.state_signal("pkg.b", "status");

        plugins.set_state("pkg.a", "status", BindingValue::String("on".into()));
        plugins.set_state("pkg.b", "status", BindingValue::String("keep".into()));
        plugins.set_canvas(
            "pkg.a",
            CanvasBuffer {
                id: "viz".into(),
                width: 100.0,
                height: 50.0,
                commands: vec![DrawCommand::Clear {
                    color: [0, 0, 0, 255],
                }],
            },
        );

        plugins.prune_package("pkg.a");

        assert_eq!(old_state.get_untracked(), BindingValue::None);
        assert!(old_canvas.get_untracked().commands.is_empty());
        assert_eq!(
            keep_state.get_untracked(),
            BindingValue::String("keep".into())
        );

        plugins.set_state(
            "pkg.a",
            "status",
            BindingValue::String("reinstalled".into()),
        );
        plugins.set_canvas(
            "pkg.a",
            CanvasBuffer {
                id: "viz".into(),
                width: 64.0,
                height: 32.0,
                commands: vec![DrawCommand::Clear {
                    color: [1, 1, 1, 255],
                }],
            },
        );
        assert_eq!(old_state.get_untracked(), BindingValue::None);
        assert!(old_canvas.get_untracked().commands.is_empty());
        assert_eq!(
            plugins.state_signal("pkg.a", "status").get_untracked(),
            BindingValue::String("reinstalled".into())
        );
        assert_eq!(
            plugins.canvas_signal("pkg.a", "viz").get_untracked().width,
            64.0
        );
    }

    #[test]
    fn mirror_has_independent_display_track_state() {
        let stage = test_stage();
        let mut live = DisplayView::empty(Entrance {
            kind: EntranceKind::None,
            ms: 0,
        });
        live.empty = false;
        live.doc = Arc::new(Document::plain("hello main"));
        let live = Arc::new(live);

        stage.display.set(live.clone());
        stage.track.see(live.clone(), 100);
        assert_eq!(stage.track.drawn_untracked().doc.plain_text(), "hello main");

        let mirror = stage.mirror();
        let mut custom = DisplayView::empty(Entrance {
            kind: EntranceKind::None,
            ms: 0,
        });
        custom.empty = false;
        custom.doc = Arc::new(Document::plain("mirror replacement"));
        mirror.track.see(Arc::new(custom), 200);

        assert_eq!(stage.track.drawn_untracked().doc.plain_text(), "hello main");
        assert_eq!(
            mirror.track.drawn_untracked().doc.plain_text(),
            "mirror replacement"
        );
    }
}
