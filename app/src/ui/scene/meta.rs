//! Precomputed template metadata cache and per-overlay mutable runtime state.

use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, Weak};

use nanatype_model::ParamValue;
use nanatype_skin::PreparedSkin;
use nanatype_template::{
    BindingNamespace, ResolvedTemplate, TEMPLATE_LYRICS, TEMPLATE_NOW_PLAYING, TemplateNode,
    TemplateNodeKind, TemplateSpec,
};

use crate::ui::overflow::{PageSlot, PageText};
use crate::windows::OverlayId;

/// Per-overlay mutable runtime state: active marquee count and published page text.
#[derive(Default)]
pub struct OverlayRuntime {
    marquees_live: AtomicUsize,
    page: PageSlot,
}

impl OverlayRuntime {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn marquees_live(&self) -> bool {
        self.marquees_live.load(Ordering::Relaxed) > 0
    }

    pub fn enter_marquee(&self) {
        self.marquees_live.fetch_add(1, Ordering::Relaxed);
    }

    pub fn leave_marquee(&self) {
        self.marquees_live.fetch_sub(1, Ordering::Relaxed);
    }

    pub fn publish_page(&self, page: PageText) {
        self.page.publish(page);
    }

    pub fn published_page(&self) -> Option<Arc<PageText>> {
        self.page.published()
    }
}

/// Registry of per-overlay [`OverlayRuntime`] handles, keyed by [`OverlayId`].
#[derive(Default)]
pub struct OverlayRuntimes {
    slots: Mutex<HashMap<OverlayId, Arc<OverlayRuntime>>>,
}

impl OverlayRuntimes {
    pub fn get(&self, id: &OverlayId) -> Arc<OverlayRuntime> {
        let mut guard = self.slots.lock().unwrap_or_else(|e| e.into_inner());
        Arc::clone(
            guard
                .entry(id.clone())
                .or_insert_with(|| Arc::new(OverlayRuntime::new())),
        )
    }

    pub fn remove(&self, id: &OverlayId) {
        let mut guard = self.slots.lock().unwrap_or_else(|e| e.into_inner());
        guard.remove(id);
    }

    pub fn retain_valid(&self, active: &[OverlayId]) {
        let mut guard = self.slots.lock().unwrap_or_else(|e| e.into_inner());
        guard.retain(|id, _| id.is_builtin() || active.contains(id));
    }
}

/// Precomputed metadata for a resolved template so render, sizing, and frame-demand
/// paths avoid cloning [`TemplateSpec`] or walking [`TemplateNode`] trees every frame.
#[derive(Debug, Clone)]
pub struct CachedTemplateMeta {
    pub id: String,
    pub spec: Arc<TemplateSpec>,
    pub from_skin_override: bool,
    pub owner_package: Option<String>,
    pub script_package: Option<String>,
    pub default_bounds: (f32, f32),
    pub default_params: Arc<BTreeMap<String, ParamValue>>,
    pub has_marquee: bool,
    pub has_text_light: bool,
    pub is_scrollable: bool,
    pub uses_dialogue: bool,
    pub uses_lyrics: bool,
    pub uses_history: bool,
    pub uses_danmaku: bool,
    pub uses_clock: bool,
    pub uses_lyrics_stream: bool,
}

/// Whether `node` or anything below it satisfies `found`.
fn template_any(node: &TemplateNode, found: &dyn Fn(&TemplateNodeKind) -> bool) -> bool {
    if found(&node.kind) {
        return true;
    }
    let any = |children: &Vec<TemplateNode>| children.iter().any(|n| template_any(n, found));
    match &node.kind {
        TemplateNodeKind::Box { children, .. }
        | TemplateNodeKind::Row { children, .. }
        | TemplateNodeKind::Column { children, .. }
        | TemplateNodeKind::DisplayTrack { children, .. }
        | TemplateNodeKind::Marquee { children, .. }
        | TemplateNodeKind::LogFeed { children, .. } => any(children),
        TemplateNodeKind::List { item, .. } => template_any(item, found),
        TemplateNodeKind::KitComponent { slots, .. } => slots.values().any(any),
        TemplateNodeKind::Text { .. }
        | TemplateNodeKind::RichText { .. }
        | TemplateNodeKind::RichTextReveal { .. }
        | TemplateNodeKind::Image { .. } => false,
    }
}

pub(crate) fn script_package_for_resolved(
    skin: &PreparedSkin,
    resolved: &ResolvedTemplate<'_>,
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

impl CachedTemplateMeta {
    pub fn from_resolved(
        skin: &PreparedSkin,
        resolved: ResolvedTemplate<'_>,
        external_owners: &BTreeMap<String, String>,
    ) -> Self {
        let spec = Arc::new(resolved.spec.clone());
        let script_package = script_package_for_resolved(skin, &resolved, external_owners);
        let pad = spec.overscan * 2.0;
        let default_bounds = (spec.default_size[0] + pad, spec.default_size[1] + pad);
        let default_params = Arc::new(
            spec.params
                .iter()
                .filter_map(|(k, p)| Some((k.clone(), p.default.clone()?)))
                .collect(),
        );
        let has_marquee = template_any(&spec.root, &|kind| {
            matches!(kind, TemplateNodeKind::Marquee { .. })
        });
        let has_text_light = template_any(&spec.root, &|kind| {
            matches!(kind, TemplateNodeKind::Text { light: true, .. })
        });
        let is_scrollable = spec.uses_log_feed();
        let uses_dialogue =
            spec.uses_display_track() || spec.used_namespaces.contains(&BindingNamespace::Dialogue);
        let uses_lyrics = spec.used_namespaces.contains(&BindingNamespace::Lyrics);
        let uses_log = is_scrollable;
        let uses_history = uses_log || spec.used_namespaces.contains(&BindingNamespace::History);
        let uses_danmaku = uses_log || spec.used_namespaces.contains(&BindingNamespace::Chat);
        let uses_clock = spec.used_namespaces.contains(&BindingNamespace::Clock);
        let uses_lyrics_stream = resolved.id == TEMPLATE_LYRICS
            || resolved.id == TEMPLATE_NOW_PLAYING
            || spec.overrides.as_deref() == Some(TEMPLATE_LYRICS)
            || spec.overrides.as_deref() == Some(TEMPLATE_NOW_PLAYING)
            || uses_lyrics;
        Self {
            id: resolved.id,
            spec,
            from_skin_override: resolved.from_skin_override,
            owner_package: resolved.owner_package,
            script_package,
            default_bounds,
            default_params,
            has_marquee,
            has_text_light,
            is_scrollable,
            uses_dialogue,
            uses_lyrics,
            uses_history,
            uses_danmaku,
            uses_clock,
            uses_lyrics_stream,
        }
    }
}

const MAX_META_CACHE_ENTRIES: usize = 64;

struct CacheEntry {
    skin: Weak<PreparedSkin>,
    external: Weak<BTreeMap<String, TemplateSpec>>,
    owners: Weak<BTreeMap<String, String>>,
    chosen: Option<String>,
    standard: Option<&'static str>,
    force_universal: bool,
    meta: Option<Arc<CachedTemplateMeta>>,
}

/// Bounded cache of [`CachedTemplateMeta`] keyed by `(skin, external_templates,
/// external_template_owners, chosen, standard, force_universal)`.
#[derive(Default)]
pub struct TemplateMetaCache {
    entries: Mutex<Vec<CacheEntry>>,
}

impl TemplateMetaCache {
    pub fn resolve(
        &self,
        skin: &Arc<PreparedSkin>,
        external: &Arc<BTreeMap<String, TemplateSpec>>,
        owners: &Arc<BTreeMap<String, String>>,
        chosen: Option<&str>,
        standard: Option<&'static str>,
        force_universal: bool,
    ) -> Option<Arc<CachedTemplateMeta>> {
        let mut entries = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        entries.retain(|e| {
            e.skin.strong_count() > 0
                && e.external.strong_count() > 0
                && e.owners.strong_count() > 0
        });
        if let Some(pos) = entries.iter().position(|e| {
            e.chosen.as_deref() == chosen
                && e.standard == standard
                && e.force_universal == force_universal
                && e.skin.upgrade().is_some_and(|s| Arc::ptr_eq(&s, skin))
                && e.external
                    .upgrade()
                    .is_some_and(|ex| Arc::ptr_eq(&ex, external))
                && e.owners
                    .upgrade()
                    .is_some_and(|ow| Arc::ptr_eq(&ow, owners))
        }) {
            let entry = entries.remove(pos);
            let meta = entry.meta.clone();
            entries.push(entry);
            return meta;
        }
        let resolved = match standard {
            Some(std_id) => Some(crate::canvas::resolve_window_template_with_owners(
                chosen,
                std_id,
                skin,
                Some(&**external),
                Some(&**owners),
                force_universal,
            )),
            None => chosen.filter(|id| !id.is_empty()).and_then(|id| {
                crate::canvas::resolve_overlay_template_with_owners(
                    id,
                    skin,
                    Some(&**external),
                    Some(&**owners),
                    force_universal,
                )
            }),
        };
        let meta = resolved.map(|r| Arc::new(CachedTemplateMeta::from_resolved(skin, r, owners)));
        if entries.len() >= MAX_META_CACHE_ENTRIES {
            entries.remove(0);
        }
        entries.push(CacheEntry {
            skin: Arc::downgrade(skin),
            external: Arc::downgrade(external),
            owners: Arc::downgrade(owners),
            chosen: chosen.map(str::to_owned),
            standard,
            force_universal,
            meta: meta.clone(),
        });
        meta
    }
}
