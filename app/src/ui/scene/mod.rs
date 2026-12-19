//! Universal Scene Engine: evaluates declarative [`nanatype_template::TemplateSpec`]
//! trees against typed runtime data contexts and renders them via NanaUI.

pub mod compat;
pub mod context;
pub(crate) mod display_track;
pub mod kit;
pub(crate) mod log_feed;
pub mod meta;
pub mod renderer;
pub mod windows;

pub use compat::{
    GlobalSkinCompatKey, PackageDiagSeverity, PackageDiagnostic, TemplateCompatIssue,
    check_global_skin_compat_for_ui, check_package_diagnostics, check_skin_against_active_overlays,
    check_skin_for_template_id, check_skin_own_templates, check_skin_template,
    format_compat_issues, format_compat_reason, format_compat_short, format_skin_diagnostics,
    global_skin_compat_key, missing_component_names, prewarm_global_skin_compat,
};

pub use crate::domain::live::{ChatSceneState, ChatSceneTracker, ClockSceneState};
pub use context::{
    BindingValue, LazyScene, ListItemEval, LyricLineItem, LyricsSceneState, MediaSceneState,
    SceneEvalCtx, eval_binding, eval_condition, eval_text_template, format_value,
};
pub use kit::{
    KitComponent, KitComponentStyle, KitContext, KitDensity, KitDensityPatch, KitLayoutHints,
    KitProps, KitSlots, KitTextSlot, KitVariant, KitVariantPatch, ResolvedKitStyle,
    SKIN_KIT_VERSION, STANDARD_VARIANTS, apply_kit_layout_safety, render_kit_component,
};
pub use meta::{CachedTemplateMeta, OverlayRuntime, OverlayRuntimes, TemplateMetaCache};
pub use renderer::{SceneInput, render_scene};
pub use windows::{
    custom_overlay_window, danmaku_window, display_window, history_window, lyrics_window,
};
