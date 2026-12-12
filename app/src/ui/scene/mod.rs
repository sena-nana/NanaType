//! Universal Scene Engine: evaluates declarative [`nanatype_theme::TemplateSpec`]
//! trees against typed runtime data contexts and renders them via NanaUI.

pub mod context;
pub mod interact;
pub mod kit;
pub mod live;
pub mod renderer;
pub mod stream;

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
pub use renderer::{SceneInput, render_scene, select_responsive_root};
pub(crate) use renderer::apply_node_layout;
