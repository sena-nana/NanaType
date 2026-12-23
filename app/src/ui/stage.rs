//! Shared skin and dialogue views. Every skin surface reads the same [`Stage`]
//! signals, so the input preview, the typewriter and the history list always
//! agree on how a line looks.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, LazyLock, Mutex};

use crate::i18n::{Arg, I18n, Locale};
use nana_ui::runtime::view::{
    Computed, Const, NodeRef, Signal, computed, constant, node_ref, signal,
};
use nanatype_core::{DisplayView, HistoryRow};
use nanatype_model::{Document, Entrance, EntranceKind};
use nanatype_settings::Settings;
use nanatype_skin::PreparedSkin;
use nanatype_template::TemplateSpec;

use crate::windows::OverlayId;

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
pub type OverlaySkins = HashMap<OverlayId, CustomSkinAssets>;
pub type PluginStateMap = BTreeMap<(String, String), Signal<super::scene::BindingValue>>;
pub type PluginCanvasMap = BTreeMap<(String, String), Signal<Arc<nanatype_plugins::CanvasBuffer>>>;

/// What the skin renderer reads. `Copy`: views capture it freely.
///
/// Composed of real nested domain sub-structs (`chrome`, `display`, `history`,
/// `danmaku`, `lyrics`, `editor`, `scene`, `preview`, `plugin`).
#[derive(Clone, Copy)]
pub struct Stage {
    pub chrome: ChromeStage,
    pub display: DisplayStage,
    pub history: LogStage,
    pub danmaku: LogStage,
    pub lyrics: LyricsStage,
    pub editor: EditorStage,
    pub scene: SceneStage,
    pub preview: PreviewStage,
    pub plugin: PluginStage,
}

/// Logical display/typewriter signals slice of [`Stage`].
#[derive(Clone, Copy)]
pub struct DisplayStage {
    pub overlay: Const<OverlayId>,
    pub runtimes: Const<Arc<super::scene::OverlayRuntimes>>,
    pub skin: Signal<Arc<PreparedSkin>>,
    pub display: Signal<Arc<DisplayView>>,
    pub track: super::dialogue::DisplayTrackState,
    pub now: Signal<u64>,
    pub size: Signal<[f32; 2]>,
    pub text_area_height: Signal<f32>,
    pub text_node: NodeRef,
    pub text_port: NodeRef,
    pub text_scroll: Signal<super::overflow::Scroll>,
    /// The page on screen has outgrown its viewport (`data-overflowing`).
    pub text_overflowing: Signal<bool>,
    pub asset_urls: Signal<Arc<HashMap<String, String>>>,
    pub portraits: Signal<Arc<HashMap<String, String>>>,
}

/// Logical history/danmaku log signals slice of [`Stage`].
#[derive(Clone, Copy)]
pub struct LogStage {
    pub overlay: Const<OverlayId>,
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
    pub overlay: Const<OverlayId>,
    pub runtimes: Const<Arc<super::scene::OverlayRuntimes>>,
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
    /// The page on screen has outgrown its viewport (`data-overflowing`).
    pub text_overflowing: Signal<bool>,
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

/// Logical scene-binding / per-overlay slice of [`Stage`].
#[derive(Clone, Copy)]
pub struct SceneStage {
    pub overlay_skins: Signal<Arc<OverlaySkins>>,
    pub custom_overlay_sizes: Signal<Arc<HashMap<String, [f32; 2]>>>,
    pub media_scene: Signal<Arc<super::scene::MediaSceneState>>,
    pub lyrics_scene: Signal<Arc<super::scene::LyricsSceneState>>,
    pub chat_scene: Signal<Arc<super::scene::ChatSceneState>>,
    pub clock_scene: Signal<super::scene::ClockSceneState>,
    pub external_templates: Signal<Arc<BTreeMap<String, TemplateSpec>>>,
    pub external_template_owners: Signal<Arc<BTreeMap<String, String>>>,
    pub template_cache: Const<Arc<super::scene::TemplateMetaCache>>,
    pub runtimes: Const<Arc<super::scene::OverlayRuntimes>>,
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
    /// The unsaved main skin and component choices.
    pub look_draft: Signal<super::preview::LookDraft>,
    pub display: Signal<Arc<DisplayView>>,
    pub text_exit_ms: Signal<u16>,
    pub name: Signal<String>,
    pub playback: Signal<(u64, u64)>,
}

/// Logical plugin-runtime slice of [`Stage`].
#[derive(Clone, Copy)]
pub struct PluginStage {
    pub state: Const<Arc<Mutex<PluginStateMap>>>,
    pub canvases: Const<Arc<Mutex<PluginCanvasMap>>>,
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
            overlay: self.overlay,
            runtimes: self.runtimes,
            skin: self.skin,
            display: self.display,
            track: self.track,
            now: self.now,
            size: self.size,
            text_area_height: self.text_area_height,
            text_node: self.text_node,
            text_port: self.text_port,
            text_scroll: self.text_scroll,
            text_overflowing: self.text_overflowing,
            asset_urls: self.urls,
            portraits,
        }
    }
}

impl DisplayStage {
    pub fn overlay_id(self) -> OverlayId {
        self.overlay.with(|id| id.clone())
    }

    pub fn runtime(self) -> Arc<super::scene::OverlayRuntime> {
        self.overlay
            .with_untracked(|id| self.runtimes.with_untracked(|rs| rs.get(id)))
    }

    pub fn publish_page(self, page: super::overflow::PageText) {
        self.runtime().publish_page(page);
    }

    pub fn published_page(self) -> Option<Arc<super::overflow::PageText>> {
        self.runtime().published_page()
    }

    pub fn vertical_text(self, chrome: ChromeStage) -> bool {
        self.skin.with(|skin| {
            chrome
                .settings
                .with(|s| self.overlay.with(|id| id.vertical_text(s, skin)))
        })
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
            self.overlay.with(|id| {
                crate::canvas::size_of_with_templates(
                    id,
                    skin,
                    &chrome.settings.get(),
                    Some(&**ext),
                )
            })
        });
        [w, h]
    }
}

impl SceneStage {
    pub fn runtime(self, id: &OverlayId) -> Arc<super::scene::OverlayRuntime> {
        self.runtimes.with_untracked(|r| r.get(id))
    }

    pub fn effective_skin_and_urls(
        self,
        id: &OverlayId,
        default_skin: &Arc<PreparedSkin>,
        default_urls: &Arc<HashMap<String, String>>,
    ) -> CustomSkinAssets {
        if let Some(assets) = self.overlay_skins.with(|map| map.get(id).cloned()) {
            return assets;
        }
        (default_skin.clone(), default_urls.clone())
    }

    pub fn effective_skin_for_untracked(
        self,
        id: &OverlayId,
        _settings: &Settings,
        default_skin: &Arc<PreparedSkin>,
    ) -> Arc<PreparedSkin> {
        if let Some((skin, _)) = self
            .overlay_skins
            .with_untracked(|map| map.get(id).cloned())
        {
            return skin;
        }
        default_skin.clone()
    }

    pub fn effective_skin_and_urls_untracked(
        self,
        id: &OverlayId,
        default_skin: &Arc<PreparedSkin>,
        default_urls: &Arc<HashMap<String, String>>,
    ) -> CustomSkinAssets {
        if let Some(assets) = self
            .overlay_skins
            .with_untracked(|map| map.get(id).cloned())
        {
            return assets;
        }
        (default_skin.clone(), default_urls.clone())
    }

    /// Resolve an explicit `(chosen, standard, force_universal)` template
    /// triple using [`TemplateMetaCache`], avoiding cloning [`TemplateSpec`].
    pub fn resolve_template_meta(
        self,
        skin: &Arc<PreparedSkin>,
        chosen: Option<&str>,
        standard: Option<&'static str>,
        force_universal: bool,
    ) -> Option<Arc<super::scene::CachedTemplateMeta>> {
        let external = self.external_templates.get();
        let owners = self.external_template_owners.get();
        self.template_cache.with_untracked(|cache| {
            cache.resolve(skin, &external, &owners, chosen, standard, force_universal)
        })
    }

    /// [`Self::resolve_template_meta`] without reactive dependency tracking.
    pub fn resolve_template_meta_untracked(
        self,
        skin: &Arc<PreparedSkin>,
        chosen: Option<&str>,
        standard: Option<&'static str>,
        force_universal: bool,
    ) -> Option<Arc<super::scene::CachedTemplateMeta>> {
        let external = self.external_templates.get_untracked();
        let owners = self.external_template_owners.get_untracked();
        self.template_cache.with_untracked(|cache| {
            cache.resolve(skin, &external, &owners, chosen, standard, force_universal)
        })
    }

    /// Resolve `id`'s active [`CachedTemplateMeta`] for `skin`.
    pub fn resolve_overlay_meta(
        self,
        chrome: ChromeStage,
        id: &OverlayId,
        skin: &Arc<PreparedSkin>,
    ) -> Option<Arc<super::scene::CachedTemplateMeta>> {
        let (chosen, standard, force_universal) = chrome.settings.with(|s| match id {
            OverlayId::Custom(cid) => {
                let cfg = s.overlays.custom.iter().find(|c| c.id == *cid)?;
                Some((
                    cfg.overlay.template.clone(),
                    None,
                    cfg.overlay.force_universal_template,
                ))
            }
            _ => {
                let ov = id.overlay_settings(s)?;
                Some((
                    ov.template.clone(),
                    id.standard_template(),
                    ov.force_universal_template,
                ))
            }
        })?;
        self.resolve_template_meta(skin, chosen.as_deref(), standard, force_universal)
    }

    /// [`Self::resolve_overlay_meta`] without reactive dependency tracking.
    pub fn resolve_overlay_meta_untracked(
        self,
        chrome: ChromeStage,
        id: &OverlayId,
        skin: &Arc<PreparedSkin>,
    ) -> Option<Arc<super::scene::CachedTemplateMeta>> {
        let (chosen, standard, force_universal) = chrome.settings.with_untracked(|s| match id {
            OverlayId::Custom(cid) => {
                let cfg = s.overlays.custom.iter().find(|c| c.id == *cid)?;
                Some((
                    cfg.overlay.template.clone(),
                    None,
                    cfg.overlay.force_universal_template,
                ))
            }
            _ => {
                let ov = id.overlay_settings(s)?;
                Some((
                    ov.template.clone(),
                    id.standard_template(),
                    ov.force_universal_template,
                ))
            }
        })?;
        self.resolve_template_meta_untracked(skin, chosen.as_deref(), standard, force_universal)
    }

    /// Resolve `id`'s active [`CachedTemplateMeta`] against its effective skin override.
    pub fn resolve_overlay_meta_for(
        self,
        id: &OverlayId,
        s: &Settings,
        fallback_skin: &Arc<PreparedSkin>,
    ) -> Option<Arc<super::scene::CachedTemplateMeta>> {
        let (chosen, standard, force_universal) = match id {
            OverlayId::Custom(cid) => {
                let cfg = s.overlays.custom.iter().find(|c| c.id == *cid)?;
                (
                    cfg.overlay.template.as_deref(),
                    None,
                    cfg.overlay.force_universal_template,
                )
            }
            _ => {
                let ov = id.overlay_settings(s)?;
                (
                    ov.template.as_deref(),
                    id.standard_template(),
                    ov.force_universal_template,
                )
            }
        };
        let eff_skin = self.effective_skin_for_untracked(id, s, fallback_skin);
        self.resolve_template_meta_untracked(&eff_skin, chosen, standard, force_universal)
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
        let history_raw = signal(Arc::new(Vec::<Arc<HistoryRow>>::new()));
        let history_rows = computed(move || history_raw.get());
        let history_index = computed(move || {
            Arc::new(
                history_rows
                    .with(|rows| rows.iter().enumerate().map(|(i, r)| (r.key, i)).collect()),
            )
        });
        let danmaku_raw = signal(Arc::new(Vec::<Arc<HistoryRow>>::new()));
        let danmaku_rows = computed(move || danmaku_raw.get());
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

        let runtimes = constant(Arc::new(super::scene::OverlayRuntimes::default()));

        Self {
            chrome: ChromeStage {
                locale: signal(locale),
                chrome_dark: signal(crate::skin_theme::dark_mode(
                    settings.accessibility.chrome,
                    false,
                )),
                chrome_accent: signal(settings.accessibility.accent),
                chrome_contrast: signal(settings.accessibility.high_contrast(false)),
                settings: signal(settings),
                speaker: signal(speaker),
                reduced_motion: signal(false),
                shader_preview: signal(false),
                live_preview: computed(|| false),
                layout_epoch: signal(0),
                shader_epoch: signal(super::shader_effects::policy_epoch()),
            },
            display: DisplayStage {
                overlay: constant(OverlayId::Display),
                runtimes,
                skin: signal(skin.clone()),
                display: signal(entrance_view),
                track,
                now: signal(crate::clock::now_ms()),
                size: signal([0.0; 2]),
                text_area_height: signal(0.),
                text_node: node_ref(),
                text_port: node_ref(),
                text_scroll: signal(super::overflow::Scroll::default()),
                text_overflowing: signal(false),
                asset_urls: signal(Arc::new(HashMap::new())),
                portraits: signal(Arc::new(HashMap::new())),
            },
            history: LogStage {
                overlay: constant(OverlayId::History),
                width: signal(0.0),
                height: signal(0.0),
                now: signal(crate::clock::now_ms()),
                rows_raw: history_raw,
                rows: history_rows,
                search: signal(None),
                search_field: node_ref(),
                index: history_index,
            },
            danmaku: LogStage {
                overlay: constant(OverlayId::Danmaku),
                width: signal(0.0),
                height: signal(0.0),
                now: signal(crate::clock::now_ms()),
                rows_raw: danmaku_raw,
                rows: danmaku_rows,
                search: signal(None),
                search_field: node_ref(),
                index: danmaku_index,
            },
            lyrics: LyricsStage {
                overlay: constant(OverlayId::Lyrics),
                runtimes,
                skin: signal(skin),
                urls: signal(Arc::new(HashMap::new())),
                display: signal(lyrics_view),
                track: lyrics_track,
                now: signal(crate::clock::now_ms()),
                size: signal([0.0; 2]),
                text_area_height: signal(0.),
                text_node: node_ref(),
                text_port: node_ref(),
                text_scroll: signal(super::overflow::Scroll::default()),
                text_overflowing: signal(false),
            },
            editor: EditorStage {
                draft: signal(Arc::new(Document::new())),
                value: signal(nana_ui_core::RichText::new("")),
                transaction: signal(false),
                composing: signal(false),
                sel_attrs: signal(nana_ui::runtime::RichSelectionAttrs::default()),
            },
            scene: SceneStage {
                overlay_skins: signal(Arc::new(HashMap::new())),
                custom_overlay_sizes: signal(Arc::new(HashMap::new())),
                media_scene: signal(Arc::new(super::scene::MediaSceneState::default())),
                lyrics_scene: signal(Arc::new(super::scene::LyricsSceneState::default())),
                chat_scene: signal(Arc::new(super::scene::ChatSceneState::default())),
                clock_scene: signal(super::scene::ClockSceneState::now()),
                external_templates: signal(Arc::new(BTreeMap::new())),
                external_template_owners: signal(Arc::new(BTreeMap::new())),
                template_cache: constant(Arc::new(super::scene::TemplateMetaCache::default())),
                runtimes,
            },
            preview: PreviewStage {
                skin_drafts: signal(HashMap::new()),
                look_draft: signal(super::preview::LookDraft::default()),
                display: signal(Arc::new(DisplayView::empty(entrance))),
                text_exit_ms: signal(0),
                name: signal(preview_name),
                playback: signal((0, 0)),
            },
            plugin: PluginStage {
                state: constant(Arc::new(Mutex::new(BTreeMap::new()))),
                canvases: constant(Arc::new(Mutex::new(BTreeMap::new()))),
                commands: signal(Arc::new(BTreeMap::new())),
            },
        }
    }

    /// View of this state whose `history` slice draws the separate viewer danmaku
    /// buffer on [`OverlayId::Danmaku`].
    pub const fn danmaku_log(self) -> Self {
        Self {
            history: self.danmaku,
            ..self
        }
    }

    /// View of this state for a further overlay (`id`) that shows the same line
    /// and logs (a custom scene overlay): its dialogue box and message logs lay
    /// out, scroll and search on their own, so they never resize or steer the
    /// display, history and danmaku windows'.
    pub fn mirror_for(self, id: OverlayId) -> Self {
        let history = LogStage {
            width: signal(0.0),
            height: signal(0.0),
            search: signal(None),
            search_field: node_ref(),
            ..self.history
        };
        let danmaku = LogStage {
            width: signal(0.0),
            height: signal(0.0),
            search: signal(None),
            search_field: node_ref(),
            ..self.danmaku
        };
        let display = DisplayStage {
            overlay: constant(id),
            track: super::dialogue::DisplayTrackState::new(self.display.display.get_untracked()),
            text_node: node_ref(),
            text_port: node_ref(),
            text_scroll: signal(super::overflow::Scroll::default()),
            text_overflowing: signal(false),
            size: signal([0.0; 2]),
            text_area_height: signal(0.),
            ..self.display
        };
        Self {
            display,
            history,
            danmaku,
            ..self
        }
    }

    /// Convenience alias for [`Self::mirror_for`] targeting [`OverlayId::Display`].
    pub fn mirror(self) -> Self {
        self.mirror_for(OverlayId::Display)
    }

    /// View of this state whose dialogue box draws the lyrics stream on [`OverlayId::Lyrics`].
    pub const fn lyrics_display(self) -> Self {
        Self {
            display: self.lyrics.as_display_stage(self.display.portraits),
            ..self
        }
    }

    /// How the application's own chrome paints now (tracked): its colours.
    pub fn chrome(self) -> super::kit::theme::Chrome {
        self.chrome.chrome()
    }

    /// [`Self::chrome`], untracked.
    pub fn chrome_untracked(self) -> super::kit::theme::Chrome {
        self.chrome.chrome_untracked()
    }

    /// A string that follows the language setting.
    pub fn t(self, key: &'static str) -> impl Fn() -> String + Send + 'static {
        self.chrome.t(key)
    }

    pub fn now_t(self, key: &str) -> String {
        self.chrome.now_t(key)
    }

    pub fn tr(self, key: &str, args: &[(&str, Arg<'_>)]) -> String {
        self.chrome.tr(key, args)
    }

    /// Return (or lazily create) the per-field reactive signal for `(package, key)`.
    pub fn plugin_state_signal(
        &self,
        package: &str,
        key: &str,
    ) -> Signal<super::scene::BindingValue> {
        self.plugin.state_signal(package, key)
    }

    /// Update a single `(package, key)` reactive state signal without invalidating other fields.
    pub fn set_plugin_state(&self, package: &str, key: &str, value: super::scene::BindingValue) {
        self.plugin.set_state(package, key, value);
    }

    /// Reset all reactive `state.*` entries belonging to `package` in place.
    pub fn clear_plugin_state(&self, package: &str) {
        self.plugin.clear_state(package);
    }

    /// Return (or lazily create) the per-canvas reactive signal for `(package, canvas_id)`.
    pub fn plugin_canvas_signal(
        &self,
        package: &str,
        canvas_id: &str,
    ) -> Signal<Arc<nanatype_plugins::CanvasBuffer>> {
        self.plugin.canvas_signal(package, canvas_id)
    }

    /// Update a single `(package, canvas_id)` draw buffer signal without invalidating siblings.
    pub fn set_plugin_canvas(&self, package: &str, buffer: nanatype_plugins::CanvasBuffer) {
        self.plugin.set_canvas(package, buffer);
    }

    /// Reset all `NanaCanvas` draw command buffers belonging to `package` in place.
    pub fn clear_plugin_canvases(&self, package: &str) {
        self.plugin.clear_canvases(package);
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
        let plugins = stage.plugin;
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
        let plugins = stage.plugin;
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
        let plugins = stage.plugin;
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

        stage.display.display.set(live.clone());
        stage.display.track.see(live.clone(), 100);
        assert_eq!(
            stage.display.track.drawn_untracked().doc.plain_text(),
            "hello main"
        );

        let mirror = stage.mirror();
        let mut custom = DisplayView::empty(Entrance {
            kind: EntranceKind::None,
            ms: 0,
        });
        custom.empty = false;
        custom.doc = Arc::new(Document::plain("mirror replacement"));
        mirror.display.track.see(Arc::new(custom), 200);

        assert_eq!(
            stage.display.track.drawn_untracked().doc.plain_text(),
            "hello main"
        );
        assert_eq!(
            mirror.display.track.drawn_untracked().doc.plain_text(),
            "mirror replacement"
        );
    }
}
