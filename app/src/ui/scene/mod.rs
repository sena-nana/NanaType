//! Universal Scene Engine: evaluates declarative [`nanatype_theme::TemplateSpec`]
//! trees against typed runtime data contexts and renders them via NanaUI.

pub mod compat;
pub mod context;
pub mod kit;
pub mod renderer;
pub mod windows;

pub use crate::domain::{interact, live, stream};

pub use compat::{
    GlobalSkinCompatKey, PackageDiagSeverity, PackageDiagnostic, TemplateCompatIssue,
    check_global_skin_compat_for_ui, check_package_diagnostics, check_skin_against_active_overlays,
    check_skin_for_template_id, check_skin_own_templates, check_skin_template,
    format_compat_issues, format_compat_reason, format_compat_short, format_skin_diagnostics,
    global_skin_compat_key, missing_component_names,
};

pub use context::{
    BindingValue, LazyScene, ListItemEval, LyricLineItem, LyricsSceneState, MediaSceneState,
    PartnerSceneState, SceneEvalCtx, collect_condition_namespaces, collect_node_namespaces,
    collect_text_template_namespaces, eval_binding, eval_condition, eval_text_template,
    format_value,
};
pub use kit::{
    KitComponent, KitComponentStyle, KitContext, KitDensity, KitDensityPatch, KitLayoutHints,
    KitProps, KitSlots, KitTextSlot, KitVariant, KitVariantPatch, ResolvedKitStyle,
    SKIN_KIT_VERSION, STANDARD_VARIANTS, apply_kit_layout_safety, render_kit_component,
};
pub use live::{ChatSceneState, ChatSceneTracker, ClockSceneState};
pub(crate) use renderer::apply_node_layout;
pub use renderer::{SceneInput, render_scene, select_responsive_root};
pub use windows::{
    custom_overlay_window, danmaku_window, display_window, history_window, lyrics_window,
};
