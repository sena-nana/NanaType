//! Universal Scene Engine: evaluates declarative [`nanatype_theme::TemplateSpec`]
//! trees against typed runtime data contexts and renders them via NanaUI.

pub mod context;
pub mod renderer;

pub use context::{
    BindingValue, ListItemEval, LyricLineItem, LyricsSceneState, MediaSceneState,
    PartnerSceneState, SceneEvalCtx, eval_binding, eval_condition, eval_text_template,
    format_value,
};
pub use renderer::{SceneInput, render_scene, select_responsive_root};
pub(crate) use renderer::apply_node_layout;
