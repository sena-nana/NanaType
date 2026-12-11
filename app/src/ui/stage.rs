//! Shared skin and dialogue views. Every skin surface reads the same [`Stage`]
//! signals, so the input preview, the typewriter and the history list always
//! agree on how a line looks.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, LazyLock};

use crate::i18n::{Arg, I18n, Locale};
use nana_ui::runtime::view::{Computed, NodeRef, Signal, computed, node_ref, signal};
use nanatype_core::{DisplayView, HistoryRow};
use nanatype_model::{Document, Entrance, EntranceKind};
use nanatype_settings::Settings;
use nanatype_theme::{Skin, TemplateSpec};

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
    pub skin: Signal<Arc<Skin>>,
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
    pub history: Signal<Arc<Vec<HistoryRow>>>,
    /// Reactive row source read by the history renderer (equals `history` in the
    /// app, or a `Computed` playback view in previews).
    pub history_rows: Computed<Arc<Vec<HistoryRow>>>,
    /// The history window's search: `None` while folded away. It filters
    /// that window only, and only while [`history::search_allowed`].
    pub history_search: Signal<Option<String>>,
    /// The search field, which takes the caret as it unfolds.
    pub history_search_field: NodeRef,
    pub history_index: Computed<Arc<HashMap<u64, usize>>>,
    pub danmaku_now: Signal<u64>,
    pub danmaku: Signal<Arc<Vec<HistoryRow>>>,
    pub danmaku_rows: Computed<Arc<Vec<HistoryRow>>>,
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
    pub lyrics_skin: Signal<Arc<Skin>>,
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
    pub custom_overlay_skins: Signal<Arc<HashMap<String, (Arc<Skin>, Arc<HashMap<String, String>>)>>>,
    /// Last measured logical sizes for open dynamic custom overlays.
    pub custom_overlay_sizes: Signal<Arc<HashMap<String, [f32; 2]>>>,
    /// Live media, lyrics & partner data contexts for universal scene templates.
    pub media_scene: Signal<Arc<super::scene::MediaSceneState>>,
    pub lyrics_scene: Signal<Arc<super::scene::LyricsSceneState>>,
    pub partner_scene: Signal<Arc<super::scene::PartnerSceneState>>,
    /// Live chat digest and wall clock for `chat.*` / `clock.*` bindings.
    pub chat_scene: Signal<Arc<super::scene::ChatSceneState>>,
    pub clock_scene: Signal<super::scene::ClockSceneState>,
    /// Merged scene templates from enabled external template packages.
    pub external_templates: Signal<Arc<BTreeMap<String, TemplateSpec>>>,
    /// Views the running plugins mount on the display and history.
    pub plugin_views: Signal<Arc<HashMap<String, nanatype_plugins::PluginUpdate>>>,
}

impl Stage {
    pub fn new(settings: Arc<Settings>, skin: Arc<Skin>, locale: Locale) -> Self {
        let entrance = Entrance {
            kind: EntranceKind::None,
            ms: 0,
        };
        let history = signal(Arc::new(Vec::<HistoryRow>::new()));
        let history_rows = computed(move || history.get());
        let history_index = computed(move || {
            Arc::new(
                history_rows
                    .with(|rows| rows.iter().enumerate().map(|(i, r)| (r.key, i)).collect()),
            )
        });
        let danmaku = signal(Arc::new(Vec::<HistoryRow>::new()));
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
            partner_scene: signal(Arc::new(super::scene::PartnerSceneState::default())),
            chat_scene: signal(Arc::new(super::scene::ChatSceneState::default())),
            clock_scene: signal(super::scene::ClockSceneState::now()),
            external_templates: signal(Arc::new(BTreeMap::new())),
            plugin_views: signal(Arc::new(HashMap::new())),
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
    super::shader_effects::collect_garbage();
    super::sweep::collect_garbage();
    super::text_light::collect_garbage();
    super::text_scramble::collect_garbage();
}
