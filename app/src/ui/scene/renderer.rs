//! Declarative [`TemplateNode`] → NanaUI runtime renderer.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::sync::{Arc, LazyLock, Mutex, Weak};

use nana_ui::runtime::scene_contract::TypeBehavior;
use nana_ui::runtime::view::{
    AnyView, Computed, El, InteractiveStateHandle, IntoView, PSEUDO_ACTIVE, PSEUDO_FOCUS,
    PSEUDO_FOCUS_VISIBLE, PSEUDO_HOVER, PSEUDO_SELECTED, Signal, StyledComponent, computed,
    dynamic, each, interactive_state, signal, untrack, watch_effect, when as when_view, widget,
};
use nana_ui::runtime::{
    AccessibilityRole, AccessibilityState, ComponentView, FocusWithinChanged, MutationQueue,
    NodeKind, NodeStyle, PaintContext, PaintPath, Painter, RichTextView, SizeChanged, StableNodeId,
    Stack, Text, UiMutation, UiWorld,
};
use nana_ui_core::{
    AlignSpec, BackgroundImage, BackgroundImageFit, BackgroundPosition, BackgroundRepeat,
    JustifySpec, LayoutStyle, LengthSpec, OverflowSpec, PointerEventsSpec, PositionSpec, RichText,
    WhiteSpaceSpec,
};
use nanatype_core::{DisplayView, HistoryRow};
use nanatype_model::{Document, ParamValue, Rgba8};
use nanatype_skin::{LoadedStyle, PreparedSkin};
use nanatype_style::{CompiledSkinStyle, ContractId, PartId, PartNode, PartTree, StyleResolveEnv};
use nanatype_template::{
    AxisAlign, BindingNamespace, Condition, DecorSpec, DesignSystem, ImageFit, ImageSource,
    InsetSide, JustifyContent, KitComponent, KitDensity, KitPropValue, ListDirection, NodeLayout,
    NodeStep, PositionMode, SizeSpec, SurfaceSpec, TemplateFit, TemplateNode, TemplateNodeKind,
    TemplateSpec, TextStyleSpec, ThemeColor,
};

use super::super::I18N;
use super::super::dialogue::Source as DialogueSource;
use super::super::quote;
use super::super::rich::{Env, Look, MentionLook, RevealPlan, to_rich_with_palette};
use super::super::shader_effects::{
    RuntimeShaderAdmission, RuntimeShaderDecision, enter_scene_shader_admission,
};
use super::super::surface::{
    Surface, SurfaceLayers, affine, apply_text_style, calc, render_surface_with_layers_by,
    render_surface_with_layers_exact_by, restyle_surface,
};
use super::super::{ChromeStage, DisplayStage, PluginStage, SceneStage, Stage, c, restyle};
use super::context::{
    BindingValue, LazyScene, ListItemOwned, LyricsSceneState, MediaSceneState, SceneEvalCtx,
    eval_binding, eval_condition, eval_text_template,
};
use super::kit::{
    KitContext, KitPropReader, KitProps, KitSizeTracker, KitSlots, ReactiveStyleContext,
    apply_reactive_style_patch, reactive_host_layers, render_kit_component,
};
use super::style_runtime::{
    ContainerBoxState, ContainerSource, StylePatch, container_declaration, css_motion_node,
    css_transition_implicits, qualify_patch_resources, reapply_surface_owned_style_ops,
    resolve_part_with_scratch, rewrite_layout_asset_urls, set_container_sources,
    style_env_with_containers,
};
use crate::domain::live::{ChatSceneItem, ChatSceneState};

#[path = "light_text.rs"]
mod light_text;

#[derive(Clone)]
pub struct SceneInput {
    pub stage: Stage,
    pub skin: Arc<PreparedSkin>,
    pub template: Arc<TemplateSpec>,
    pub params: Arc<BTreeMap<String, ParamValue>>,
    pub urls: Arc<HashMap<String, String>>,
    pub media: Signal<Arc<MediaSceneState>>,
    pub lyrics: Signal<Arc<LyricsSceneState>>,
    pub display: Signal<Arc<DisplayView>>,
    pub history: Computed<Arc<Vec<Arc<HistoryRow>>>>,
    pub size: Signal<[f32; 2]>,
    pub single_line: Signal<bool>,
    pub is_vertical: Signal<bool>,
    /// What the template's `dialogue_*` parts show: the window's line, or a
    /// skin picker's sample.
    pub dialogue_source: DialogueSource,
    /// Owning package ID for `state.*` and `<NanaCanvas>` bindings (when scripted).
    pub script_package: Option<String>,
    /// Whether an incompatible template should still render with base kit fallback.
    pub force_universal: bool,
}

#[derive(Clone)]
struct RenderCtx {
    input: SceneInput,
    scene: SceneStage,
    chrome: ChromeStage,
    display: DisplayStage,
    plugins: PluginStage,
    design_system: Arc<DesignSystem>,
    materials_enabled: bool,
    item: Option<Signal<Arc<ListItemOwned>>>,
    key_suffix: Option<String>,
    /// Text style of the Skin Kit component whose slot is being rendered,
    /// for body and caption text that does not set a colour of its own
    /// (text on a badge's own fill).
    slot_text: Option<Arc<TextStyleSpec>>,
    /// Public component/part ancestry for skin stylesheet matching.
    style_parents: Arc<Vec<PartNode>>,
    /// Structural IR address of the node currently being rendered.
    part_path: Arc<Vec<NodeStep>>,
    /// Already-rendered public template part ancestors, outermost first.
    part_ancestors: Arc<Vec<String>>,
    /// Explicit part exports keyed by structural IR path.
    template_parts: Arc<BTreeMap<Vec<NodeStep>, String>>,
    /// Measured component/part boxes, outermost first. Template-part queries
    /// resolve against these real boxes instead of the window viewport.
    containers: Arc<Vec<ContainerSource>>,
    /// Active `<DisplayTrack>` reveal scope when rendering descendant nodes
    /// (so `<RichTextReveal :bind="dialogue.document" follow-overflow />` binds
    /// directly to the host's scroll/overflow port).
    display_reveal: Option<super::display_track::DisplayRevealScope>,
    shader_admission: Arc<RuntimeShaderAdmission>,
}

const TEMPLATE_PART_INTERACTION_MASK: u8 =
    PSEUDO_HOVER | PSEUDO_ACTIVE | PSEUDO_FOCUS | PSEUDO_FOCUS_VISIBLE | PSEUDO_SELECTED;

#[derive(Clone)]
struct TemplatePartStyleResolver {
    style: Arc<CompiledSkinStyle>,
    contract: ContractId,
    names: Vec<String>,
}

impl TemplatePartStyleResolver {
    fn new(ctx: &RenderCtx, part: &str) -> Option<Self> {
        let template_id = resolve_template_id(&ctx.input.template);
        let (style, registry) = if ctx
            .input
            .skin
            .part_registry
            .template_contract(template_id)
            .is_some()
        {
            (
                Arc::clone(&ctx.input.skin.style.compiled),
                Arc::clone(&ctx.input.skin.part_registry),
            )
        } else {
            external_template_style(
                ctx.input.skin.clone(),
                ctx.input.template.clone(),
                template_id,
            )?
        };
        let contract = registry.template_contract(template_id)?.clone();
        let mut names = Vec::with_capacity(ctx.part_ancestors.len() + 2);
        names.push("root".to_owned());
        names.extend(ctx.part_ancestors.iter().cloned());
        if part != "root" {
            names.push(part.to_owned());
        }
        if !registry.has_part(&contract, part) {
            return None;
        }
        let target_part = PartId::new(contract.clone(), names.last()?.clone());
        if !style.has_rules_for_part(&target_part) {
            return None;
        }
        Some(Self {
            style,
            contract,
            names,
        })
    }

    fn resolve(
        &self,
        env: &StyleResolveEnv,
        states: BTreeMap<String, String>,
        loaded: &LoadedStyle,
    ) -> StylePatch {
        let Some((tree, target)) = PartTree::chain(self.names.iter().map(|name| {
            PartNode::new(PartId::new(self.contract.clone(), name.clone()))
                .with_states(states.clone())
        })) else {
            return StylePatch::default();
        };
        let mut patch = resolve_part_with_scratch(&self.style, &tree, &target, env)
            .map(StylePatch::from_resolved)
            .unwrap_or_default();
        qualify_patch_resources(&mut patch, loaded);
        patch
    }
}

#[derive(Clone, Copy)]
struct TemplatePartSignals {
    size: Signal<Option<[f32; 2]>>,
    interactive: InteractiveStateHandle,
    focus_within: Signal<bool>,
}

struct TemplatePartRuntime {
    resolver: TemplatePartStyleResolver,
    ctx: RenderCtx,
    when: Option<Condition>,
    signals: TemplatePartSignals,
    container: ContainerSource,
    initial_patch: StylePatch,
}

fn decor_uses_dynamic_accent(spec: &DecorSpec) -> bool {
    spec.color == Some(ThemeColor::DynamicCoverAccent)
        || spec.border_color == Some(ThemeColor::DynamicCoverAccent)
        || spec.text_color == ThemeColor::DynamicCoverAccent
        || spec
            .shape
            .shadows
            .iter()
            .any(|shadow| shadow.color == ThemeColor::DynamicCoverAccent)
        || spec.shape.gradient.as_ref().is_some_and(|gradient| {
            gradient
                .stops
                .iter()
                .any(|(_, color)| *color == ThemeColor::DynamicCoverAccent)
        })
}

fn surface_uses_dynamic_accent(spec: &SurfaceSpec) -> bool {
    spec.color == ThemeColor::DynamicCoverAccent
        || spec.border_color == ThemeColor::DynamicCoverAccent
        || spec
            .shape
            .shadows
            .iter()
            .any(|s| s.color == ThemeColor::DynamicCoverAccent)
        || spec.decor.iter().any(decor_uses_dynamic_accent)
}

fn text_style_uses_dynamic_accent(spec: &TextStyleSpec) -> bool {
    spec.color == ThemeColor::DynamicCoverAccent
}

/// Interactive wrapper around a [`Stack`] that participates in hit-testing and
/// emits [`nana_ui::runtime::Activate`] when clicked or activated.
#[derive(Clone, PartialEq)]
struct ClickableAction {
    base: Stack,
}

impl ClickableAction {
    fn new() -> Self {
        Self {
            base: Stack::column(0.0).hittable().focusable().with_layout(|l| {
                l.pointer_events = Some(PointerEventsSpec::Auto);
            }),
        }
    }
}

impl ComponentView for ClickableAction {
    const TYPE_ID: Option<&'static str> = None;

    const BEHAVIOR: TypeBehavior<Self> = {
        let mut b = TypeBehavior::NONE;
        b.activation = Some(|cx, entity| {
            cx.update_component(entity, |_, view_cx| {
                view_cx.emit(nana_ui::runtime::Activate);
            })?;
            Ok(true)
        });
        b
    };

    fn share_layouts(&mut self, share: &mut dyn FnMut(&mut Arc<LayoutStyle>)) {
        self.base.share_layouts(share);
    }

    fn share_style(&mut self, share: &mut dyn FnMut(&mut Arc<NodeStyle>)) {
        self.base.share_style(share);
    }

    fn node_kind(&self) -> NodeKind {
        self.base.node_kind()
    }

    fn project(&self, id: StableNodeId, world: &UiWorld, mutations: &mut MutationQueue) {
        self.base.project(id, world, mutations);
        mutations.push(UiMutation::SetAccessibility {
            id,
            accessibility: Box::new(AccessibilityState {
                role: AccessibilityRole::Button,
                ..Default::default()
            }),
        });
    }
}

impl RenderCtx {
    fn eval_with_item<R>(
        &self,
        item: Option<&ListItemOwned>,
        f: impl FnOnce(&SceneEvalCtx<'_>) -> R,
    ) -> R {
        let input = &self.input;
        let scene = self.scene;
        let plugins = self.plugins;
        let media = || input.media.get();
        let lyrics = || input.lyrics.get();
        let display = || input.display.get();
        let history = || input.history.get();
        let overlay_size = || input.size.get();
        let is_single_line = || input.single_line.get();
        let is_vertical = || input.is_vertical.get();
        let chat = || scene.chat_scene.get();
        let clock = || scene.clock_scene.get();
        let item_sig = self.item;
        let lazy_item_loader = || item_sig.map(|sig| sig.get());
        let pkg_id = input.script_package.as_deref();
        let state_lookup = |key: &str| -> BindingValue {
            pkg_id.map_or(BindingValue::None, |pkg| {
                plugins.state_signal(pkg, key).get()
            })
        };
        let plugin_lookup =
            |pkg: &str, key: &str| -> BindingValue { plugins.state_signal(pkg, key).get() };
        let item = item.map(ListItemOwned::as_eval);
        let lazy_item = if item.is_some() {
            None
        } else {
            self.item
                .is_some()
                .then(|| LazyScene::new(&lazy_item_loader))
        };

        let eval_ctx = SceneEvalCtx {
            media: LazyScene::new(&media),
            lyrics: LazyScene::new(&lyrics),
            display: LazyScene::new(&display),
            history: LazyScene::new(&history),
            overlay_size: LazyScene::new(&overlay_size),
            is_single_line: LazyScene::new(&is_single_line),
            is_vertical: LazyScene::new(&is_vertical),
            params: &input.params,
            urls: &input.urls,
            chat: LazyScene::new(&chat),
            clock: LazyScene::new(&clock),
            item,
            lazy_item,
            state_lookup: Some(&state_lookup),
            plugin_lookup: Some(&plugin_lookup),
        };
        f(&eval_ctx)
    }

    fn eval_now<R>(&self, f: impl FnOnce(&SceneEvalCtx<'_>) -> R) -> R {
        self.eval_with_item(None, f)
    }

    fn scoped_key(&self, id: Option<&String>) -> Option<String> {
        id.map(|k| match &self.key_suffix {
            Some(sfx) => format!("{k}:{sfx}"),
            None => k.clone(),
        })
    }
}

/// The rows of a `chat.*` list, each with a stable key.
fn chat_list_rows(c: &ChatSceneState, path: &str) -> Vec<(String, ListItemOwned)> {
    let items = |list: &[ChatSceneItem]| {
        list.iter()
            .map(|it| (format!("c{}", it.seq), ListItemOwned::Chat(it.clone())))
            .collect()
    };
    match path {
        "chat.superchats" => items(&c.superchats),
        "chat.supporters" => items(&c.supporters),
        "chat.messages" => items(&c.messages),
        "chat.vote.options" => c
            .vote
            .as_deref()
            .map(|v| {
                (0..v.options.len())
                    .map(|i| {
                        let row = super::context::vote_option_row(v, i);
                        (format!("v{i}"), ListItemOwned::Generic(row))
                    })
                    .collect()
            })
            .unwrap_or_default(),
        "chat.songs" => c
            .songs
            .iter()
            .enumerate()
            .map(|(i, s)| (format!("s{}", s.seq), ListItemOwned::Song(s.clone(), i + 1)))
            .collect(),
        "chat.keywords" => (0..c.keywords.len())
            .map(|i| {
                let row = super::context::keyword_row(&c.keywords, i);
                (format!("k{i}"), ListItemOwned::Generic(row))
            })
            .collect(),
        "stream.todos" => c
            .stream
            .todos
            .iter()
            .enumerate()
            .map(|(i, t)| {
                (
                    format!("t{i}"),
                    ListItemOwned::Generic(super::context::todo_row(t, i)),
                )
            })
            .collect(),
        _ => Vec::new(),
    }
}

fn sync_list_item_signals(
    map: &Mutex<HashMap<String, Signal<Arc<ListItemOwned>>>>,
    rows: &[(String, ListItemOwned)],
) {
    let mut map = map.lock().unwrap();
    for (key, item) in rows {
        if let Some(sig) = map.get(key).copied() {
            let next = Arc::new(item.clone());
            sig.try_set_if_changed(next);
        }
    }
    map.retain(|k, sig| sig.defined_at().is_some() && rows.iter().any(|(rk, _)| rk == k));
}

fn list_item_signal_for(
    map: &Mutex<HashMap<String, Signal<Arc<ListItemOwned>>>>,
    rows: Computed<Arc<Vec<(String, ListItemOwned)>>>,
    key: &str,
) -> Option<Signal<Arc<ListItemOwned>>> {
    if let Some(sig) = map
        .lock()
        .unwrap()
        .get(key)
        .copied()
        .filter(|sig| sig.defined_at().is_some())
    {
        return Some(sig);
    }
    let found = untrack(|| {
        rows.with(|list| {
            list.iter()
                .find(|(rk, _)| rk == key)
                .map(|(_, item)| Arc::new(item.clone()))
        })
    })?;
    let mut guard = map.lock().unwrap();
    let entry = guard.entry(key.to_owned());
    let sig = match entry {
        std::collections::hash_map::Entry::Occupied(mut o) => {
            if o.get().defined_at().is_none() {
                *o.get_mut() = signal(found);
            }
            *o.get()
        }
        std::collections::hash_map::Entry::Vacant(v) => *v.insert(signal(found)),
    };
    Some(sig)
}

fn plugin_row_key(
    row: &BTreeMap<String, BindingValue>,
    idx: usize,
    used: &mut HashSet<String>,
) -> String {
    let base = row
        .get("id")
        .or_else(|| row.get("key"))
        .and_then(|v| match v {
            BindingValue::String(s) if !s.trim().is_empty() => Some(format!("p:{s}")),
            BindingValue::Number(n) if n.is_finite() => Some(format!("p:{}", v.as_text())),
            _ => None,
        })
        .unwrap_or_else(|| format!("p{idx}"));
    if used.insert(base.clone()) {
        base
    } else {
        let fallback = format!("{base}#{idx}");
        used.insert(fallback.clone());
        fallback
    }
}

fn resolve_template_id(spec: &TemplateSpec) -> &str {
    super::compat::template_identity(spec)
}

fn render_compat_placeholder(
    template_id: &str,
    compat: &nanatype_template::SkinTemplateCompat,
    ds: &DesignSystem,
    locale: crate::i18n::Locale,
) -> AnyView {
    let title = I18N.tr_in(locale, "skins-incompatible", &[]);
    let detail = super::compat::format_compat_reason(template_id, compat, locale)
        .unwrap_or_else(|| compat.reasons.join("; "));
    let bg = c(ds.palette.surface);
    let warn = ds.palette.warning.unwrap_or(ds.palette.accent);
    let border = c(warn);
    let title_col = c(warn);
    let body_col = c(ds.palette.text);

    let mut title_st = NodeStyle::default();
    {
        let l = Arc::make_mut(&mut title_st.layout);
        l.font_size = Some(13.0);
        l.paint_colors.color = Some(nana_ui_core::PaintColor::srgb(title_col));
    }
    let mut body_st = NodeStyle::default();
    {
        let l = Arc::make_mut(&mut body_st.layout);
        l.font_size = Some(11.0);
        l.white_space = WhiteSpaceSpec::Normal;
        l.paint_colors.color = Some(nana_ui_core::PaintColor::srgb(body_col));
    }

    let card = Stack::column(4.0).with_layout(move |l| {
        l.width = Some(LengthSpec::Fill);
        l.padding_left = Some(LengthSpec::Px(12.0));
        l.padding_right = Some(LengthSpec::Px(12.0));
        l.padding_top = Some(LengthSpec::Px(10.0));
        l.padding_bottom = Some(LengthSpec::Px(10.0));
        l.border_radius = Some(8.0);
        l.paint_colors.background = Some(nana_ui_core::PaintColor::srgb(bg));
        let border_paint = Some(nana_ui_core::PaintColor::srgb(border));
        l.border_sides.top_width = Some(1.0);
        l.border_sides.right_width = Some(1.0);
        l.border_sides.bottom_width = Some(1.0);
        l.border_sides.left_width = Some(1.0);
        l.paint_colors.border_top = border_paint;
        l.paint_colors.border_right = border_paint;
        l.paint_colors.border_bottom = border_paint;
        l.paint_colors.border_left = border_paint;
    });

    widget(card)
        .key("skin-compat-placeholder")
        .children(vec![
            widget(Text::new(title).style(title_st)).into_any(),
            widget(Text::new(detail).style(body_st)).into_any(),
        ])
        .into_any()
}

fn kit_budget_props(
    props: &BTreeMap<String, KitPropValue>,
    variant: &Option<String>,
    density: &Option<KitDensity>,
    ctx: &RenderCtx,
    item: Option<&ListItemOwned>,
) -> KitProps {
    let mut out = KitProps {
        density: density.unwrap_or_default(),
        variant: variant.clone(),
        ..Default::default()
    };
    for (name, value) in props {
        let value = ctx.eval_with_item(item, |eval_ctx| match value {
            KitPropValue::Bind(path) => eval_binding(path, eval_ctx),
            KitPropValue::Text(tmpl) => BindingValue::String(eval_text_template(tmpl, eval_ctx)),
            KitPropValue::Number(number) => BindingValue::Number(*number),
            KitPropValue::Bool(value) => BindingValue::Bool(*value),
        });
        out.apply_binding(name, &value);
    }
    out
}

fn kit_part_present(
    component: KitComponent,
    part: &str,
    props: &KitProps,
    slots: &BTreeMap<String, Vec<TemplateNode>>,
) -> bool {
    let has_slot = |name: &str| slots.get(name).is_some_and(|nodes| !nodes.is_empty());
    let non_empty = |value: &Option<String>| value.as_ref().is_some_and(|value| !value.is_empty());
    match component {
        KitComponent::NanaFrame => match part {
            "root" | "surface" => true,
            "content" => has_slot("default"),
            "decor" => has_slot("decor"),
            _ => false,
        },
        KitComponent::NanaPanel => match part {
            "root" | "surface" => true,
            "header" | "title" => has_slot("title") || non_empty(&props.title),
            "body" => has_slot("default"),
            "footer" => has_slot("footer"),
            "decor" => has_slot("decor"),
            _ => false,
        },
        KitComponent::NanaCard => {
            let header = has_slot("leading")
                || has_slot("title")
                || non_empty(&props.title)
                || has_slot("trailing");
            match part {
                "root" | "surface" => true,
                "header" => header,
                "leading" => has_slot("leading"),
                "title" => has_slot("title") || non_empty(&props.title),
                "trailing" => has_slot("trailing"),
                "body" => has_slot("default"),
                "footer" => has_slot("footer"),
                "decor" => has_slot("decor"),
                _ => false,
            }
        }
        KitComponent::NanaBadge => match part {
            "root" | "surface" => true,
            "leading" => has_slot("leading"),
            "label" => {
                !has_slot("default")
                    && (non_empty(&props.label)
                        || non_empty(&props.text)
                        || non_empty(&props.title))
            }
            "decor" => has_slot("decor"),
            _ => false,
        },
        KitComponent::NanaProgress => match part {
            "root" | "surface" => true,
            "track" => props.progress_variant == nanatype_template::ProgressVariant::Bar,
            "ring" => props.progress_variant == nanatype_template::ProgressVariant::Ring,
            "decor" => has_slot("decor"),
            _ => false,
        },
        KitComponent::NanaDivider => match part {
            "root" | "surface" => true,
            "decor" => has_slot("decor"),
            _ => false,
        },
        KitComponent::NanaAvatar => match part {
            "root" | "surface" => true,
            "picture" => non_empty(&props.avatar_url),
            "fallback" => !non_empty(&props.avatar_url),
            "decor" => has_slot("decor"),
            _ => false,
        },
        KitComponent::NanaHeader => match part {
            "root" | "surface" | "titles" => true,
            "leading" => has_slot("leading"),
            "title" => has_slot("title") || non_empty(&props.title),
            "subtitle" => has_slot("subtitle") || non_empty(&props.subtitle),
            "trailing" => has_slot("trailing"),
            "body" => has_slot("default"),
            "decor" => has_slot("decor"),
            _ => false,
        },
        KitComponent::NanaListItem => match part {
            "root" | "surface" | "content" => true,
            "leading" => has_slot("leading"),
            "title" => has_slot("title") || non_empty(&props.title),
            "subtitle" => has_slot("subtitle") || non_empty(&props.subtitle),
            "body" => has_slot("default"),
            "trailing" => has_slot("trailing"),
            "decor" => has_slot("decor"),
            _ => false,
        },
        KitComponent::NanaAlert => match part {
            "root" | "surface" | "stripe" | "content" => true,
            "leading" => has_slot("leading"),
            "title" => has_slot("title") || non_empty(&props.title),
            "body" => non_empty(&props.text),
            "trailing" => has_slot("trailing"),
            "decor" => has_slot("decor"),
            _ => false,
        },
        KitComponent::NanaStat => match part {
            "root" | "surface" => true,
            "label" => has_slot("title") || non_empty(&props.label) || non_empty(&props.title),
            "value" => non_empty(&props.value),
            "delta" => non_empty(&props.delta),
            "trailing" => has_slot("trailing"),
            "body" => has_slot("default"),
            "decor" => has_slot("decor"),
            _ => false,
        },
        KitComponent::NanaCanvas => match part {
            "root" | "surface" => true,
            "decor" => has_slot("decor"),
            _ => false,
        },
    }
}

fn kit_budget_states(
    component: KitComponent,
    props: &KitProps,
    env: &StyleResolveEnv,
) -> BTreeMap<String, String> {
    let mut states = BTreeMap::new();
    states.insert(
        "variant".into(),
        props.variant.clone().unwrap_or_else(|| "default".into()),
    );
    states.insert("density".into(), props.density.as_str().into());
    states.insert(
        "reduced-motion".into(),
        state_bool(env.media.reduced_motion == nana_ui_core::MediaReducedMotion::Reduce),
    );
    if component == KitComponent::NanaListItem && props.active {
        states.insert("active".into(), "true".into());
        states.insert("selected".into(), "true".into());
    }
    if component == KitComponent::NanaProgress {
        let value = props.progress.unwrap_or(0.0);
        let fraction = props
            .max
            .filter(|max| *max > 0.0)
            .map(|max| (value / max).clamp(0.0, 1.0))
            .unwrap_or_else(|| value.clamp(0.0, 1.0));
        states.insert(
            "progress-variant".into(),
            match props.progress_variant {
                nanatype_template::ProgressVariant::Bar => "bar",
                nanatype_template::ProgressVariant::Ring => "ring",
            }
            .into(),
        );
        states.insert("complete".into(), state_bool(fraction >= 1.0));
    }
    states
}

fn kit_budget_nodes(
    ctx: &RenderCtx,
    component: KitComponent,
    props: &KitProps,
    slots: &BTreeMap<String, Vec<TemplateNode>>,
    env: &StyleResolveEnv,
) -> Vec<PartNode> {
    let skin = &ctx.input.skin;
    let Some(plan) = skin.shader_plan.as_deref() else {
        return Vec::new();
    };
    let Some(root_part) = super::kit::kit_part_id(component, "root", &skin.part_registry) else {
        return Vec::new();
    };
    if !plan.binds_contract(&root_part.contract) {
        return Vec::new();
    }
    super::kit::component_tree(
        component,
        &skin.part_registry,
        kit_budget_states(component, props, env),
        |part| kit_part_present(component, part, props, slots),
    )
    .map(|tree| tree.root)
    .into_iter()
    .collect()
}

#[allow(clippy::too_many_arguments)]
fn collect_template_budget_nodes(
    node: &TemplateNode,
    path: &mut Vec<NodeStep>,
    contract: &ContractId,
    ctx: &RenderCtx,
    item: Option<&ListItemOwned>,
    env: &StyleResolveEnv,
) -> Vec<PartNode> {
    if !template_part_visible_with_item(ctx, item, node.when.as_ref()) {
        return Vec::new();
    }
    let mut descendants = Vec::new();
    match &node.kind {
        TemplateNodeKind::Box { children, .. }
        | TemplateNodeKind::Row { children, .. }
        | TemplateNodeKind::Column { children, .. }
        | TemplateNodeKind::Marquee { children, .. }
        | TemplateNodeKind::DisplayTrack { children, .. }
        | TemplateNodeKind::LogFeed { children, .. } => {
            for (index, child) in children.iter().enumerate() {
                path.push(NodeStep::Child(index));
                descendants.extend(collect_template_budget_nodes(
                    child, path, contract, ctx, item, env,
                ));
                path.pop();
            }
        }
        TemplateNodeKind::List {
            bind,
            key_expr,
            reverse,
            max_items,
            item: item_node,
            ..
        } => {
            let max_items = max_items.map(usize::from).unwrap_or(64);
            if let Some(rows) =
                list_rows_snapshot(bind, key_expr.as_ref(), max_items, *reverse, ctx)
            {
                path.push(NodeStep::ListItem);
                for (_, row) in rows.iter() {
                    descendants.extend(collect_template_budget_nodes(
                        item_node,
                        path,
                        contract,
                        ctx,
                        Some(row),
                        env,
                    ));
                }
                path.pop();
            }
        }
        TemplateNodeKind::KitComponent {
            component,
            variant,
            density,
            props,
            slots,
            ..
        } => {
            for (slot, nodes) in slots {
                for (index, child) in nodes.iter().enumerate() {
                    path.push(NodeStep::KitSlot {
                        slot: slot.clone(),
                        index,
                    });
                    descendants.extend(collect_template_budget_nodes(
                        child, path, contract, ctx, item, env,
                    ));
                    path.pop();
                }
            }
            let props = kit_budget_props(props, variant, density, ctx, item);
            let mut kit = kit_budget_nodes(ctx, *component, &props, slots, env);
            if let Some(root) = kit.first_mut() {
                root.children.extend(descendants);
                descendants = kit;
            }
        }
        TemplateNodeKind::Text { .. }
        | TemplateNodeKind::RichText { .. }
        | TemplateNodeKind::RichTextReveal { .. }
        | TemplateNodeKind::Image { .. } => {}
    }

    if let Some(part) = ctx.template_parts.get(path) {
        let mut node = PartNode::new(PartId::new(contract.clone(), part.clone()));
        node.states = template_budget_states(ctx, env, item, true);
        node.children = descendants;
        return vec![node];
    }
    descendants
}

#[derive(Clone, PartialEq)]
struct TemplateBudgetKey {
    tree: PartTree,
    env: StyleResolveEnv,
}

fn template_budget_key(ctx: &RenderCtx, template_id: &str) -> Option<TemplateBudgetKey> {
    let skin = &ctx.input.skin;
    let plan = skin.shader_plan.as_deref()?;
    let contract = skin
        .part_registry
        .template_contract(template_id)
        .cloned()
        .unwrap_or_else(|| ContractId::new("template", template_id, 1));
    let mut env = template_style_env(ctx);
    if env.container.is_none() {
        env.container = Some(nanatype_style::ContainerContext {
            name: None,
            container_type: nana_ui_core::ContainerType::Size,
            width: env.media.width,
            height: env.media.height,
        });
    }
    let mut root = PartNode::new(PartId::new(contract.clone(), "root"));
    root.states = template_budget_states(ctx, &env, None, true);
    let mut path = vec![NodeStep::Root];
    root.children = collect_template_budget_nodes(
        &ctx.input.template.root,
        &mut path,
        &contract,
        ctx,
        None,
        &env,
    );
    if !plan.binds_contract(&contract)
        && !root
            .children
            .iter()
            .any(|child| plan_touches_tree(plan, child))
    {
        return None;
    }
    Some(TemplateBudgetKey {
        tree: PartTree::new(root),
        env,
    })
}

fn plan_touches_tree(plan: &nanatype_style::ShaderPlan, node: &PartNode) -> bool {
    plan.binds_part(&node.part)
        || node
            .children
            .iter()
            .any(|child| plan_touches_tree(plan, child))
}

fn install_template_shader_admission(
    ctx: RenderCtx,
    template_id: String,
    decision: Signal<RuntimeShaderDecision>,
) {
    let key_ctx = ctx.clone();
    let key = computed(move || template_budget_key(&key_ctx, &template_id));
    watch_effect(move || match key.get() {
        None => {
            decision.set_if_changed(RuntimeShaderDecision::Unmanaged);
        }
        Some(key) => {
            match RuntimeShaderDecision::from_part_tree(&ctx.input.skin, &key.tree, &key.env) {
                Ok(next) => {
                    decision.set_if_changed(next);
                }
                Err(errors) => {
                    let already_denied = decision
                        .with_untracked(|current| *current == RuntimeShaderDecision::Denied);
                    if !already_denied {
                        RuntimeShaderDecision::report_denied(&ctx.input.skin, &errors);
                    }
                    decision.set_if_changed(RuntimeShaderDecision::Denied);
                }
            }
        }
    });
}

fn template_scene_touches_shader(input: &SceneInput, template_id: &str) -> bool {
    let Some(plan) = input.skin.shader_plan.as_deref() else {
        return false;
    };
    let contract = input
        .skin
        .part_registry
        .template_contract(template_id)
        .cloned()
        .unwrap_or_else(|| ContractId::new("template", template_id, 1));
    plan.binds_contract(&contract) || template_node_touches_plan(&input.template.root, input, plan)
}

fn template_node_touches_plan(
    node: &TemplateNode,
    input: &SceneInput,
    plan: &nanatype_style::ShaderPlan,
) -> bool {
    match &node.kind {
        TemplateNodeKind::Box { children, .. }
        | TemplateNodeKind::Row { children, .. }
        | TemplateNodeKind::Column { children, .. }
        | TemplateNodeKind::Marquee { children, .. }
        | TemplateNodeKind::DisplayTrack { children, .. }
        | TemplateNodeKind::LogFeed { children, .. } => children
            .iter()
            .any(|child| template_node_touches_plan(child, input, plan)),
        TemplateNodeKind::List { item, .. } => template_node_touches_plan(item, input, plan),
        TemplateNodeKind::KitComponent {
            component, slots, ..
        } => {
            super::kit::kit_part_id(*component, "root", &input.skin.part_registry)
                .is_some_and(|part| plan.binds_contract(&part.contract))
                || slots
                    .values()
                    .flatten()
                    .any(|child| template_node_touches_plan(child, input, plan))
        }
        TemplateNodeKind::Text { .. }
        | TemplateNodeKind::RichText { .. }
        | TemplateNodeKind::RichTextReveal { .. }
        | TemplateNodeKind::Image { .. } => false,
    }
}

/// Render a declarative [`TemplateSpec`] into a reactive NanaUI view tree.
pub fn render_scene(mut input: SceneInput) -> AnyView {
    // Fields bound to `{ param = … }` take this overlay's values.
    input.template = input.template.with_params(&input.params);
    let template_id = resolve_template_id(&input.template).to_owned();
    let force_universal = input.force_universal;
    let compat = super::compat::check_skin_template(&input.skin, &input.template);
    if !compat.compatible {
        nanatype_diag::report!(
            crate::diag::SKIN_TEMPLATE_INCOMPATIBLE;
            "skin={} template={} reasons={}",
            input.skin.meta.id,
            template_id,
            compat.reasons.join("; ")
        );
    }
    let ds = Arc::new(input.skin.effective_design_system().clone());
    let materials_enabled = super::super::materials::enabled(input.stage);
    let overscan = input.template.overscan;
    let size_sig = input.size;

    let outer = widget(Stack::fill_column(0.0).with_layout(move |l| {
        l.padding_top = Some(LengthSpec::Px(overscan));
        l.padding_right = Some(LengthSpec::Px(overscan));
        l.padding_bottom = Some(LengthSpec::Px(overscan));
        l.padding_left = Some(LengthSpec::Px(overscan));
        l.position = PositionSpec::Relative;
        l.overflow_x = OverflowSpec::Visible;
        l.overflow_y = OverflowSpec::Visible;
    }));

    let chrome = input.stage.chrome;
    if !compat.compatible && !force_universal {
        let placeholder =
            render_compat_placeholder(&template_id, &compat, &ds, chrome.locale.get_untracked());
        return outer.children(placeholder).into_any();
    }
    if input
        .skin
        .part_registry
        .template_contract(&template_id)
        .is_none()
        && let Some((compiled, registry)) =
            external_template_style(input.skin.clone(), input.template.clone(), &template_id)
    {
        let mut rebound = (*input.skin).clone();
        rebound.part_registry = registry;
        rebound.style.compiled = compiled;
        for error in rebound.rebuild_style_shader_plan() {
            nanatype_diag::report!(
                crate::diag::SKIN_STYLE_SHADER_BUDGET;
                "skin={} template={} shader budget: {}",
                rebound.skin.meta.id,
                template_id,
                error.message
            );
        }
        input.skin = Arc::new(rebound);
    }

    let fit = input.template.fit;
    let design_size = [
        input.template.default_size[0].max(1.0),
        input.template.default_size[1].max(1.0),
    ];
    let mut template_parts = BTreeMap::new();
    for export in &input.template.parts {
        for binding in &export.bindings {
            template_parts.insert(binding.path.clone(), export.name.clone());
        }
    }
    // Components sit inside the template's root, so a skin can address them as
    // `template[data-template="nanatype.clock"] nana-frame`.
    let style_parents = input
        .skin
        .part_registry
        .template_contract(&template_id)
        .map(|contract| PartNode::new(contract.part("root")))
        .into_iter()
        .collect::<Vec<_>>();
    let mut ctx = RenderCtx {
        scene: input.stage.scene,
        chrome,
        display: input.stage.display,
        plugins: input.stage.plugin,
        input: input.clone(),
        design_system: ds,
        materials_enabled,
        item: None,
        key_suffix: None,
        slot_text: None,
        style_parents: Arc::new(style_parents),
        part_path: Arc::new(vec![NodeStep::Root]),
        part_ancestors: Arc::new(Vec::new()),
        template_parts: Arc::new(template_parts),
        containers: Arc::new(Vec::new()),
        display_reveal: None,
        shader_admission: Arc::new(RuntimeShaderAdmission::unmanaged()),
    };
    let shader_admission = if template_scene_touches_shader(&ctx.input, &template_id) {
        let (admission, decision) = RuntimeShaderAdmission::dynamic();
        ctx.shader_admission = Arc::new(admission.clone());
        install_template_shader_admission(ctx.clone(), template_id.clone(), decision);
        admission
    } else {
        RuntimeShaderAdmission::unmanaged()
    };
    let _shader_admission_guard = enter_scene_shader_admission(shader_admission);
    let root_runtime = TemplatePartRuntime::new(&ctx, "root", None);
    let mut content_ctx = ctx.clone();
    if let Some(runtime) = &root_runtime {
        content_ctx.containers = runtime.child_containers(&ctx.containers);
    }
    let content = render_node(&input.template.root, &content_ctx);
    let content = match root_runtime {
        Some(runtime) => runtime.wrap(content),
        None => content,
    };
    let content = match fit {
        TemplateFit::Reflow => content,
        TemplateFit::Scale => fit_to_bounds(content, size_sig, overscan, design_size),
    };
    outer.children(content).into_any()
}

/// Lay `content` out at the template's designed dimensions and scale it down to
/// fit both width and height, so a fixed composition keeps its proportions in
/// shorter or narrower windows instead of spilling out of its frame.
fn fit_to_bounds(
    content: AnyView,
    size: Signal<[f32; 2]>,
    overscan: f32,
    design_size: [f32; 2],
) -> AnyView {
    widget(Stack::column(0.0))
        .bind(move |st: &mut Stack| {
            let [w, h] = size.get();
            let inner_w = (w - overscan * 2.0).max(1.0);
            let inner_h = (h - overscan * 2.0).max(1.0);
            let sx = inner_w / design_size[0];
            let sy = inner_h / design_size[1];
            let scale = sx.min(sy).clamp(0.25, 1.0);
            let l = st.layout_mut();
            l.flex_shrink = Some(0.0);
            l.width = Some(LengthSpec::Px(inner_w / scale));
            l.height = Some(LengthSpec::Px(inner_h / scale));
            l.transforms.transform =
                (scale < 1.0).then(|| super::super::surface::affine(0.0, 0.0, 0.0, scale));
            l.transforms.origin = Some(nana_ui_core::TransformOrigin {
                x: LengthSpec::Px(0.0),
                y: LengthSpec::Px(0.0),
            });
        })
        .children(content)
        .into_any()
}

fn size_to_len(spec: SizeSpec) -> LengthSpec {
    match spec {
        SizeSpec::Auto => LengthSpec::Shrink,
        SizeSpec::Fill => LengthSpec::Fill,
        SizeSpec::Px(v) => LengthSpec::Px(v),
        SizeSpec::Percent(v) => LengthSpec::Percent(v),
    }
}

pub(crate) fn apply_node_layout(l: &mut LayoutStyle, nl: &NodeLayout) {
    if let Some(w) = nl.width {
        l.width = Some(size_to_len(w));
    }
    if let Some(h) = nl.height {
        l.height = Some(size_to_len(h));
    }
    if let Some(v) = nl.min_width {
        l.min_width = Some(LengthSpec::Px(v));
    }
    if let Some(v) = nl.max_width {
        l.max_width = Some(LengthSpec::Px(v));
    }
    if let Some(v) = nl.min_height {
        l.min_height = Some(LengthSpec::Px(v));
    }
    if let Some(v) = nl.max_height {
        l.max_height = Some(LengthSpec::Px(v));
    }
    if let Some(v) = nl.flex_grow {
        l.flex_grow = Some(v);
    }
    if let Some(v) = nl.flex_shrink {
        l.flex_shrink = Some(v);
    }
    for (slot, side) in [
        (&mut l.padding_top, nl.padding.top),
        (&mut l.padding_right, nl.padding.right),
        (&mut l.padding_bottom, nl.padding.bottom),
        (&mut l.padding_left, nl.padding.left),
        (&mut l.margin_top, nl.margin.top),
        (&mut l.margin_right, nl.margin.right),
        (&mut l.margin_bottom, nl.margin.bottom),
        (&mut l.margin_left, nl.margin.left),
    ] {
        if let Some(v) = side {
            *slot = Some(LengthSpec::Px(v));
        }
    }
    if nl.position == PositionMode::Relative {
        l.position = PositionSpec::Relative;
    }
    if nl.position == PositionMode::Absolute {
        l.position = PositionSpec::Absolute;
        if !nl.inset.is_unset() {
            let [top, right, bottom, left] = nl
                .inset
                .sides()
                .map(|side| side.and_then(InsetSide::px).map(LengthSpec::Px));
            l.offset_top = top;
            l.offset_right = right;
            l.offset_bottom = bottom;
            l.offset_left = left;
        } else if let Some(anchor) = nl.anchor {
            use nanatype_template::Anchor;
            let [ox, oy] = nl.offset.unwrap_or([0.0, 0.0]);
            match anchor {
                Anchor::TopLeft | Anchor::Left | Anchor::BottomLeft => {
                    l.offset_left = Some(LengthSpec::Px(ox));
                }
                Anchor::TopRight | Anchor::Right | Anchor::BottomRight => {
                    l.offset_right = Some(LengthSpec::Px(-ox));
                }
                Anchor::Top | Anchor::Center | Anchor::Bottom => {
                    let w = match nl.width {
                        Some(SizeSpec::Px(w)) => w,
                        _ => 0.0,
                    };
                    l.offset_left = Some(calc(50.0, -w * 0.5 + ox));
                }
            }
            match anchor {
                Anchor::TopLeft | Anchor::Top | Anchor::TopRight => {
                    l.offset_top = Some(LengthSpec::Px(oy));
                }
                Anchor::BottomLeft | Anchor::Bottom | Anchor::BottomRight => {
                    l.offset_bottom = Some(LengthSpec::Px(-oy));
                }
                Anchor::Left | Anchor::Center | Anchor::Right => {
                    let h = match nl.height {
                        Some(SizeSpec::Px(h)) => h,
                        _ => 0.0,
                    };
                    l.offset_top = Some(calc(50.0, -h * 0.5 + oy));
                }
            }
        } else if let Some([ox, oy]) = nl.offset {
            l.offset_left = Some(LengthSpec::Px(ox));
            l.offset_top = Some(LengthSpec::Px(oy));
        }
    }
    if nl.z_index != 0 {
        l.z_index = Some(i32::from(nl.z_index));
    }
    if nl.opacity < 1.0 {
        l.opacity = Some(nl.opacity);
    }
    if nl.rotate != 0.0 {
        l.transforms.transform = Some(affine(0.0, 0.0, nl.rotate, 1.0));
    }
    if nl.clip {
        l.overflow_x = OverflowSpec::Hidden;
        l.overflow_y = OverflowSpec::Hidden;
    }
}

fn map_align(a: AxisAlign) -> AlignSpec {
    match a {
        AxisAlign::Start => AlignSpec::Start,
        AxisAlign::Center => AlignSpec::Center,
        AxisAlign::End => AlignSpec::End,
        AxisAlign::Stretch => AlignSpec::Stretch,
    }
}

fn map_justify(j: JustifyContent) -> JustifySpec {
    match j {
        JustifyContent::Start => JustifySpec::Start,
        JustifyContent::Center => JustifySpec::Center,
        JustifyContent::End => JustifySpec::End,
        JustifyContent::SpaceBetween => JustifySpec::SpaceBetween,
        JustifyContent::SpaceAround => JustifySpec::SpaceAround,
    }
}

fn attach_when<C: ComponentView + StyledComponent, K>(
    el: El<C, K>,
    when: Option<&Condition>,
    ctx: &RenderCtx,
) -> El<C, K> {
    let Some(cond) = when.cloned() else {
        return el;
    };
    let ctx = ctx.clone();
    el.visible(move || ctx.eval_now(|eval_ctx| eval_condition(&cond, eval_ctx)))
}

/// A list's own stack: a column filling the width, or a row of items.
fn list_stack(row: bool, gap: f32) -> Stack {
    if row {
        Stack::row(gap)
            .align(nana_ui_core::AlignSpec::Center)
            .with_layout(max_content)
    } else {
        Stack::column(gap).with_layout(|l| l.width = Some(LengthSpec::Fill))
    }
}

/// As wide as the content on one line, never squeezed by its parent.
fn max_content(l: &mut LayoutStyle) {
    l.flex_shrink = Some(0.0);
    l.width = Some(LengthSpec::MaxContent);
}

struct MarqueeGuard {
    runtime: Arc<super::meta::OverlayRuntime>,
}

impl MarqueeGuard {
    fn new(runtime: Arc<super::meta::OverlayRuntime>) -> Self {
        runtime.enter_marquee();
        Self { runtime }
    }
}

impl Drop for MarqueeGuard {
    fn drop(&mut self) {
        self.runtime.leave_marquee();
    }
}

/// How far the line has moved at `now_ms`: one turn is `width + gap`.
pub fn marquee_offset(now_ms: u64, speed: f32, width: f32, gap: f32, reverse: bool) -> f32 {
    let period = width + gap;
    if period <= 0.0 || speed <= 0.0 {
        return 0.0;
    }
    let travelled = (now_ms as f64 * f64::from(speed) / 1000.0) % f64::from(period);
    let x = travelled as f32;
    if reverse { x - period } else { -x }
}

#[allow(clippy::too_many_arguments)]
fn render_marquee(
    ctx: &RenderCtx,
    id: Option<&String>,
    when: Option<&Condition>,
    layout: &NodeLayout,
    speed: f32,
    gap: f32,
    reverse: bool,
    children: &[TemplateNode],
) -> AnyView {
    let nl = layout.clone();
    let content_w = signal(0.0_f32);
    let content_h = signal(0.0_f32);
    let view_w = signal(0.0_f32);
    let now = ctx.display.now;
    let reduced = ctx.chrome.reduced_motion;
    // Children side by side, as one copy of the line.
    let copy = |ctx: &RenderCtx| -> AnyView {
        let views: Vec<AnyView> = render_children(children, ctx);
        widget(
            Stack::row(0.0)
                .align(nana_ui_core::AlignSpec::Center)
                .with_layout(max_content),
        )
        .children(views)
        .into_any()
    };
    let moving = move || speed > 0.0 && content_w.get() > view_w.get() + 0.5 && !reduced.get();
    let first = widget(Stack::row(0.0).with_layout(max_content))
        .on(move |e: &SizeChanged| {
            content_w.set_if_changed(e.width);
            content_h.set_if_changed(e.height);
        })
        .children(copy(ctx));
    // The second copy follows the first so the line closes up as it turns;
    // its keys get their own suffix.
    let twin_ctx = RenderCtx {
        key_suffix: Some(match &ctx.key_suffix {
            Some(prev) => format!("{prev}.marquee2"),
            None => "marquee2".to_owned(),
        }),
        ..ctx.clone()
    };
    let second = widget(Stack::row(0.0).with_layout(max_content))
        .visible(moving)
        .children(copy(&twin_ctx));
    let guard = Arc::new(MarqueeGuard::new(ctx.display.runtime()));
    let track = widget(
        Stack::row(gap)
            .align(nana_ui_core::AlignSpec::Center)
            .with_layout(|l| {
                // Out of the flow, so the marquee's width cannot squeeze it.
                max_content(l);
                l.position = PositionSpec::Absolute;
                l.offset_left = Some(LengthSpec::Px(0.0));
                l.offset_top = Some(LengthSpec::Px(0.0));
            }),
    )
    .bind(move |s: &mut Stack| {
        let _alive = &guard;
        let dx = if moving() {
            marquee_offset(now.get(), speed, content_w.get(), gap, reverse)
        } else {
            0.0
        };
        s.layout_mut().transforms.transform = (dx != 0.0).then(|| affine(dx, 0.0, 0.0, 1.0));
    })
    .children((first, second));
    let mut el = widget(
        Stack::row(0.0)
            .align(nana_ui_core::AlignSpec::Center)
            .with_layout(move |l| {
                l.width = Some(LengthSpec::Fill);
                l.min_width = Some(LengthSpec::Px(0.0));
                l.position = PositionSpec::Relative;
                l.overflow_x = OverflowSpec::Hidden;
                l.overflow_y = OverflowSpec::Hidden;
                apply_node_layout(l, &nl);
            }),
    )
    // As tall as the line it holds.
    .bind(move |s: &mut Stack| {
        let h = content_h.get();
        if h > 0.0 {
            s.layout_mut().min_height = Some(LengthSpec::Px(h));
        }
    })
    .on(move |e: &SizeChanged| {
        view_w.set_if_changed(e.width);
    });
    if let Some(key) = ctx.scoped_key(id) {
        el = el.key(key);
    }
    el = attach_when(el, when, ctx);
    el.children(track).into_any()
}

fn render_node(node: &TemplateNode, ctx: &RenderCtx) -> AnyView {
    let public_part = ctx.template_parts.get(ctx.part_path.as_ref()).cloned();
    let runtime = public_part
        .as_deref()
        .and_then(|part| TemplatePartRuntime::new(ctx, part, node.when.as_ref()));
    let mut child_ctx = ctx.clone();
    if let Some(part) = &public_part {
        Arc::make_mut(&mut child_ctx.part_ancestors).push(part.clone());
    }
    if let Some(runtime) = &runtime {
        child_ctx.containers = runtime.child_containers(&ctx.containers);
    }
    let view = match &node.kind {
        TemplateNodeKind::Box { .. } => render_box_node(node, &child_ctx),
        TemplateNodeKind::Row { .. } => render_row_node(node, &child_ctx),
        TemplateNodeKind::Column { .. } => render_column_node(node, &child_ctx),
        TemplateNodeKind::Marquee { .. } => render_marquee_node(node, &child_ctx),
        TemplateNodeKind::Text { .. } => render_text_node(node, &child_ctx),
        TemplateNodeKind::RichText { .. } => render_rich_text_node(node, &child_ctx),
        TemplateNodeKind::RichTextReveal { .. } => render_rich_text_reveal_node(node, &child_ctx),
        TemplateNodeKind::DisplayTrack { .. } => render_display_track_node(node, &child_ctx),
        TemplateNodeKind::LogFeed { .. } => render_log_feed_node(node, &child_ctx),
        TemplateNodeKind::Image { .. } => render_image_node(node, &child_ctx),
        TemplateNodeKind::List { .. } => render_list_node(node, &child_ctx),
        TemplateNodeKind::KitComponent { .. } => render_kit_component_node(node, &child_ctx),
    };
    match runtime {
        Some(runtime) => runtime.wrap(view),
        None => view,
    }
}

fn render_children(children: &[TemplateNode], ctx: &RenderCtx) -> Vec<AnyView> {
    children
        .iter()
        .enumerate()
        .map(|(index, child)| render_node(child, &ctx.with_step(NodeStep::Child(index))))
        .collect()
}

impl RenderCtx {
    fn with_step(&self, step: NodeStep) -> Self {
        let mut ctx = self.clone();
        Arc::make_mut(&mut ctx.part_path).push(step);
        ctx
    }
}

fn template_style_env(ctx: &RenderCtx) -> StyleResolveEnv {
    let [width, height] = ctx.input.size.get();
    let mut env = StyleResolveEnv::default();
    env.media.width = width.max(0.0);
    env.media.height = height.max(0.0);
    env.media.reduced_motion = if ctx.input.stage.chrome.reduced_motion.get() {
        nana_ui_core::MediaReducedMotion::Reduce
    } else {
        nana_ui_core::MediaReducedMotion::NoPreference
    };
    set_container_sources(&mut env, &ctx.containers);
    env
}

fn template_part_visible(ctx: &RenderCtx, when: Option<&Condition>) -> bool {
    when.is_none_or(|cond| ctx.eval_now(|eval_ctx| eval_condition(cond, eval_ctx)))
}

fn template_part_selected(ctx: &RenderCtx) -> bool {
    let Some(item) = ctx.item else {
        return false;
    };
    let item = item.get();
    template_item_selected(Some(item.as_ref()))
}

fn template_item_selected(item: Option<&ListItemOwned>) -> bool {
    match item {
        Some(ListItemOwned::Lyric(line)) => line.active,
        Some(ListItemOwned::Generic(fields)) => fields
            .get("selected")
            .or_else(|| fields.get("active"))
            .is_some_and(BindingValue::is_truthy),
        Some(ListItemOwned::History(_) | ListItemOwned::Chat(_) | ListItemOwned::Song(..))
        | None => false,
    }
}

#[derive(Clone, Copy)]
struct TemplatePartVisualState {
    visible: bool,
    hover: bool,
    active: bool,
    focus: bool,
    focus_visible: bool,
    focus_within: bool,
    selected: bool,
}

fn write_template_part_states(
    states: &mut BTreeMap<String, String>,
    ctx: &RenderCtx,
    env: &StyleResolveEnv,
    visual: TemplatePartVisualState,
) {
    let width = env.media.width;
    let height = env.media.height;
    states.insert(
        "width-class".into(),
        if width < 320.0 {
            "narrow"
        } else if width < 720.0 {
            "regular"
        } else {
            "wide"
        }
        .into(),
    );
    states.insert(
        "height-class".into(),
        if height < 240.0 {
            "short"
        } else if height < 480.0 {
            "regular"
        } else {
            "tall"
        }
        .into(),
    );
    states.insert(
        "orientation".into(),
        if (width - height).abs() < 1.0 {
            "square"
        } else if width > height {
            "landscape"
        } else {
            "portrait"
        }
        .into(),
    );
    states.insert(
        "reduced-motion".into(),
        if env.media.reduced_motion == nana_ui_core::MediaReducedMotion::Reduce {
            "true"
        } else {
            "false"
        }
        .into(),
    );
    states.insert("visible".into(), state_bool(visual.visible));
    states.insert("hover".into(), state_bool(visual.hover));
    states.insert("active".into(), state_bool(visual.active));
    states.insert("focus".into(), state_bool(visual.focus));
    states.insert("focus-visible".into(), state_bool(visual.focus_visible));
    states.insert("focus-within".into(), state_bool(visual.focus_within));
    states.insert("selected".into(), state_bool(visual.selected));
    states.insert(
        "single-line".into(),
        state_bool(ctx.input.single_line.get()),
    );
}

fn template_budget_states(
    ctx: &RenderCtx,
    env: &StyleResolveEnv,
    item: Option<&ListItemOwned>,
    visible: bool,
) -> BTreeMap<String, String> {
    let mut states = BTreeMap::new();
    write_template_part_states(
        &mut states,
        ctx,
        env,
        TemplatePartVisualState {
            visible,
            hover: false,
            active: false,
            focus: false,
            focus_visible: false,
            focus_within: false,
            selected: template_item_selected(item),
        },
    );
    states
}

fn template_part_states(
    ctx: &RenderCtx,
    env: &StyleResolveEnv,
    signals: &TemplatePartSignals,
    visible: bool,
) -> BTreeMap<String, String> {
    let focus_within = signals.focus_within.get();
    let mut states = BTreeMap::new();
    write_template_part_states(
        &mut states,
        ctx,
        env,
        TemplatePartVisualState {
            visible,
            hover: signals.interactive.hovered(),
            active: signals.interactive.active(),
            focus: signals.interactive.focused() || focus_within,
            focus_visible: signals.interactive.focus_visible() || focus_within,
            focus_within,
            selected: signals.interactive.selected() || template_part_selected(ctx),
        },
    );
    states
}

fn template_part_visible_with_item(
    ctx: &RenderCtx,
    item: Option<&ListItemOwned>,
    when: Option<&Condition>,
) -> bool {
    when.is_none_or(|cond| ctx.eval_with_item(item, |eval_ctx| eval_condition(cond, eval_ctx)))
}

fn state_bool(value: bool) -> String {
    if value { "true" } else { "false" }.to_owned()
}

impl TemplatePartRuntime {
    fn new(ctx: &RenderCtx, part: &str, when: Option<&Condition>) -> Option<Self> {
        let resolver = TemplatePartStyleResolver::new(ctx, part)?;
        let signals = TemplatePartSignals {
            size: signal(None::<[f32; 2]>),
            interactive: interactive_state(),
            focus_within: signal(false),
        };
        let initial_patch = untrack(|| {
            let env = template_style_env(ctx);
            let visible = template_part_visible(ctx, when);
            let states = template_part_states(ctx, &env, &signals, visible);
            resolver.resolve(&env, states, &ctx.input.skin.style)
        });
        let (container_type, names) = container_declaration(&initial_patch);
        let container = ContainerSource::new(ContainerBoxState {
            measured: None,
            container_type,
            names,
        });
        Some(Self {
            resolver,
            ctx: ctx.clone(),
            when: when.cloned(),
            signals,
            container,
            initial_patch,
        })
    }

    fn child_containers(&self, base: &Arc<Vec<ContainerSource>>) -> Arc<Vec<ContainerSource>> {
        let mut sources = (**base).clone();
        sources.push(self.container);
        Arc::new(sources)
    }

    fn wrap(self, view: AnyView) -> AnyView {
        let Self {
            resolver,
            ctx,
            when,
            signals,
            container,
            initial_patch,
        } = self;
        let mut base_stack = Stack::column(0.0);
        let base_layout = base_stack.layout_mut().clone();
        let patch_resolver = resolver.clone();
        let patch_ctx = ctx.clone();
        let patch_when = when.clone();
        let patch_signal = computed(move || {
            let env = template_style_env(&patch_ctx);
            let visible = template_part_visible(&patch_ctx, patch_when.as_ref());
            let states = template_part_states(&patch_ctx, &env, &signals, visible);
            patch_resolver.resolve(&env, states, &patch_ctx.input.skin.style)
        });
        let kit = KitContext {
            skin: ctx.input.skin.clone(),
            ds: ctx.design_system.clone(),
            urls: ctx.input.urls.clone(),
            materials_enabled: ctx.materials_enabled,
            stage: Some(ctx.input.stage),
            dialogue_source: ctx.input.dialogue_source,
            style_parents: Arc::new(Vec::new()),
            style_env: StyleResolveEnv::default(),
            shader_admission: Some(Arc::clone(&ctx.shader_admission)),
            reactive_style: None,
            size_tracker: None,
        };
        apply_reactive_style_patch(&kit, &initial_patch, &base_layout, &mut base_stack);
        let (initial_surface, layers) =
            reactive_host_layers(&kit, &initial_patch, patch_signal, vec![view]);
        let reduced_motion = ctx.input.stage.chrome.reduced_motion.get_untracked()
            || !ctx
                .input
                .stage
                .chrome
                .settings
                .with(|settings| settings.skin.motion);
        let motion_node = css_motion_node(
            &ctx.input.skin,
            std::iter::once(&initial_patch),
            reduced_motion,
        );
        let transitions = css_transition_implicits(&initial_patch, reduced_motion);
        let measures_container = resolver.style.has_container_queries();
        let size = signals.size;
        let handle = signals.interactive;
        let focus_within = signals.focus_within;
        let when_bind = when;
        let ctx_bind = ctx;
        let initial_layout_patch = initial_patch;
        let layout_urls = Arc::clone(&ctx_bind.input.urls);
        render_surface_with_layers_exact_by(
            Some(&initial_surface),
            base_stack,
            move |layout| {
                reapply_surface_owned_style_ops(&initial_layout_patch, layout);
                rewrite_layout_asset_urls(layout, &layout_urls);
            },
            None,
            layers,
            move |mut el| {
                if !transitions.is_empty() {
                    el = el.animate(transitions);
                }
                if let Some(node) = motion_node {
                    el = el.node_ref(node);
                }
                if measures_container {
                    el = el.on(move |event: &SizeChanged| {
                        size.set_if_changed(Some([event.width, event.height]));
                    });
                }
                el.on(move |event: &FocusWithinChanged| {
                    focus_within.set_if_changed(event.focused);
                })
                .track_interactive_state(handle, TEMPLATE_PART_INTERACTION_MASK)
                .bind(move |stack: &mut Stack| {
                    let patch = patch_signal.get();
                    let (container_type, names) = container_declaration(&patch);
                    container.set_state(ContainerBoxState {
                        measured: size.get(),
                        container_type,
                        names,
                    });
                    apply_reactive_style_patch(&kit, &patch, &base_layout, stack);
                    if !template_part_visible(&ctx_bind, when_bind.as_ref()) {
                        stack.layout_mut().hidden = true;
                    }
                })
            },
        )
    }
}

struct ExternalTemplateStyleEntry {
    skin: Weak<PreparedSkin>,
    template: Weak<TemplateSpec>,
    style: Option<Arc<nanatype_style::CompiledSkinStyle>>,
    registry: Option<Arc<nanatype_style::PartRegistry>>,
}

type ExternalTemplateStyleKey = (usize, usize);
type ExternalTemplateStyleCache =
    Mutex<Vec<(ExternalTemplateStyleKey, ExternalTemplateStyleEntry)>>;

static EXTERNAL_TEMPLATE_STYLES: LazyLock<ExternalTemplateStyleCache> =
    LazyLock::new(|| Mutex::new(Vec::new()));

/// Bind an already-compiled skin sheet to a template package contract that was
/// installed after the skin itself. CSS is never reparsed; only selector
/// bindings and the part index are rebuilt and cached per live pair.
fn external_template_style(
    skin: Arc<PreparedSkin>,
    template: Arc<TemplateSpec>,
    template_id: &str,
) -> Option<(
    Arc<nanatype_style::CompiledSkinStyle>,
    Arc<nanatype_style::PartRegistry>,
)> {
    let key = (Arc::as_ptr(&skin) as usize, Arc::as_ptr(&template) as usize);
    let mut cache = EXTERNAL_TEMPLATE_STYLES
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    cache.retain(|(_, entry)| entry.skin.strong_count() > 0 && entry.template.strong_count() > 0);
    if let Some((_, entry)) = cache.iter().find(|(cached, _)| *cached == key) {
        return entry.style.clone().zip(entry.registry.clone());
    }
    let compiled = skin.compiled_style();
    let mut registry = (*skin.part_registry).clone();
    let built = match template.register_template_parts_for_id(template_id, &mut registry) {
        Ok(_) => match compiled.with_registry(&registry) {
            Ok(style) => Some((Arc::new(style), Arc::new(registry))),
            Err(errors) => {
                for error in errors {
                    nanatype_diag::report!(
                        crate::diag::SKIN_STYLE_REBIND_FAILED;
                        "skin={} template={} part-style: {}",
                        skin.meta.id,
                        template_id,
                        error.message
                    );
                }
                None
            }
        },
        Err(error) => {
            nanatype_diag::report!(
                crate::diag::SKIN_STYLE_REBIND_FAILED;
                "skin={} template={} contract: {}",
                skin.meta.id,
                template_id,
                error
            );
            None
        }
    };
    if cache.len() >= 64 {
        cache.remove(0);
    }
    cache.push((
        key,
        ExternalTemplateStyleEntry {
            skin: Arc::downgrade(&skin),
            template: Arc::downgrade(&template),
            style: built.as_ref().map(|(style, _)| style.clone()),
            registry: built.as_ref().map(|(_, registry)| registry.clone()),
        },
    ));
    built
}

#[inline(never)]
fn render_box_node(node: &TemplateNode, ctx: &RenderCtx) -> AnyView {
    let (id, when, layout) = (&node.id, &node.when, &node.layout);
    let TemplateNodeKind::Box {
        surface: role,
        children,
    } = &node.kind
    else {
        unreachable!()
    };

    let surface_spec_opt = ctx.design_system.resolve_surface(role);
    let needs_accent = surface_spec_opt.is_some_and(surface_uses_dynamic_accent);
    let build_surface_now = |accent: Option<Rgba8>| -> Surface {
        match surface_spec_opt {
            Some(spec) => {
                let frame_url = spec
                    .frame
                    .as_ref()
                    .and_then(|f| ctx.input.urls.get(&format!("skin:{}", f.image)).cloned());
                Surface::from_design_surface(
                    &ctx.input.skin,
                    &ctx.design_system,
                    spec,
                    accent,
                    frame_url,
                    ctx.materials_enabled,
                )
            }
            None => Surface::default(),
        }
    };

    let init_accent = if needs_accent {
        untrack(|| ctx.input.media.with(|m| m.cover_accent))
    } else {
        None
    };
    let init_surface = build_surface_now(init_accent);
    let surface_padding = surface_spec_opt.map(|s| layout.padding.unwrap_or(s.padding).to_ltrb());
    let views: Vec<AnyView> = render_children(children, ctx);

    render_surface_with_layers_by(
        Some(&init_surface),
        Stack::column(0.0),
        move |l| {
            l.min_width = Some(LengthSpec::Px(0.0));
            l.min_height = Some(LengthSpec::Px(0.0));
            l.position = PositionSpec::Relative;
            apply_node_layout(l, layout);
            if let Some([left, top, right, bottom]) = surface_padding {
                l.padding_left = Some(LengthSpec::Px(left));
                l.padding_top = Some(LengthSpec::Px(top));
                l.padding_right = Some(LengthSpec::Px(right));
                l.padding_bottom = Some(LengthSpec::Px(bottom));
            }
        },
        ctx.scoped_key(id.as_ref()),
        SurfaceLayers::with_content(views),
        |mut el| {
            if needs_accent {
                let nl = layout.clone();
                let role = role.clone();
                let ds = ctx.design_system.clone();
                let skin = ctx.input.skin.clone();
                let urls = ctx.input.urls.clone();
                let materials_enabled = ctx.materials_enabled;
                let media_sig = ctx.input.media;
                el = el.bind(move |s: &mut Stack| {
                    let accent = media_sig.with(|m| m.cover_accent);
                    let surf = match ds.resolve_surface(&role) {
                        Some(spec) => {
                            let frame_url = spec
                                .frame
                                .as_ref()
                                .and_then(|f| urls.get(&format!("skin:{}", f.image)).cloned());
                            Surface::from_design_surface(
                                &skin,
                                &ds,
                                spec,
                                accent,
                                frame_url,
                                materials_enabled,
                            )
                        }
                        None => Surface::default(),
                    };
                    restyle_surface(s, &surf);
                    restyle(s, |l| {
                        apply_node_layout(l, &nl);
                    });
                });
            }
            attach_when(el, when.as_ref(), ctx)
        },
    )
}

#[inline(never)]
fn render_row_node(node: &TemplateNode, ctx: &RenderCtx) -> AnyView {
    let (id, when, layout) = (&node.id, &node.when, &node.layout);
    let TemplateNodeKind::Row {
        gap,
        align,
        justify,
        wrap,
        children,
    } = &node.kind
    else {
        unreachable!()
    };
    let nl = layout.clone();
    let stack = Stack::row(*gap)
        .align(map_align(*align))
        .justify(map_justify(*justify))
        .wrap(*wrap)
        .with_layout(|l| {
            l.min_width = Some(LengthSpec::Px(0.0));
            l.min_height = Some(LengthSpec::Px(0.0));
            apply_node_layout(l, &nl);
        });
    let mut el = widget(stack);
    if let Some(key) = ctx.scoped_key(id.as_ref()) {
        el = el.key(key);
    }
    el = attach_when(el, when.as_ref(), ctx);
    let views: Vec<AnyView> = render_children(children, ctx);
    el.children(views).into_any()
}

#[inline(never)]
fn render_column_node(node: &TemplateNode, ctx: &RenderCtx) -> AnyView {
    let (id, when, layout) = (&node.id, &node.when, &node.layout);
    let TemplateNodeKind::Column {
        gap,
        align,
        justify,
        children,
    } = &node.kind
    else {
        unreachable!()
    };
    let nl = layout.clone();
    let stack = Stack::column(*gap)
        .align(map_align(*align))
        .justify(map_justify(*justify))
        .with_layout(|l| {
            l.min_width = Some(LengthSpec::Px(0.0));
            l.min_height = Some(LengthSpec::Px(0.0));
            apply_node_layout(l, &nl);
        });
    let mut el = widget(stack);
    if let Some(key) = ctx.scoped_key(id.as_ref()) {
        el = el.key(key);
    }
    el = attach_when(el, when.as_ref(), ctx);
    let views: Vec<AnyView> = render_children(children, ctx);
    el.children(views).into_any()
}

#[inline(never)]
fn render_marquee_node(node: &TemplateNode, ctx: &RenderCtx) -> AnyView {
    let (id, when, layout) = (&node.id, &node.when, &node.layout);
    let TemplateNodeKind::Marquee {
        speed,
        gap,
        reverse,
        children,
    } = &node.kind
    else {
        unreachable!()
    };
    render_marquee(
        ctx,
        id.as_ref(),
        when.as_ref(),
        layout,
        *speed,
        *gap,
        *reverse,
        children,
    )
}

/// The contrast coloured text keeps on the skin's cards, the same as the
/// skins' own `effects.contrast_guard`.
const COLORED_TEXT_MIN: f32 = 3.0;

/// The colour a template asks for on one text, moved just far enough to be
/// read on the skin's cards: the Super Chat tiers are fixed whatever the skin,
/// and an accent is picked to fill plates, not to write on pale paper. The
/// other theme colours are the skin's own text colours, and an unknown
/// backdrop leaves every colour as it is.
fn colored_text(color: ThemeColor, ds: &nanatype_template::DesignSystem) -> ThemeColor {
    let wanted = match color {
        ThemeColor::Rgba(fixed) => fixed,
        ThemeColor::Accent => ds.palette.accent,
        _ => return color,
    };
    let Some(card) = quote::backdrop(ds.palette.surface_alt, false) else {
        return color;
    };
    match quote::legible(wanted, card, COLORED_TEXT_MIN) {
        kept if kept == wanted => color,
        moved => ThemeColor::Rgba(moved),
    }
}

#[inline(never)]
fn render_text_node(node: &TemplateNode, ctx: &RenderCtx) -> AnyView {
    let (id, when, layout) = (&node.id, &node.when, &node.layout);
    let TemplateNodeKind::Text {
        text,
        role,
        color,
        size,
        align,
        max_lines,
        ellipsis,
        light,
    } = &node.kind
    else {
        unreachable!()
    };
    if *light && let Some(view) = light_text::render(node, ctx) {
        return view;
    }
    let nl = layout.clone();
    let inherit = color.is_none()
        && matches!(
            role,
            nanatype_template::TextRole::Body
                | nanatype_template::TextRole::Caption
                | nanatype_template::TextRole::Meta
        );
    let style_spec = match &ctx.slot_text {
        Some(slot) if inherit => (**slot).clone(),
        _ => ctx
            .design_system
            .resolve_text_style(role)
            .cloned()
            .unwrap_or_default(),
    };
    let ds = ctx.design_system.clone();
    let skin = ctx.input.skin.clone();
    let materials_enabled = ctx.materials_enabled;
    let color_override = color.map(|color| colored_text(color, &ds));
    let size_override = *size;
    let align_override = *align;
    let max_lines = *max_lines;
    let ellipsis = *ellipsis;

    let needs_accent = color_override == Some(ThemeColor::DynamicCoverAccent)
        || (color_override.is_none() && text_style_uses_dynamic_accent(&style_spec));
    let build_style = move |accent: Option<Rgba8>| {
        let mut st = NodeStyle::default();
        let l = Arc::make_mut(&mut st.layout);
        l.min_width = Some(LengthSpec::Px(0.0));
        apply_text_style(
            l,
            &skin,
            &ds,
            &style_spec,
            accent,
            color_override,
            size_override,
            align_override,
            materials_enabled,
        );
        apply_node_layout(l, &nl);
        if let Some(ml) = max_lines {
            if ml == 1 {
                l.white_space = WhiteSpaceSpec::Nowrap;
            } else {
                l.text_ext.line_clamp = Some(u16::from(ml));
            }
        }
        if ellipsis {
            l.overflow_x = OverflowSpec::Hidden;
        }
        st
    };

    let init_accent = if needs_accent {
        untrack(|| ctx.input.media.with(|m| m.cover_accent))
    } else {
        None
    };
    let mut text_widget = Text::new("").style(build_style(init_accent));
    if ellipsis {
        text_widget = text_widget.truncating();
    }
    let tmpl = text.clone();
    let ctx_bind = ctx.clone();

    let mut el = widget(text_widget);
    if let Some(key) = ctx.scoped_key(id.as_ref()) {
        el = el.key(key);
    }
    el = el.bind(move |t: &mut Text| {
        let (val, accent) = ctx_bind.eval_now(|eval_ctx| {
            let val = eval_text_template(&tmpl, eval_ctx);
            let accent = needs_accent
                .then(|| eval_ctx.media.get().cover_accent)
                .flatten();
            (val, accent)
        });
        if t.value != val {
            t.value = val;
        }
        if needs_accent {
            let next_st = build_style(accent);
            if t.style != next_st {
                t.style = next_st;
            }
        }
    });
    attach_when(el, when.as_ref(), ctx).into_any()
}

#[inline(never)]
fn render_rich_text_node(node: &TemplateNode, ctx: &RenderCtx) -> AnyView {
    let TemplateNodeKind::RichText {
        bind,
        role,
        reveal_mode,
        vertical_capable,
        max_lines,
    } = &node.kind
    else {
        unreachable!()
    };
    render_rich_text_impl(
        &node.id,
        &node.when,
        &node.layout,
        bind,
        role,
        *reveal_mode,
        *vertical_capable,
        *max_lines,
        ctx,
    )
}

#[inline(never)]
fn render_rich_text_reveal_node(node: &TemplateNode, ctx: &RenderCtx) -> AnyView {
    let TemplateNodeKind::RichTextReveal {
        bind,
        role,
        reveal_mode,
        follow_overflow,
    } = &node.kind
    else {
        unreachable!()
    };
    if *follow_overflow
        && bind.as_str() == "dialogue.document"
        && let Some(reveal_scope) = ctx.display_reveal.as_ref()
    {
        return super::display_track::render_display_track_reveal(reveal_scope);
    }
    render_rich_text_impl(
        &node.id,
        &node.when,
        &node.layout,
        bind,
        role,
        *reveal_mode,
        *follow_overflow,
        None,
        ctx,
    )
}

#[allow(clippy::too_many_arguments)]
fn render_rich_text_impl(
    id: &Option<String>,
    when: &Option<Condition>,
    layout: &NodeLayout,
    bind: &nanatype_template::BindingPath,
    role: &nanatype_template::TextRole,
    reveal_mode: nanatype_template::RevealBindingMode,
    vertical_capable: bool,
    max_lines: Option<u8>,
    ctx: &RenderCtx,
) -> AnyView {
    use nanatype_template::RevealBindingMode;

    let style_spec = ctx
        .design_system
        .resolve_text_style(role)
        .cloned()
        .unwrap_or_default();
    let urls = Arc::clone(&ctx.input.urls);
    let locale = ctx.chrome.locale;
    let bind_path = Arc::new(bind.clone());

    let inner_nl = if when.is_some() && layout.position == PositionMode::Absolute {
        NodeLayout {
            width: Some(SizeSpec::Fill),
            height: Some(SizeSpec::Fill),
            ..NodeLayout::default()
        }
    } else {
        layout.clone()
    };
    let build_style = {
        let style_spec = style_spec.clone();
        let ds = Arc::clone(&ctx.design_system);
        let skin = Arc::clone(&ctx.input.skin);
        let materials_enabled = ctx.materials_enabled;
        Arc::new(move |accent: Option<Rgba8>, vertical: bool| {
            let mut st = NodeStyle::default();
            let l = Arc::make_mut(&mut st.layout);
            l.min_width = Some(LengthSpec::Px(0.0));
            apply_text_style(
                l,
                &skin,
                &ds,
                &style_spec,
                accent,
                None,
                None,
                None,
                materials_enabled,
            );
            apply_node_layout(l, &inner_nl);
            if vertical_capable {
                l.writing_mode = Some(if vertical {
                    nana_ui_core::WritingModeSpec::VerticalRl
                } else {
                    nana_ui_core::WritingModeSpec::HorizontalTb
                });
                l.text_ext.text_orientation = Some(nana_ui_core::TextOrientationSpec::Mixed);
            }
            if let Some(ml) = max_lines {
                l.text_ext.line_clamp = Some(u16::from(ml));
                l.overflow_y = OverflowSpec::Hidden;
            }
            st
        })
    };

    let build_look = {
        let skin = Arc::clone(&ctx.input.skin);
        let ds = Arc::clone(&ctx.design_system);
        let style_spec = style_spec.clone();
        Arc::new(move |accent: Option<Rgba8>, sticker_scale: f32| {
            let resolved_col =
                nanatype_skin::resolve_color_with_skin(&ds, style_spec.color, accent, Some(&skin));
            Look {
                size: style_spec.size,
                color: resolved_col,
                weight: skin.fonts.role(style_spec.font).weight,
                line_height: style_spec.line_height,
                sticker_scale,
                body: skin.fonts.body.families.first().cloned(),
                name: skin.fonts.name.families.first().cloned(),
                accent: skin.fonts.accent.families.first().cloned(),
                latin: skin
                    .fonts
                    .latin
                    .as_ref()
                    .and_then(|f| f.families.first().map(|fam| (fam.clone(), f.weight))),
                mention: MentionLook::from_skin(&skin),
                ink: None,
            }
        })
    };

    let needs_accent = text_style_uses_dynamic_accent(&style_spec);
    let sticker_settings = ctx.chrome.settings;
    let content = if reveal_mode == RevealBindingMode::Instant {
        let init_accent = if needs_accent {
            untrack(|| ctx.input.media.with(|m| m.cover_accent))
        } else {
            None
        };
        let init_vert = vertical_capable && untrack(|| ctx.input.is_vertical.get());
        let mut el = widget(
            RichTextView::new(RichText::default())
                .decorative()
                .style(build_style(init_accent, init_vert)),
        );
        if let Some(key) = ctx.scoped_key(id.as_ref()) {
            el = el.key(key);
        }
        type RichRenderKey = (Arc<Document>, Option<Rgba8>, bool, crate::i18n::Locale, u32);
        let ctx_bind = ctx.clone();
        let last_rendered: Mutex<Option<RichRenderKey>> = Mutex::new(None);
        el = el.bind(move |v: &mut RichTextView| {
            let (doc, accent, vertical) = ctx_bind.eval_now(|eval_ctx| {
                let doc = match eval_binding(&bind_path, eval_ctx) {
                    BindingValue::RichDoc(d) => d,
                    other => Arc::new(Document::plain(&other.as_text())),
                };
                let accent = needs_accent
                    .then(|| eval_ctx.media.get().cover_accent)
                    .flatten();
                let vertical = vertical_capable && *eval_ctx.is_vertical.get();
                (doc, accent, vertical)
            });
            let loc = locale.get();
            let sticker_scale = sticker_settings.with(|s| s.assets.sticker_scale);
            let scale_bits = sticker_scale.to_bits();
            {
                let mut guard = last_rendered.lock().unwrap();
                if let Some((prev_doc, prev_accent, prev_vert, prev_loc, prev_scale)) =
                    guard.as_ref()
                    && Arc::ptr_eq(prev_doc, &doc)
                    && *prev_accent == accent
                    && *prev_vert == vertical
                    && *prev_loc == loc
                    && *prev_scale == scale_bits
                {
                    return;
                }
                *guard = Some((Arc::clone(&doc), accent, vertical, loc, scale_bits));
            }
            let look = build_look(accent, sticker_scale);
            let env = Env {
                look: &look,
                urls: &urls,
                editor: false,
                locale: loc,
            };
            let (rich, _) = to_rich_with_palette(&doc, &env);
            if v.value != rich {
                v.value = rich;
            }
            let next_st = build_style(accent, vertical);
            if v.style != next_st {
                v.style = next_st;
            }
        });
        el.into_any()
    } else {
        let key_id = ctx.scoped_key(id.as_ref());
        let ctx_key = ctx.clone();
        let ctx_build = ctx.clone();
        let is_lyrics_bind = bind_path.namespace() == BindingNamespace::Lyrics;
        let is_dialogue_bind = bind_path.namespace() == BindingNamespace::Dialogue;
        let fully_keyed = is_dialogue_bind || is_lyrics_bind;
        dynamic(
            move || {
                let display = ctx_key.input.display.get();
                let reduced = ctx_key.chrome.reduced_motion.get();
                let accent = needs_accent
                    .then(|| ctx_key.input.media.with(|m| m.cover_accent))
                    .flatten();
                let vertical = vertical_capable && ctx_key.input.is_vertical.get();
                let lyric_text =
                    is_lyrics_bind.then(|| ctx_key.input.lyrics.with(|l| l.current.clone()));
                let segment_key = display
                    .reveal
                    .segment
                    .as_ref()
                    .map(|s| (s.origin_ms, s.start, s.reveal_ms.len()));
                let loc = locale.get();
                let scale_bits = sticker_settings.with(|s| s.assets.sticker_scale.to_bits());
                (
                    display.line,
                    display.revision,
                    display.reveal.shown,
                    segment_key,
                    reduced,
                    accent,
                    vertical,
                    lyric_text,
                    loc,
                    scale_bits,
                )
            },
            move |&(_, _, _, _, reduced, accent, vertical, _, loc, scale_bits)| {
                let (doc, reveal_val, entrance) = untrack(|| {
                    ctx_build.eval_now(|eval_ctx| {
                        let doc = match eval_binding(&bind_path, eval_ctx) {
                            BindingValue::RichDoc(d) => d,
                            other => Arc::new(Document::plain(&other.as_text())),
                        };
                        let doc_units = doc.units().len() as u32;
                        let display = eval_ctx.display.get();
                        let reveal_val = if is_dialogue_bind
                            || (!display.empty && display.doc.units().len() as u32 == doc_units)
                        {
                            display.reveal.clone()
                        } else if is_lyrics_bind
                            && !display.empty
                            && doc_units > 0
                            && doc_units < display.doc.units().len() as u32
                        {
                            let mut r = display.reveal.clone();
                            r.shown = r.shown.min(doc_units);
                            r.hidden_from = r.hidden_from.min(doc_units);
                            r
                        } else {
                            nanatype_core::Reveal::full(doc_units)
                        };
                        (doc, reveal_val, display.entrance)
                    })
                });
                let sticker_scale = f32::from_bits(scale_bits);
                let look = build_look(accent, sticker_scale);
                let env = Env {
                    look: &look,
                    urls: &urls,
                    editor: false,
                    locale: loc,
                };
                let (rich, palette) = to_rich_with_palette(&doc, &env);
                let plan = RevealPlan::new(&rich, &reveal_val, entrance);
                let schedule = (!reduced || super::super::dialogue::has_effects(&doc)).then(|| {
                    plan.schedule(std::time::Duration::ZERO, crate::clock::frame_ms(), reduced)
                });
                let mut view = RichTextView::new(rich)
                    .decorative()
                    .style(build_style(accent, vertical));
                if schedule.is_some() || super::super::dialogue::has_effects(&doc) {
                    view = view.presentation_chains(
                        palette.chains(&ctx_build.input.skin.effects, reduced),
                        schedule,
                    );
                }
                let mut el = widget(view);
                if let Some(key) = &key_id {
                    el = el.key(key.clone());
                }
                if fully_keyed {
                    // All dependencies are tracked in the dynamic key; no redundant
                    // initial `.bind` recomputation needed.
                    return el.into_any();
                }
                let ctx_bind = ctx_build.clone();
                let bind_path = Arc::clone(&bind_path);
                let build_style = Arc::clone(&build_style);
                let build_look = Arc::clone(&build_look);
                let urls_bind = Arc::clone(&urls);
                let last_rendered = Mutex::new((doc, accent, vertical, loc, scale_bits));
                el.bind(move |v: &mut RichTextView| {
                    let (next_doc, next_accent, next_vertical) = ctx_bind.eval_now(|eval_ctx| {
                        let doc = match eval_binding(&bind_path, eval_ctx) {
                            BindingValue::RichDoc(d) => d,
                            other => Arc::new(Document::plain(&other.as_text())),
                        };
                        let accent = needs_accent
                            .then(|| eval_ctx.media.get().cover_accent)
                            .flatten();
                        let vertical = vertical_capable && *eval_ctx.is_vertical.get();
                        (doc, accent, vertical)
                    });
                    let next_loc = locale.get();
                    let next_sticker_scale = sticker_settings.with(|s| s.assets.sticker_scale);
                    let next_scale_bits = next_sticker_scale.to_bits();
                    {
                        let mut prev = last_rendered.lock().unwrap();
                        if Arc::ptr_eq(&prev.0, &next_doc)
                            && prev.1 == next_accent
                            && prev.2 == next_vertical
                            && prev.3 == next_loc
                            && prev.4 == next_scale_bits
                        {
                            return;
                        }
                        *prev = (
                            Arc::clone(&next_doc),
                            next_accent,
                            next_vertical,
                            next_loc,
                            next_scale_bits,
                        );
                    }
                    let look = build_look(next_accent, next_sticker_scale);
                    let env = Env {
                        look: &look,
                        urls: &urls_bind,
                        editor: false,
                        locale: next_loc,
                    };
                    let (rich, _) = to_rich_with_palette(&next_doc, &env);
                    if v.value != rich {
                        v.value = rich;
                    }
                    let next_st = build_style(next_accent, next_vertical);
                    if v.style != next_st {
                        v.style = next_st;
                    }
                })
                .into_any()
            },
        )
        .into_any()
    };

    if let Some(cond) = when.as_ref() {
        let wrapper_nl = layout.clone();
        attach_when(
            widget(Stack::column(0.0).with_layout(move |l| {
                l.min_width = Some(LengthSpec::Px(0.0));
                if wrapper_nl.position == PositionMode::Absolute {
                    apply_node_layout(l, &wrapper_nl);
                }
            }))
            .children(content),
            Some(cond),
            ctx,
        )
        .into_any()
    } else {
        content
    }
}

#[inline(never)]
fn render_image_node(node: &TemplateNode, ctx: &RenderCtx) -> AnyView {
    let (id, when, layout) = (&node.id, &node.when, &node.layout);
    let TemplateNodeKind::Image {
        source,
        fit,
        radius,
        fallback,
        tint,
    } = &node.kind
    else {
        unreachable!()
    };
    let nl = layout.clone();
    let source = source.clone();
    let fit = match fit {
        ImageFit::Cover => BackgroundImageFit::Cover,
        ImageFit::Contain => BackgroundImageFit::Contain,
        ImageFit::Fill => BackgroundImageFit::Stretch,
    };
    let radius = *radius;
    let fallback_url = fallback
        .as_deref()
        .and_then(|p| ctx.input.urls.get(&format!("skin:{p}")).cloned());
    let tint = *tint;
    let ds = ctx.design_system.clone();
    let skin = ctx.input.skin.clone();
    let ctx_bind = ctx.clone();

    let needs_accent = tint == Some(ThemeColor::DynamicCoverAccent);
    let stack = Stack::column(0.0).with_layout(|l| {
        l.border_radius = Some(radius);
        l.overflow_x = OverflowSpec::Hidden;
        l.overflow_y = OverflowSpec::Hidden;
        apply_node_layout(l, &nl);
    });
    let mut el = widget(stack);
    if let Some(key) = ctx.scoped_key(id.as_ref()) {
        el = el.key(key);
    }
    el = el.bind(move |s: &mut Stack| {
        let (url, accent) = ctx_bind.eval_now(|eval_ctx| {
            let url = match &source {
                ImageSource::Asset(path) => eval_ctx.urls.get(&format!("skin:{path}")).cloned(),
                ImageSource::Bind(path) => match eval_binding(path, eval_ctx) {
                    BindingValue::ImageUrl(u) if !u.is_empty() => Some(u),
                    BindingValue::String(s) if !s.is_empty() => Some(s),
                    _ => None,
                },
            }
            .or_else(|| fallback_url.clone());
            let accent = needs_accent
                .then(|| eval_ctx.media.get().cover_accent)
                .flatten();
            (url, accent)
        });

        restyle(s, |l| {
            l.paint.background_layers.clear();
            if let Some(url) = url {
                let mut bg = BackgroundImage::url_with_fit(url, fit);
                if let BackgroundImage::Url {
                    repeat, position, ..
                } = &mut bg
                {
                    *repeat = BackgroundRepeat::NoRepeat;
                    *position = BackgroundPosition::center();
                }
                l.paint.background_layers.push(bg);
            }
            if let Some(tc) = tint {
                let col = nanatype_skin::resolve_color_with_skin(&ds, tc, accent, Some(&skin));
                l.paint_colors.background = Some(nana_ui_core::PaintColor::srgb(c(col)));
            }
        });
    });
    attach_when(el, when.as_ref(), ctx).into_any()
}

type ListRowsComputed = Computed<Arc<Vec<(String, ListItemOwned)>>>;

fn plugin_list_rows(
    rows: Vec<BTreeMap<String, BindingValue>>,
    max_items: usize,
    reverse: bool,
    key_field: Option<&str>,
) -> Arc<Vec<(String, ListItemOwned)>> {
    let mut used = HashSet::new();
    let mut slice: Vec<(String, ListItemOwned)> = rows
        .into_iter()
        .take(max_items)
        .enumerate()
        .map(|(idx, map)| {
            let k = key_field
                .and_then(|field| map.get(field))
                .and_then(|v| match v {
                    BindingValue::String(s) if !s.trim().is_empty() => {
                        let cand = format!("p:{s}");
                        used.insert(cand.clone()).then_some(cand)
                    }
                    BindingValue::Number(n) if n.is_finite() => {
                        let cand = format!("p:{}", v.as_text());
                        used.insert(cand.clone()).then_some(cand)
                    }
                    _ => None,
                })
                .unwrap_or_else(|| plugin_row_key(&map, idx, &mut used));
            (k, ListItemOwned::Generic(map))
        })
        .collect();
    if reverse {
        slice.reverse();
    }
    Arc::new(slice)
}

fn list_rows_snapshot(
    bind: &nanatype_template::BindingPath,
    key_expr: Option<&String>,
    max_items: usize,
    reverse: bool,
    ctx: &RenderCtx,
) -> Option<Arc<Vec<(String, ListItemOwned)>>> {
    let key_field = key_expr.map(|b| {
        b.as_str()
            .strip_prefix("item.")
            .unwrap_or(b.as_str())
            .to_owned()
    });
    match bind.namespace() {
        BindingNamespace::Lyrics => {
            let mut slice: Vec<(String, ListItemOwned)> = ctx.input.lyrics.with(|l| {
                l.lines
                    .iter()
                    .take(max_items)
                    .map(|li| (format!("l{}", li.index), ListItemOwned::Lyric(li.clone())))
                    .collect()
            });
            if reverse {
                slice.reverse();
            }
            Some(Arc::new(slice))
        }
        BindingNamespace::History => {
            let mut slice: Vec<(String, ListItemOwned)> = ctx.input.history.with(|rows| {
                let start = rows.len().saturating_sub(max_items);
                rows[start..]
                    .iter()
                    .map(|hr| {
                        (
                            format!("h{}", hr.key),
                            ListItemOwned::History(Arc::clone(hr)),
                        )
                    })
                    .collect()
            });
            if reverse {
                slice.reverse();
            }
            Some(Arc::new(slice))
        }
        BindingNamespace::State => {
            let path = bind.as_str().to_owned();
            let key = path.strip_prefix("state.").unwrap_or("");
            let rows = match ctx.input.script_package.as_deref() {
                Some(pkg) => match ctx.plugins.state_signal(pkg, key).get() {
                    BindingValue::List(items) => items.as_ref().clone(),
                    _ => Vec::new(),
                },
                None => Vec::new(),
            };
            Some(plugin_list_rows(
                rows,
                max_items,
                reverse,
                key_field.as_deref(),
            ))
        }
        BindingNamespace::Plugin => {
            let plugin_target = bind
                .plugin_parts()
                .map(|(pkg, key)| (pkg.to_owned(), key.to_owned()))?;
            let rows = match ctx
                .plugins
                .state_signal(&plugin_target.0, &plugin_target.1)
                .get()
            {
                BindingValue::List(items) => items.as_ref().clone(),
                _ => Vec::new(),
            };
            Some(plugin_list_rows(
                rows,
                max_items,
                reverse,
                key_field.as_deref(),
            ))
        }
        BindingNamespace::Chat | BindingNamespace::Stream => {
            let path = bind.as_str().to_owned();
            let all_rows = ctx
                .input
                .stage
                .scene
                .chat_scene
                .with(|c| chat_list_rows(c, &path));
            let mut slice: Vec<(String, ListItemOwned)> =
                all_rows.into_iter().take(max_items).collect();
            if reverse {
                slice.reverse();
            }
            Some(Arc::new(slice))
        }
        _ => None,
    }
}

fn list_rows_source(
    bind: &nanatype_template::BindingPath,
    key_expr: Option<&String>,
    max_items: usize,
    reverse: bool,
    ctx: &RenderCtx,
) -> Option<ListRowsComputed> {
    let supported = match bind.namespace() {
        BindingNamespace::Lyrics
        | BindingNamespace::History
        | BindingNamespace::State
        | BindingNamespace::Chat
        | BindingNamespace::Stream => true,
        BindingNamespace::Plugin => bind.plugin_parts().is_some(),
        _ => false,
    };
    if !supported {
        return None;
    }
    let bind = bind.clone();
    let key_expr = key_expr.cloned();
    let ctx = ctx.clone();
    Some(computed(move || {
        list_rows_snapshot(&bind, key_expr.as_ref(), max_items, reverse, &ctx).unwrap_or_default()
    }))
}

#[inline(never)]
fn render_list_node(node: &TemplateNode, ctx: &RenderCtx) -> AnyView {
    let (id, when, layout) = (&node.id, &node.when, &node.layout);
    let TemplateNodeKind::List {
        bind,
        gap,
        direction,
        reverse,
        max_items,
        key_expr,
        item,
    } = &node.kind
    else {
        unreachable!()
    };
    let nl = layout.clone();
    let gap = *gap;
    let row = *direction == ListDirection::Row;
    let reverse = *reverse;
    let max_items = max_items.map(usize::from).unwrap_or(64);
    let item_tmpl = (**item).clone();
    let ctx_list = ctx.clone();
    let rows_computed = list_rows_source(bind, key_expr.as_ref(), max_items, reverse, ctx);

    let list_view = if let Some(source_rows) = rows_computed {
        let item_signals: Arc<Mutex<HashMap<String, Signal<Arc<ListItemOwned>>>>> = Arc::default();
        let signals_effect = item_signals.clone();
        watch_effect(move || {
            source_rows.with(|rows| sync_list_item_signals(&signals_effect, rows));
        });
        let keys = computed(move || {
            source_rows.with(|rows| rows.iter().map(|(k, _)| k.clone()).collect::<Vec<_>>())
        });
        let ctx_row = ctx_list.clone();
        let signals_row = item_signals;
        let stack_el = widget(list_stack(row, gap));
        each(
            keys,
            |k: &String| k.clone(),
            move |key: String| {
                let Some(item_sig) = list_item_signal_for(&signals_row, source_rows, &key) else {
                    return widget(Stack::row(0.0)).into_any();
                };
                let key_suffix = Some(match &ctx_row.key_suffix {
                    Some(prev) => format!("{prev}.{key}"),
                    None => key,
                });
                let item_ctx = RenderCtx {
                    item: Some(item_sig),
                    key_suffix,
                    ..ctx_row.clone()
                };
                render_node(&item_tmpl, &item_ctx.with_step(NodeStep::ListItem))
            },
        )
        .container(stack_el)
        .into_any()
    } else {
        widget(Stack::column(0.0)).into_any()
    };

    let mut el = widget(Stack::column(0.0).with_layout(move |l| {
        if row {
            // As wide as its items, so a marquee can measure it.
            max_content(l);
        } else {
            l.width = Some(LengthSpec::Fill);
            l.overflow_y = OverflowSpec::Hidden;
        }
        apply_node_layout(l, &nl);
    }));
    if let Some(key) = ctx.scoped_key(id.as_ref()) {
        el = el.key(key);
    }
    el = attach_when(el, when.as_ref(), ctx);
    el.children(list_view).into_any()
}

#[inline(never)]
fn render_kit_component_node(node: &TemplateNode, ctx: &RenderCtx) -> AnyView {
    let (id, when, layout) = (&node.id, &node.when, &node.layout);
    let TemplateNodeKind::KitComponent {
        component,
        variant,
        density,
        props,
        slots,
        actions,
    } = &node.kind
    else {
        unreachable!()
    };
    let id = id.clone();
    let layout = layout.clone();
    let component = *component;
    let variant = variant.clone();
    let density = *density;
    let props = Arc::new(props.clone());
    let slots = slots.clone();
    let click_command = actions.get("click").cloned();
    let click_pkg = ctx.input.script_package.clone();
    let canvas_sig = if component == nanatype_template::KitComponent::NanaCanvas {
        match (ctx.input.script_package.as_deref(), id.as_deref()) {
            (Some(pkg), Some(cid)) => Some(ctx.plugins.canvas_signal(pkg, cid)),
            _ => None,
        }
    } else {
        None
    };
    let ctx_kit = ctx.clone();

    let has_dynamic_props = props.values().any(|v| match v {
        KitPropValue::Bind(_) => true,
        KitPropValue::Text(tmpl) => tmpl.has_bindings(),
        KitPropValue::Number(_) | KitPropValue::Bool(_) => false,
    });

    let reactive_reader = has_dynamic_props.then(|| {
        let props_eval = Arc::clone(&props);
        let ctx_eval = ctx_kit.clone();
        let props_dyn = Arc::clone(&props);
        KitPropReader::new(
            move |name| {
                let val = props_eval.get(name)?;
                Some(ctx_eval.eval_now(|ec| match val {
                    KitPropValue::Bind(path) => eval_binding(path, ec),
                    KitPropValue::Text(tmpl) => BindingValue::String(eval_text_template(tmpl, ec)),
                    KitPropValue::Number(n) => BindingValue::Number(*n),
                    KitPropValue::Bool(b) => BindingValue::Bool(*b),
                }))
            },
            move |name| {
                props_dyn.get(name).is_some_and(|v| match v {
                    KitPropValue::Bind(_) => true,
                    KitPropValue::Text(tmpl) => tmpl.has_bindings(),
                    KitPropValue::Number(_) | KitPropValue::Bool(_) => false,
                })
            },
        )
    });

    let make_props = {
        let ctx_kit = ctx_kit.clone();
        let props = Arc::clone(&props);
        let id = id.clone();
        let layout = layout.clone();
        let variant = variant.clone();
        let reactive_reader = reactive_reader.clone();
        move || -> KitProps {
            let mut kp = KitProps {
                id: ctx_kit.scoped_key(id.as_ref()),
                layout: layout.clone(),
                density: density.unwrap_or_default(),
                variant: variant.clone(),
                canvas_signal: canvas_sig,
                reactive: reactive_reader.clone(),
                ..Default::default()
            };
            untrack(|| {
                ctx_kit.eval_now(|eval_ctx| {
                    for (name, val) in props.as_ref() {
                        let bv = match val {
                            KitPropValue::Bind(path) => eval_binding(path, eval_ctx),
                            KitPropValue::Text(tmpl) => {
                                BindingValue::String(eval_text_template(tmpl, eval_ctx))
                            }
                            KitPropValue::Number(n) => BindingValue::Number(*n),
                            KitPropValue::Bool(b) => BindingValue::Bool(*b),
                        };
                        kp.apply_binding(name, &bv);
                    }
                });
            });
            kp
        }
    };
    let initial_props = make_props();

    let viewport = ctx_kit.input.size;
    let reduced_motion = ctx_kit.input.stage.chrome.reduced_motion;
    let media_now = move || {
        let [viewport_width, viewport_height] = viewport.get_untracked();
        nana_ui_core::MediaEnv {
            width: viewport_width.max(0.0),
            height: viewport_height.max(0.0),
            reduced_motion: if reduced_motion.get_untracked() {
                nana_ui_core::MediaReducedMotion::Reduce
            } else {
                nana_ui_core::MediaReducedMotion::NoPreference
            },
            ..Default::default()
        }
    };
    let outer_media = media_now();
    let outer_env = untrack(|| style_env_with_containers(outer_media, &ctx_kit.containers));
    let declaration_ctx = KitContext {
        skin: ctx_kit.input.skin.clone(),
        ds: ctx_kit.design_system.clone(),
        urls: ctx_kit.input.urls.clone(),
        materials_enabled: ctx_kit.materials_enabled,
        stage: Some(ctx_kit.input.stage),
        dialogue_source: ctx_kit.input.dialogue_source,
        style_parents: Arc::clone(&ctx_kit.style_parents),
        style_env: outer_env,
        shader_admission: Some(Arc::clone(&ctx_kit.shader_admission)),
        reactive_style: None,
        size_tracker: None,
    };
    let (container_type, container_names) =
        declaration_ctx.root_container_declaration(component, &initial_props);
    let self_container = ContainerSource::new(ContainerBoxState {
        measured: None,
        container_type,
        names: container_names.clone(),
    });
    let mut component_containers = (*ctx_kit.containers).clone();
    component_containers.push(self_container);
    let component_containers = Arc::new(component_containers);

    let compiled_queries = ctx_kit.input.skin.compiled_style().has_container_queries();
    let relevant = if compiled_queries {
        untrack(|| {
            declaration_ctx.relevant_container_sources(
                component,
                &initial_props,
                &component_containers,
            )
        })
    } else {
        Vec::new()
    };
    let tracks_size = relevant
        .iter()
        .any(|(index, _)| *index + 1 == component_containers.len());
    let relevant_containers = relevant
        .into_iter()
        .map(|(_, source)| source)
        .collect::<Vec<_>>();
    // Unrelated components keep no reactive style context at all: ordinary
    // skins add neither a SizeChanged listener nor a style-binding effect.
    let reactive_style = (!relevant_containers.is_empty()).then(|| {
        ReactiveStyleContext::new(
            Arc::new(relevant_containers),
            ctx_kit.input.size,
            ctx_kit.input.stage.chrome.reduced_motion,
        )
    });
    let size_tracker = tracks_size.then(|| KitSizeTracker::new(self_container));

    let build_component = Arc::new(move || -> AnyView {
        let kp = make_props();
        let mut component_states = BTreeMap::new();
        component_states.insert(
            "variant".into(),
            kp.variant.clone().unwrap_or_else(|| "default".into()),
        );
        component_states.insert("density".into(), kp.density.as_str().into());
        if component == nanatype_template::KitComponent::NanaListItem && kp.active {
            component_states.insert("active".into(), "true".into());
        }
        if component == nanatype_template::KitComponent::NanaProgress {
            let value = kp.progress.unwrap_or(0.0);
            let fraction = kp
                .max
                .filter(|max| *max > 0.0)
                .map(|max| (value / max).clamp(0.0, 1.0))
                .unwrap_or_else(|| value.clamp(0.0, 1.0));
            component_states.insert(
                "progress-variant".into(),
                match kp.progress_variant {
                    nanatype_template::ProgressVariant::Bar => "bar",
                    nanatype_template::ProgressVariant::Ring => "ring",
                }
                .into(),
            );
            component_states.insert(
                "complete".into(),
                if fraction >= 1.0 { "true" } else { "false" }.into(),
            );
        }
        let media = media_now();
        let style_env = style_env_with_containers(media, &component_containers);
        let mut root_node = PartNode::new(
            super::kit::kit_part_id(component, "root", &ctx_kit.input.skin.part_registry)
                .expect("builtin Skin Kit root part"),
        );
        root_node.states = component_states;
        let mut child_parents = (*ctx_kit.style_parents).clone();
        child_parents.push(root_node);
        let slot_parents = Arc::new(child_parents);
        let kit_ctx = KitContext {
            skin: ctx_kit.input.skin.clone(),
            ds: ctx_kit.design_system.clone(),
            urls: ctx_kit.input.urls.clone(),
            materials_enabled: ctx_kit.materials_enabled,
            stage: Some(ctx_kit.input.stage),
            dialogue_source: ctx_kit.input.dialogue_source,
            style_parents: Arc::clone(&ctx_kit.style_parents),
            style_env,
            shader_admission: Some(Arc::clone(&ctx_kit.shader_admission)),
            reactive_style: reactive_style.clone(),
            size_tracker,
        };
        // A badge or variant container draws its own fill/surface, so
        // untinted slot text inherits the component's resolved body style.
        let slot_ctx =
            if component == nanatype_template::KitComponent::NanaBadge || kp.variant.is_some() {
                let body = kit_ctx.slot_text(component, kp.density, kp.variant.as_deref());
                RenderCtx {
                    slot_text: Some(Arc::new(body)),
                    style_parents: Arc::clone(&slot_parents),
                    containers: Arc::clone(&component_containers),
                    ..ctx_kit.clone()
                }
            } else {
                RenderCtx {
                    style_parents: slot_parents,
                    containers: Arc::clone(&component_containers),
                    ..ctx_kit.clone()
                }
            };
        let slot_views: BTreeMap<String, Vec<AnyView>> = slots
            .iter()
            .map(|(k, nodes)| {
                (
                    k.clone(),
                    nodes
                        .iter()
                        .enumerate()
                        .map(|(index, node)| {
                            render_node(
                                node,
                                &slot_ctx.with_step(NodeStep::KitSlot {
                                    slot: k.clone(),
                                    index,
                                }),
                            )
                        })
                        .collect(),
                )
            })
            .collect();
        let kit_slots = KitSlots::from_map(slot_views);
        let view = render_kit_component(component, &kit_ctx, &kp, kit_slots);
        if let (Some(cmd), Some(pkg)) = (click_command.clone(), click_pkg.clone()) {
            widget(ClickableAction::new())
                .on_cx(move |_, _: &nana_ui::runtime::Activate, cx| {
                    cx.dispatch_program_all(crate::msg::Msg::Package(
                        crate::msg::PackageMsg::PluginCommand {
                            id: pkg.clone(),
                            command: cmd.clone(),
                        },
                    ));
                })
                .children(view)
                .into_any()
        } else {
            view
        }
    });

    if let Some(cond) = when.clone() {
        let ctx_when = ctx.clone();
        let build_component = Arc::clone(&build_component);
        when_view(
            move || ctx_when.eval_now(|ec| eval_condition(&cond, ec)),
            move || untrack(|| build_component()),
        )
        .into_any()
    } else {
        untrack(|| build_component())
    }
}

#[inline(never)]
fn render_display_track_node(node: &TemplateNode, ctx: &RenderCtx) -> AnyView {
    let (id, when, layout) = (&node.id, &node.when, &node.layout);
    let TemplateNodeKind::DisplayTrack { children, .. } = &node.kind else {
        unreachable!()
    };
    let children = Arc::new(children.clone());
    let ctx_track = ctx.clone();
    let needs_wrapper = id.is_some()
        || layout.position == PositionMode::Absolute
        || layout.opacity < 1.0
        || layout.rotate != 0.0;
    let key = ctx.scoped_key(id.as_ref());
    let nl = layout.clone();
    let render_once = move || {
        let children = Arc::clone(&children);
        let ctx_children = ctx_track.clone();
        let track = super::display_track::render_display_track(
            ctx_track.input.stage,
            ctx_track.input.dialogue_source,
            move |reveal_scope| {
                let child_ctx = RenderCtx {
                    display_reveal: Some(reveal_scope.clone()),
                    ..ctx_children.clone()
                };
                render_children(&children, &child_ctx)
            },
        );
        if needs_wrapper {
            let nl = nl.clone();
            let mut el = widget(Stack::fill_column(0.0).with_layout(move |l| {
                apply_node_layout(l, &nl);
            }));
            if let Some(k) = &key {
                el = el.key(k.clone());
            }
            el.children(track).into_any()
        } else {
            track
        }
    };
    if let Some(cond) = when.clone() {
        let ctx_when = ctx.clone();
        when_view(
            move || ctx_when.eval_now(|ec| eval_condition(&cond, ec)),
            render_once,
        )
        .into_any()
    } else {
        render_once()
    }
}

#[inline(never)]
fn render_log_feed_node(node: &TemplateNode, ctx: &RenderCtx) -> AnyView {
    let (id, when, layout) = (&node.id, &node.when, &node.layout);
    let TemplateNodeKind::LogFeed {
        feed,
        searchable,
        children,
    } = &node.kind
    else {
        unreachable!()
    };
    let feed = *feed;
    let searchable = *searchable;
    let children = Arc::new(children.clone());
    let ctx_log = ctx.clone();
    let needs_wrapper = id.is_some()
        || layout.position == PositionMode::Absolute
        || layout.opacity < 1.0
        || layout.rotate != 0.0;
    let key = ctx.scoped_key(id.as_ref());
    let nl = layout.clone();
    let render_once = move || {
        let children = Arc::clone(&children);
        let ctx_children = ctx_log.clone();
        let log_view =
            super::log_feed::render_log_feed(ctx_log.input.stage, feed, searchable, move || {
                render_children(&children, &ctx_children)
            });
        if needs_wrapper {
            let nl = nl.clone();
            let mut el = widget(Stack::fill_column(0.0).with_layout(move |l| {
                apply_node_layout(l, &nl);
            }));
            if let Some(k) = &key {
                el = el.key(k.clone());
            }
            el.children(log_view).into_any()
        } else {
            log_view
        }
    };
    if let Some(cond) = when.clone() {
        let ctx_when = ctx.clone();
        when_view(
            move || ctx_when.eval_now(|ec| eval_condition(&cond, ec)),
            render_once,
        )
        .into_any()
    } else {
        render_once()
    }
}

pub(crate) struct RingPainter {
    pub(crate) progress: f32,
    pub(crate) thickness: f32,
    pub(crate) track: [f32; 4],
    pub(crate) fill: [f32; 4],
}

impl Painter for RingPainter {
    fn paint(&self, cx: &mut PaintContext<'_>) {
        let b = cx.bounds();
        let cx_pt = b.x + b.width * 0.5;
        let cy_pt = b.y + b.height * 0.5;
        let radius = (b.width.min(b.height) * 0.5 - self.thickness * 0.5).max(1.0);
        let track_path = arc_path(cx_pt, cy_pt, radius, 0.0, std::f32::consts::TAU, 48);
        cx.stroke_path(&track_path, self.thickness, self.track);
        if self.progress > 0.001 {
            let start = -std::f32::consts::FRAC_PI_2;
            let sweep = std::f32::consts::TAU * self.progress.clamp(0.0, 1.0);
            let steps = ((48.0 * self.progress).ceil() as usize).max(4);
            let fill_path = arc_path(cx_pt, cy_pt, radius, start, start + sweep, steps);
            cx.stroke_path(&fill_path, self.thickness, self.fill);
        }
    }

    fn paint_key(&self) -> u64 {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        self.progress.to_bits().hash(&mut h);
        self.thickness.to_bits().hash(&mut h);
        for v in self.track.iter().chain(&self.fill) {
            v.to_bits().hash(&mut h);
        }
        h.finish()
    }
}

fn arc_path(cx: f32, cy: f32, r: f32, start_rad: f32, end_rad: f32, steps: usize) -> PaintPath {
    let mut path = PaintPath::new();
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let angle = start_rad + (end_rad - start_rad) * t;
        let x = cx + r * angle.cos();
        let y = cy + r * angle.sin();
        if i == 0 {
            path.move_to(x, y);
        } else {
            path.line_to(x, y);
        }
    }
    path
}

#[cfg(test)]
mod tests {
    use super::*;
    use nana_ui::runtime::view::signal;
    use nana_ui::runtime::{DocumentId, RuntimeDocument};
    use nana_ui_devtools::agent::RuntimeAgentSession;
    use nanatype_lyrics::PlaybackState;
    use nanatype_model::{Entrance, EntranceKind};
    use nanatype_settings::Settings;
    use nanatype_skin::SkinRegistry;
    use nanatype_template::{SurfaceRole, TEMPLATE_NOW_PLAYING, builtin_templates};

    #[test]
    fn coloured_text_is_moved_only_where_the_card_would_swallow_it() {
        let gold = Rgba8::rgb(0xe2, 0xb5, 0x2b);
        let ds = |accent, card| {
            let mut ds = nanatype_template::DesignSystem::default();
            ds.palette.accent = accent;
            ds.palette.surface_alt = card;
            ds
        };
        for pale in [Rgba8::rgb(255, 255, 255), Rgba8::rgb(0x9b, 0xbc, 0x0f)] {
            for color in [ThemeColor::Rgba(gold), ThemeColor::Accent] {
                let ThemeColor::Rgba(moved) = colored_text(color, &ds(gold, pale)) else {
                    panic!("{color:?} stays unreadable");
                };
                assert!(moved.contrast(pale) >= COLORED_TEXT_MIN);
            }
        }
        // Readable already, or over a card the stream shows through.
        for card in [Rgba8::rgb(0x14, 0x25, 0x7e), Rgba8::rgba(255, 255, 255, 40)] {
            for color in [ThemeColor::Rgba(gold), ThemeColor::Accent] {
                assert_eq!(colored_text(color, &ds(gold, card)), color);
            }
        }
        assert_eq!(
            colored_text(ThemeColor::TextMuted, &ds(gold, Rgba8::rgb(255, 255, 255))),
            ThemeColor::TextMuted
        );
    }

    #[test]
    fn now_playing_renders_headlessly_across_skins_with_metadata_and_times() {
        let registry = SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
        let np_template = Arc::new(builtin_templates()[TEMPLATE_NOW_PLAYING].clone());

        for skin_id in ["nanatype.halo", "nanatype.parchment", "nanatype.night"] {
            let skin = registry.load(skin_id).unwrap().skin;
            let stage = Stage::new(
                Arc::new(Settings::default()),
                skin.clone(),
                crate::i18n::Locale::ZhCn,
            );
            let media_sig = signal(Arc::new(MediaSceneState {
                has_track: true,
                title: "Starlight".into(),
                artist: "Muse".into(),
                album: "Black Holes".into(),
                app_name: "Spotify".into(),
                status: PlaybackState::Playing,
                playing: true,
                paused: false,
                position_ms: 84_000,
                duration_ms: 200_000,
                progress: 0.42,
                has_cover: true,
                cover_url: None,
                ..Default::default()
            }));
            let lyrics_sig = signal(Arc::new(LyricsSceneState {
                has_lyrics: true,
                current: "Hold you in my arms".into(),
                ..Default::default()
            }));
            let display_sig = signal(Arc::new(DisplayView::empty(Entrance {
                kind: EntranceKind::None,
                ms: 0,
            })));
            let history_sig = computed(|| Arc::new(Vec::new()));
            let size_sig = signal([460.0, 128.0]);
            let single_sig = signal(false);

            let params = Arc::new(BTreeMap::from([
                ("show_cover".into(), ParamValue::Bool(true)),
                ("show_lyrics".into(), ParamValue::Bool(true)),
                ("show_progress".into(), ParamValue::Bool(true)),
                ("compact".into(), ParamValue::Bool(false)),
            ]));

            let input = SceneInput {
                stage,
                skin,
                template: np_template.clone(),
                params,
                urls: Arc::new(HashMap::new()),
                media: media_sig,
                lyrics: lyrics_sig,
                display: display_sig,
                history: history_sig,
                size: size_sig,
                single_line: single_sig,
                is_vertical: signal(false),
                dialogue_source: crate::ui::dialogue::Source::Display,
                script_package: None,
                force_universal: false,
            };

            let id = DocumentId::new(1).unwrap();
            let mut doc = RuntimeDocument::new(id);
            doc.context_mut()
                .mount_view_root(id, move || render_scene(input.clone()))
                .unwrap();
            let mut session = RuntimeAgentSession::new(doc, 476, 144).unwrap();
            session.set_gpu_renderers(crate::ui::effects::renderers());
            session.screenshot_rgba().unwrap();

            let dump = session.accessibility_dump();
            let labels: Vec<&str> = dump.iter().filter_map(|n| n.label.as_deref()).collect();
            assert!(
                labels.contains(&"Starlight"),
                "{skin_id}: missing title in {labels:?}"
            );
            assert!(
                labels.contains(&"Muse"),
                "{skin_id}: missing artist in {labels:?}"
            );
            assert!(
                labels.contains(&"1:24") && labels.contains(&"3:20"),
                "{skin_id}: missing formatted timestamps in {labels:?}"
            );
        }
    }

    #[test]
    fn plugin_bindings_lists_and_components_render_and_update_reactively() {
        use nanatype_plugins::{JsSandbox, PluginBindingValue, PluginScalar};
        use nanatype_template::{BindingPath, KitComponent, KitPropValue, TextRole, TextTemplate};

        let mut vm = JsSandbox::new(
            r#"
          const state = reactive({
            tag: "INIT-TAG",
            bpm: 120,
            items: [{ label: "INIT-TAG · 120 BPM" }],
          });
          function redraw() {
            drawCanvas("comp_canvas", 20, 12, (ctx) => {
              ctx.roundRect(0, 0, 12, 12, 2, [80, 180, 240, 255]);
            });
          }
          onEvent("media_update", (e) => {
            state.tag = e.title || "NONE";
            state.bpm = e.title === "Song B" ? 140 : 128;
            state.items = [{ label: state.tag + " · " + state.bpm + " BPM" }];
            redraw();
          });
          redraw();
        "#,
        )
        .unwrap();

        let apply_update = |stage: &Stage, update: nanatype_plugins::PluginUpdate| {
            for (k, val) in update.state_diff {
                let bv = match val {
                    Some(PluginBindingValue::Bool(b)) => BindingValue::Bool(b),
                    Some(PluginBindingValue::Number(n)) => BindingValue::Number(n),
                    Some(PluginBindingValue::String(s)) => BindingValue::String(s),
                    Some(PluginBindingValue::List(items)) => BindingValue::List(Arc::new(
                        items
                            .into_iter()
                            .map(|row| {
                                row.into_iter()
                                    .map(|(rk, rv)| {
                                        let v = match rv {
                                            PluginScalar::Bool(b) => BindingValue::Bool(b),
                                            PluginScalar::Number(n) => BindingValue::Number(n),
                                            PluginScalar::String(s) => BindingValue::String(s),
                                        };
                                        (rk, v)
                                    })
                                    .collect()
                            })
                            .collect(),
                    )),
                    None => BindingValue::None,
                };
                stage.set_plugin_state("example.music", &k, bv);
            }
            for buf in update.canvases {
                stage.set_plugin_canvas("example.music", buf);
            }
        };

        let registry = SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
        let skin = registry.load("nanatype.halo").unwrap().skin;
        let stage = Stage::new(
            Arc::new(Settings::default()),
            skin.clone(),
            crate::i18n::Locale::ZhCn,
        );
        let init_update = vm.take_initial_dispatch().unwrap().update;
        apply_update(&stage, init_update);
        let first_update = vm
            .event(&nanatype_plugins::HostEvent::MediaUpdate {
                has_track: false,
                title: "Song A".into(),
                artist: String::new(),
                album: String::new(),
                app_name: String::new(),
                status: String::new(),
                playing: false,
                duration_ms: 0,
                has_cover: false,
            })
            .unwrap();
        apply_update(&stage, first_update);

        let template = Arc::new(TemplateSpec {
            default_size: [460.0, 140.0],
            overscan: 8.0,
            root: TemplateNode {
                id: Some("card".into()),
                when: None,
                layout: NodeLayout {
                    width: Some(SizeSpec::Fill),
                    height: Some(SizeSpec::Fill),
                    ..NodeLayout::default()
                },
                kind: TemplateNodeKind::Box {
                    surface: SurfaceRole::Primary,
                    children: vec![TemplateNode {
                        id: Some("col".into()),
                        when: None,
                        layout: NodeLayout::default(),
                        kind: TemplateNodeKind::Column {
                            gap: 6.0,
                            align: AxisAlign::Start,
                            justify: JustifyContent::Start,
                            children: vec![
                                TemplateNode {
                                    id: Some("tag_txt".into()),
                                    when: None,
                                    layout: NodeLayout::default(),
                                    kind: TemplateNodeKind::Text {
                                        text: TextTemplate::from("TAG:{state.tag}"),
                                        role: TextRole::Body,
                                        color: None,
                                        size: None,
                                        align: None,
                                        max_lines: None,
                                        ellipsis: false,
                                        light: false,
                                    },
                                },
                                TemplateNode {
                                    id: Some("item_list".into()),
                                    when: None,
                                    layout: NodeLayout::default(),
                                    kind: TemplateNodeKind::List {
                                        direction: Default::default(),
                                        bind: BindingPath::parse("state.items").unwrap(),
                                        gap: 4.0,
                                        reverse: false,
                                        max_items: None,
                                        key_expr: None,
                                        item: Box::new(TemplateNode {
                                            id: None,
                                            when: None,
                                            layout: NodeLayout::default(),
                                            kind: TemplateNodeKind::Text {
                                                text: TextTemplate::from("{item.label}"),
                                                role: TextRole::Caption,
                                                color: None,
                                                size: None,
                                                align: None,
                                                max_lines: None,
                                                ellipsis: false,
                                                light: false,
                                            },
                                        }),
                                    },
                                },
                                TemplateNode {
                                    id: Some("comp_badge".into()),
                                    when: None,
                                    layout: NodeLayout::default(),
                                    kind: TemplateNodeKind::KitComponent {
                                        component: KitComponent::NanaBadge,
                                        variant: Some("accent".into()),
                                        density: None,
                                        props: BTreeMap::from([(
                                            "text".into(),
                                            KitPropValue::Text(TextTemplate::from(
                                                "COMP:{state.tag}",
                                            )),
                                        )]),
                                        slots: BTreeMap::new(),
                                        actions: BTreeMap::new(),
                                    },
                                },
                                TemplateNode {
                                    id: Some("comp_canvas".into()),
                                    when: None,
                                    layout: NodeLayout {
                                        width: Some(SizeSpec::Px(20.0)),
                                        height: Some(SizeSpec::Px(12.0)),
                                        ..NodeLayout::default()
                                    },
                                    kind: TemplateNodeKind::KitComponent {
                                        component: KitComponent::NanaCanvas,
                                        variant: None,
                                        density: None,
                                        props: BTreeMap::new(),
                                        slots: BTreeMap::new(),
                                        actions: BTreeMap::new(),
                                    },
                                },
                            ],
                        },
                    }],
                },
            },
            ..Default::default()
        });

        let input = SceneInput {
            stage,
            skin,
            template,
            params: Arc::new(BTreeMap::new()),
            urls: Arc::new(HashMap::new()),
            media: stage.scene.media_scene,
            lyrics: stage.scene.lyrics_scene,
            display: stage.lyrics.display,
            history: stage.history.rows,
            size: signal([460.0, 140.0]),
            single_line: signal(false),
            is_vertical: signal(false),
            dialogue_source: crate::ui::dialogue::Source::Display,
            script_package: Some("example.music".into()),
            force_universal: false,
        };

        let id = DocumentId::new(1).unwrap();
        let mut doc = RuntimeDocument::new(id);
        doc.context_mut()
            .mount_view_root(id, move || render_scene(input.clone()))
            .unwrap();
        let mut session = RuntimeAgentSession::new(doc, 476, 156).unwrap();
        session.screenshot_rgba().unwrap();

        let dump1 = session.accessibility_dump();
        let labels1: Vec<&str> = dump1.iter().filter_map(|n| n.label.as_deref()).collect();
        assert!(
            labels1.contains(&"TAG:Song A")
                && labels1.contains(&"Song A · 128 BPM")
                && labels1.contains(&"COMP:Song A"),
            "initial plugin bindings/list/component missing: {labels1:?}"
        );

        let second_update = vm
            .event(&nanatype_plugins::HostEvent::MediaUpdate {
                has_track: false,
                title: "Song B".into(),
                artist: String::new(),
                album: String::new(),
                app_name: String::new(),
                status: String::new(),
                playing: false,
                duration_ms: 0,
                has_cover: false,
            })
            .unwrap();
        apply_update(&stage, second_update);
        session.screenshot_rgba().unwrap();

        let dump2 = session.accessibility_dump();
        let labels2: Vec<&str> = dump2.iter().filter_map(|n| n.label.as_deref()).collect();
        assert!(
            labels2.contains(&"TAG:Song B")
                && labels2.contains(&"Song B · 140 BPM")
                && labels2.contains(&"COMP:Song B"),
            "updated plugin bindings/list/component missing: {labels2:?}"
        );
    }

    #[test]
    fn rich_text_reveal_vertical_anchor_and_component_props_render_cleanly() {
        use nanatype_model::{Document, Rgba8};
        use nanatype_template::{
            Anchor, BindingPath, KitComponent, KitPropValue, NodeLayout, PositionMode,
            RevealBindingMode, SizeSpec, TemplateNode, TemplateSpec, TextRole, TextTemplate,
        };

        let registry = SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
        let skin = registry.load("nanatype.halo").unwrap().skin;
        let stage = Stage::new(
            Arc::new(Settings::default()),
            skin.clone(),
            crate::i18n::Locale::EnUs,
        );
        stage.scene.lyrics_scene.set(Arc::new(LyricsSceneState {
            current: "CoopStage".into(),
            ..Default::default()
        }));
        stage.scene.media_scene.set(Arc::new(MediaSceneState {
            has_track: true,
            title: "Encore".into(),
            artist: "Ready!".into(),
            cover_accent: Some(Rgba8::rgb(80, 190, 255)),
            ..Default::default()
        }));
        stage.lyrics.display.update(|d| {
            let mut next = (**d).clone();
            next.empty = false;
            next.doc = Arc::new(Document::plain("Revealed line"));
            *d = Arc::new(next);
        });

        let template = Arc::new(TemplateSpec {
            default_size: [480.0, 180.0],
            overscan: 0.0,
            root: TemplateNode {
                id: Some("root".into()),
                when: None,
                layout: NodeLayout {
                    width: Some(SizeSpec::Fill),
                    height: Some(SizeSpec::Fill),
                    ..NodeLayout::default()
                },
                kind: TemplateNodeKind::Box {
                    surface: nanatype_template::SurfaceRole::Primary,
                    children: vec![
                        TemplateNode {
                            id: Some("rt".into()),
                            when: Some(nanatype_template::Condition::Truthy(
                                BindingPath::parse("media.has_track").unwrap(),
                            )),
                            layout: NodeLayout {
                                position: PositionMode::Absolute,
                                anchor: Some(Anchor::Center),
                                width: Some(SizeSpec::Px(220.0)),
                                height: Some(SizeSpec::Px(100.0)),
                                ..NodeLayout::default()
                            },
                            kind: TemplateNodeKind::RichText {
                                bind: BindingPath::parse("dialogue.document").unwrap(),
                                role: TextRole::Body,
                                reveal_mode: RevealBindingMode::Dialogue,
                                vertical_capable: true,
                                max_lines: None,
                            },
                        },
                        TemplateNode {
                            id: Some("scene_lbl".into()),
                            when: None,
                            layout: NodeLayout::default(),
                            kind: TemplateNodeKind::Text {
                                text: TextTemplate::from("{lyrics.current}:{media.artist}"),
                                role: TextRole::Heading,
                                color: None,
                                size: None,
                                align: None,
                                max_lines: None,
                                ellipsis: false,
                                light: false,
                            },
                        },
                        TemplateNode {
                            id: Some("comp".into()),
                            when: None,
                            layout: NodeLayout::default(),
                            kind: TemplateNodeKind::KitComponent {
                                component: KitComponent::NanaBadge,
                                variant: Some("pill".into()),
                                density: None,
                                props: BTreeMap::from([(
                                    "text".into(),
                                    KitPropValue::Text(TextTemplate::from("PROP:{media.title}")),
                                )]),
                                slots: BTreeMap::new(),
                                actions: BTreeMap::new(),
                            },
                        },
                    ],
                },
            },
            ..Default::default()
        });

        let vert_sig = signal(true);
        let input = SceneInput {
            stage,
            skin,
            template,
            params: Arc::new(BTreeMap::new()),
            urls: Arc::new(HashMap::new()),
            media: stage.scene.media_scene,
            lyrics: stage.scene.lyrics_scene,
            display: stage.lyrics.display,
            history: stage.history.rows,
            size: signal([480.0, 180.0]),
            single_line: signal(false),
            is_vertical: vert_sig,
            dialogue_source: crate::ui::dialogue::Source::Display,
            script_package: None,
            force_universal: false,
        };

        let id = DocumentId::new(1).unwrap();
        let mut doc = RuntimeDocument::new(id);
        doc.context_mut()
            .mount_view_root(id, move || render_scene(input.clone()))
            .unwrap();
        let mut session = RuntimeAgentSession::new(doc, 480, 180).unwrap();
        session.screenshot_rgba().unwrap();

        let dump = session.accessibility_dump();
        let labels: Vec<&str> = dump.iter().filter_map(|n| n.label.as_deref()).collect();
        assert!(
            labels.contains(&"CoopStage:Ready!") && labels.contains(&"PROP:Encore"),
            "expected scene and component props labels in {labels:?}"
        );
        let world = session.document().context().world();
        let mut root = nana_ui::runtime::StableNodeId::new(dump[0].id).unwrap();
        while let Some(snap) = world.node(root) {
            let Some(parent) = snap.parent else { break };
            root = parent;
        }
        let mut stack = vec![root];
        let mut rt_node = None;
        while let Some(nid) = stack.pop() {
            if world.text_layout(nid).is_some() && world.glyph_presentation(nid).is_some() {
                rt_node = Some(nid);
                break;
            }
            if let Some(snap) = world.node(nid) {
                stack.extend(snap.children);
            }
        }
        let rt_node = rt_node.expect("RichText node with GPU presentation should be mounted");
        let (_, rt_layout) = world.text_layout(rt_node).unwrap();
        assert!(
            rt_layout.is_vertical(),
            "RichText with vertical_capable=true should use vertical writing mode"
        );
        let rt_box = world.layout_box(rt_node).unwrap();
        assert!(
            rt_box.x >= 110.0 && rt_box.x <= 150.0 && rt_box.y >= 20.0 && rt_box.y <= 60.0,
            "Anchor::Center 220x100 inside 480x180 should be centered around (130, 40), got {:?}",
            rt_box
        );
    }

    #[test]
    fn unwritten_spacing_sides_keep_what_the_box_had() {
        use nana_ui_core::{LayoutStyle, LengthSpec};
        use nanatype_template::{NodeLayout, Spacing};

        let mut layout = LayoutStyle {
            padding_top: Some(LengthSpec::Px(12.0)),
            padding_left: Some(LengthSpec::Px(16.0)),
            ..LayoutStyle::default()
        };
        super::apply_node_layout(
            &mut layout,
            &NodeLayout {
                padding: Spacing {
                    left: Some(0.0),
                    ..Spacing::default()
                },
                margin: Spacing {
                    bottom: Some(-4.0),
                    ..Spacing::default()
                },
                ..NodeLayout::default()
            },
        );
        assert_eq!(layout.padding_top, Some(LengthSpec::Px(12.0)));
        assert_eq!(layout.padding_left, Some(LengthSpec::Px(0.0)));
        assert_eq!(layout.margin_bottom, Some(LengthSpec::Px(-4.0)));
        assert_eq!(layout.margin_top, None);
    }

    #[test]
    fn unwritten_inset_sides_leave_the_box_unpinned() {
        use nana_ui_core::{LayoutStyle, LengthSpec};
        use nanatype_template::{InsetSide, Insets, NodeLayout, PositionMode};

        let mut layout = LayoutStyle::default();
        super::apply_node_layout(
            &mut layout,
            &NodeLayout {
                position: PositionMode::Absolute,
                inset: Insets {
                    top: Some(InsetSide::Auto),
                    right: Some(InsetSide::Px(10.0)),
                    bottom: Some(InsetSide::Px(0.0)),
                    left: None,
                },
                ..NodeLayout::default()
            },
        );
        assert_eq!(layout.offset_top, None);
        assert_eq!(layout.offset_right, Some(LengthSpec::Px(10.0)));
        assert_eq!(layout.offset_bottom, Some(LengthSpec::Px(0.0)));
        assert_eq!(layout.offset_left, None);
    }

    #[test]
    fn marquee_turns_without_a_jump() {
        use super::marquee_offset;
        // 100 px wide, 20 px gap: one turn is 120 px.
        assert_eq!(marquee_offset(0, 60.0, 100.0, 20.0, false), 0.0);
        assert_eq!(marquee_offset(1_000, 60.0, 100.0, 20.0, false), -60.0);
        assert!((marquee_offset(2_000, 60.0, 100.0, 20.0, false) - 0.0).abs() < 1e-3);
        assert_eq!(marquee_offset(1_000, 60.0, 100.0, 20.0, true), -60.0);
        assert_eq!(marquee_offset(500, 60.0, 100.0, 20.0, true), -90.0);
        assert_eq!(marquee_offset(1_000, 0.0, 100.0, 20.0, false), 0.0);
    }

    #[test]
    fn keyed_list_retains_existing_siblings_when_item_added_or_updated() {
        use super::super::context::LyricLineItem;
        use nanatype_template::{
            BindingPath, NodeLayout, SizeSpec, TemplateNode, TemplateSpec, TextRole, TextTemplate,
        };

        let registry = SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
        let skin = registry.load("nanatype.halo").unwrap().skin;
        let stage = Stage::new(
            Arc::new(Settings::default()),
            skin.clone(),
            crate::i18n::Locale::EnUs,
        );
        stage.scene.lyrics_scene.set(Arc::new(LyricsSceneState {
            has_lyrics: true,
            lines: Arc::new(vec![
                LyricLineItem {
                    text: "Line One".into(),
                    secondary: String::new(),
                    active: true,
                    past: false,
                    index: 0,
                },
                LyricLineItem {
                    text: "Line Two".into(),
                    secondary: String::new(),
                    active: false,
                    past: false,
                    index: 1,
                },
            ]),
            ..Default::default()
        }));

        let template = Arc::new(TemplateSpec {
            default_size: [400.0, 200.0],
            overscan: 0.0,
            root: TemplateNode {
                id: Some("root".into()),
                when: None,
                layout: NodeLayout {
                    width: Some(SizeSpec::Fill),
                    height: Some(SizeSpec::Fill),
                    ..NodeLayout::default()
                },
                kind: TemplateNodeKind::Box {
                    surface: nanatype_template::SurfaceRole::Primary,
                    children: vec![
                        TemplateNode {
                            id: Some("lyric_list".into()),
                            when: None,
                            layout: NodeLayout::default(),
                            kind: TemplateNodeKind::List {
                                bind: BindingPath::parse("lyrics.lines").unwrap(),
                                gap: 4.0,
                                direction: ListDirection::Column,
                                reverse: false,
                                max_items: None,
                                key_expr: None,
                                item: Box::new(TemplateNode {
                                    id: Some("row_txt".into()),
                                    when: None,
                                    layout: NodeLayout::default(),
                                    kind: TemplateNodeKind::Text {
                                        text: TextTemplate::from("{item.text}"),
                                        role: TextRole::Body,
                                        color: None,
                                        size: None,
                                        align: None,
                                        max_lines: None,
                                        ellipsis: false,
                                        light: false,
                                    },
                                }),
                            },
                        },
                        TemplateNode {
                            id: Some("empty_txt".into()),
                            when: Some(Condition::Not(Box::new(Condition::Truthy(
                                BindingPath::parse("lyrics.has_lyrics").unwrap(),
                            )))),
                            layout: NodeLayout::default(),
                            kind: TemplateNodeKind::Text {
                                text: TextTemplate::from("EMPTY"),
                                role: TextRole::Meta,
                                color: None,
                                size: None,
                                align: None,
                                max_lines: None,
                                ellipsis: false,
                                light: false,
                            },
                        },
                    ],
                },
            },
            ..Default::default()
        });

        let input = SceneInput {
            stage,
            skin,
            template,
            params: Arc::new(BTreeMap::new()),
            urls: Arc::new(HashMap::new()),
            media: stage.scene.media_scene,
            lyrics: stage.scene.lyrics_scene,
            display: stage.lyrics.display,
            history: stage.history.rows,
            size: signal([400.0, 200.0]),
            single_line: signal(false),
            is_vertical: signal(false),
            dialogue_source: crate::ui::dialogue::Source::Display,
            script_package: None,
            force_universal: false,
        };

        let id = DocumentId::new(1).unwrap();
        let mut doc = RuntimeDocument::new(id);
        doc.context_mut()
            .mount_view_root(id, move || render_scene(input.clone()))
            .unwrap();
        let mut session = RuntimeAgentSession::new(doc, 400, 200).unwrap();
        session.screenshot_rgba().unwrap();

        let find_node_id = |session: &RuntimeAgentSession, text: &str| {
            session
                .accessibility_dump()
                .into_iter()
                .find(|n| n.label.as_deref() == Some(text))
                .map(|n| n.id)
        };

        let line1_id_before = find_node_id(&session, "Line One").expect("Line One mounted");
        let line2_id_before = find_node_id(&session, "Line Two").expect("Line Two mounted");

        // Append Line Three and update Line One's active flag; Line Two should keep the exact same StableNodeId.
        stage.scene.lyrics_scene.set(Arc::new(LyricsSceneState {
            has_lyrics: true,
            lines: Arc::new(vec![
                LyricLineItem {
                    text: "Line One (edited)".into(),
                    secondary: String::new(),
                    active: false,
                    past: true,
                    index: 0,
                },
                LyricLineItem {
                    text: "Line Two".into(),
                    secondary: String::new(),
                    active: true,
                    past: false,
                    index: 1,
                },
                LyricLineItem {
                    text: "Line Three".into(),
                    secondary: String::new(),
                    active: false,
                    past: false,
                    index: 2,
                },
            ]),
            ..Default::default()
        }));
        session.screenshot_rgba().unwrap();

        let line1_id_after = find_node_id(&session, "Line One (edited)").expect("Line One updated");
        let line2_id_after = find_node_id(&session, "Line Two").expect("Line Two still mounted");
        let line3_id_after = find_node_id(&session, "Line Three").expect("Line Three added");

        assert_eq!(
            line1_id_before, line1_id_after,
            "keyed item 0 should update in place without remounting"
        );
        assert_eq!(
            line2_id_before, line2_id_after,
            "unchanged sibling item 1 should keep its retained node id"
        );
        assert_ne!(line2_id_after, line3_id_after);

        // Clear list to verify empty state mounts cleanly.
        stage
            .scene
            .lyrics_scene
            .set(Arc::new(LyricsSceneState::default()));
        session.screenshot_rgba().unwrap();
        assert!(
            find_node_id(&session, "EMPTY").is_some(),
            "empty fallback should appear when list becomes empty"
        );
    }

    #[test]
    fn lazy_signal_subscription_skips_unaffected_namespaces_in_render_scene() {
        use crate::domain::live::ClockSceneState;
        use nanatype_template::{
            BindingPath, NodeLayout, SizeSpec, TemplateNode, TemplateSpec, TextRole, TextTemplate,
        };
        use std::sync::atomic::{AtomicUsize, Ordering};

        let registry = SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
        let skin = registry.load("nanatype.halo").unwrap().skin;
        let stage = Stage::new(
            Arc::new(Settings::default()),
            skin.clone(),
            crate::i18n::Locale::EnUs,
        );

        let speaker_evals = Arc::new(AtomicUsize::new(0));
        let speaker_evals_hook = speaker_evals.clone();

        // Build a scene referencing only `media.title` and `dialogue.speaker.name` (in separate nodes),
        // with a static `clock`-free template so mutating `clock_scene` or `lyrics_scene` never re-runs.
        let template = Arc::new(TemplateSpec {
            default_size: [360.0, 120.0],
            overscan: 0.0,
            root: TemplateNode {
                id: Some("col".into()),
                when: None,
                layout: NodeLayout {
                    width: Some(SizeSpec::Fill),
                    height: Some(SizeSpec::Fill),
                    ..NodeLayout::default()
                },
                kind: TemplateNodeKind::Column {
                    gap: 4.0,
                    align: AxisAlign::Start,
                    justify: JustifyContent::Start,
                    children: vec![
                        TemplateNode {
                            id: Some("media_txt".into()),
                            when: None,
                            layout: NodeLayout::default(),
                            kind: TemplateNodeKind::Text {
                                text: TextTemplate::from("{media.title}"),
                                role: TextRole::Body,
                                color: None,
                                size: None,
                                align: None,
                                max_lines: None,
                                ellipsis: false,
                                light: false,
                            },
                        },
                        TemplateNode {
                            id: Some("speaker_txt".into()),
                            when: None,
                            layout: NodeLayout::default(),
                            kind: TemplateNodeKind::Text {
                                text: TextTemplate::from("{dialogue.speaker.name}"),
                                role: TextRole::Meta,
                                color: None,
                                size: None,
                                align: None,
                                max_lines: None,
                                ellipsis: false,
                                light: false,
                            },
                        },
                    ],
                },
            },
            ..Default::default()
        });

        stage.lyrics.display.update(|d| {
            let mut next = (**d).clone();
            next.speaker.name = "Aria".into();
            *d = Arc::new(next);
        });
        stage.scene.media_scene.set(Arc::new(MediaSceneState {
            title: "Track A".into(),
            ..Default::default()
        }));

        let input = SceneInput {
            stage,
            skin,
            template,
            params: Arc::new(BTreeMap::new()),
            urls: Arc::new(HashMap::new()),
            media: stage.scene.media_scene,
            lyrics: stage.scene.lyrics_scene,
            display: stage.lyrics.display,
            history: stage.history.rows,
            size: signal([360.0, 120.0]),
            single_line: signal(false),
            is_vertical: signal(false),
            dialogue_source: crate::ui::dialogue::Source::Display,
            script_package: None,
            force_universal: false,
        };

        let ctx_probe = RenderCtx {
            scene: input.stage.scene,
            chrome: input.stage.chrome,
            display: input.stage.display,
            plugins: input.stage.plugin,
            input: input.clone(),
            design_system: Arc::new(input.skin.effective_design_system().clone()),
            materials_enabled: false,
            item: None,
            key_suffix: None,
            slot_text: None,
            style_parents: Arc::new(Vec::new()),
            part_path: Arc::new(vec![NodeStep::Root]),
            part_ancestors: Arc::new(Vec::new()),
            template_parts: Arc::new(BTreeMap::new()),
            containers: Arc::new(Vec::new()),
            display_reveal: None,
            shader_admission: Arc::new(RuntimeShaderAdmission::unmanaged()),
        };
        let speaker_bp = BindingPath::parse("dialogue.speaker.name").unwrap();

        let id = DocumentId::new(1).unwrap();
        let mut doc = RuntimeDocument::new(id);
        doc.context_mut()
            .mount_view_root(id, move || {
                let last_speaker = signal(String::new());
                watch_effect(move || {
                    speaker_evals_hook.fetch_add(1, Ordering::SeqCst);
                    let val = ctx_probe.eval_now(|ec| eval_binding(&speaker_bp, ec).as_text());
                    last_speaker.set_if_changed(val);
                });
                render_scene(input.clone())
            })
            .unwrap();
        let mut session = RuntimeAgentSession::new(doc, 360, 120).unwrap();
        session.screenshot_rgba().unwrap();
        assert_eq!(speaker_evals.load(Ordering::SeqCst), 1);

        // Mutating unrelated signals (`clock_scene`, `media_scene`, `lyrics_scene`)
        // MUST NOT re-trigger the `dialogue.speaker.name` observer!
        stage.scene.clock_scene.set(ClockSceneState {
            unix_ms: 9_999_000,
            session_ms: 1_000,
            offset_secs: 0,
        });
        stage.scene.media_scene.set(Arc::new(MediaSceneState {
            title: "Track B".into(),
            ..Default::default()
        }));
        stage.scene.lyrics_scene.set(Arc::new(LyricsSceneState {
            current: "New lyric".into(),
            ..Default::default()
        }));
        session.screenshot_rgba().unwrap();
        assert_eq!(
            speaker_evals.load(Ordering::SeqCst),
            1,
            "unaffected signal mutations must not re-run unsubscribed LazyScene observer"
        );

        let labels: Vec<String> = session
            .accessibility_dump()
            .into_iter()
            .filter_map(|n| n.label)
            .collect();
        assert!(
            labels.contains(&"Track B".to_owned()),
            "media_txt should update: {labels:?}"
        );
        assert!(
            labels.contains(&"Aria".to_owned()),
            "speaker_txt should remain: {labels:?}"
        );

        // Mutating `lyrics_display` DOES re-trigger the `dialogue.speaker.name` observer.
        stage.lyrics.display.update(|d| {
            let mut next = (**d).clone();
            next.speaker.name = "Mio".into();
            *d = Arc::new(next);
        });
        session.screenshot_rgba().unwrap();
        assert_eq!(speaker_evals.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn vue_sfc_kit_components_render_end_to_end_through_scene_engine() {
        let sfc = r#"
<script setup>
defineMeta({
  name: "Vue Kit Card",
  default_size: [420, 160]
})
</script>
<template>
  <NanaFrame density="compact">
    <NanaCard variant="accent">
      <template #title>
        <Text>{{ media.title }}</Text>
      </template>
      <template #trailing>
        <NanaBadge label="SFC" variant="accent" />
      </template>
      <NanaStat label="ARTIST" :value="media.artist" />
      <NanaProgress :value="media.progress" />
    </NanaCard>
  </NanaFrame>
</template>
"#;
        let compiled = nanatype_template::compile_sfc("card.vue", sfc).unwrap();
        let registry = SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
        let skin = registry.load("nanatype.halo").unwrap().skin;
        let stage = Stage::new(
            Arc::new(Settings::default()),
            skin.clone(),
            crate::i18n::Locale::EnUs,
        );
        stage.scene.media_scene.set(Arc::new(MediaSceneState {
            has_track: true,
            title: "Starlight".into(),
            artist: "Muse".into(),
            progress: 0.5,
            ..Default::default()
        }));

        let input = SceneInput {
            stage,
            skin,
            template: Arc::new(compiled.spec),
            params: Arc::new(BTreeMap::new()),
            urls: Arc::new(HashMap::new()),
            media: stage.scene.media_scene,
            lyrics: stage.scene.lyrics_scene,
            display: stage.lyrics.display,
            history: stage.history.rows,
            size: signal([420.0, 160.0]),
            single_line: signal(false),
            is_vertical: signal(false),
            dialogue_source: crate::ui::dialogue::Source::Display,
            script_package: None,
            force_universal: false,
        };

        let id = DocumentId::new(1).unwrap();
        let mut doc = RuntimeDocument::new(id);
        doc.context_mut()
            .mount_view_root(id, move || render_scene(input.clone()))
            .unwrap();
        let mut session = RuntimeAgentSession::new(doc, 420, 160).unwrap();
        session.set_gpu_renderers(crate::ui::effects::renderers());
        session.screenshot_rgba().unwrap();

        let labels: Vec<String> = session
            .accessibility_dump()
            .into_iter()
            .filter_map(|n| n.label)
            .collect();
        for expected in ["Starlight", "SFC", "ARTIST", "Muse"] {
            assert!(
                labels.iter().any(|l| l == expected),
                "missing expected Vue Kit label `{expected}` in {labels:?}"
            );
        }

        // Verify reactive media_scene mutation updates bound KitComponent props.
        stage.scene.media_scene.set(Arc::new(MediaSceneState {
            has_track: true,
            title: "Supermassive".into(),
            artist: "Muse".into(),
            progress: 0.8,
            ..Default::default()
        }));
        session.screenshot_rgba().unwrap();
        let updated: Vec<String> = session
            .accessibility_dump()
            .into_iter()
            .filter_map(|n| n.label)
            .collect();
        assert!(
            updated.iter().any(|l| l == "Supermassive"),
            "expected reactive title update in {updated:?}"
        );
    }

    #[test]
    fn state_signals_update_per_field_without_invalidating_unrelated_bindings() {
        use nanatype_template::{ScriptPolicy, compile_sfc_with_policy};
        use std::sync::atomic::{AtomicUsize, Ordering};

        let registry = SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
        let skin = registry.load("nanatype.halo").unwrap().skin;
        let stage = Stage::new(
            Arc::new(Settings::default()),
            skin.clone(),
            crate::i18n::Locale::EnUs,
        );

        let pkg = "example.counter";
        stage.set_plugin_state(pkg, "count", BindingValue::Number(1.0));
        stage.set_plugin_state(pkg, "label", BindingValue::String("Ready".into()));

        let count_sig = stage.plugin_state_signal(pkg, "count");
        let label_sig = stage.plugin_state_signal(pkg, "label");
        let label_reads = Arc::new(AtomicUsize::new(0));
        let count_reads = Arc::new(AtomicUsize::new(0));

        let label_counter = label_reads.clone();
        let count_counter = count_reads.clone();
        let label_computed = computed(move || {
            label_counter.fetch_add(1, Ordering::SeqCst);
            label_sig.get().as_text()
        });
        let count_computed = computed(move || {
            count_counter.fetch_add(1, Ordering::SeqCst);
            count_sig.get().as_text()
        });
        assert_eq!(label_computed.get(), "Ready");
        assert_eq!(count_computed.get(), "1");
        assert_eq!(label_reads.load(Ordering::SeqCst), 1);
        assert_eq!(count_reads.load(Ordering::SeqCst), 1);

        let compiled = compile_sfc_with_policy(
            "counter.vue",
            r#"
<script setup>
const state = reactive({ count: 0, label: "Ready" });
</script>
<template>
  <NanaPanel id="panel">
    <Text id="count">{{ state.count }}</Text>
    <Text id="label">{{ state.label }}</Text>
  </NanaPanel>
</template>
"#,
            ScriptPolicy::AllowRuntime,
        )
        .unwrap();

        let input = SceneInput {
            stage,
            skin,
            template: Arc::new(compiled.spec),
            params: Arc::new(BTreeMap::new()),
            urls: Arc::new(HashMap::new()),
            media: stage.scene.media_scene,
            lyrics: stage.scene.lyrics_scene,
            display: stage.lyrics.display,
            history: stage.history.rows,
            size: signal([320.0, 120.0]),
            single_line: signal(false),
            is_vertical: signal(false),
            dialogue_source: crate::ui::dialogue::Source::Display,
            script_package: Some(pkg.into()),
            force_universal: false,
        };

        let id = DocumentId::new(1).unwrap();
        let mut doc = RuntimeDocument::new(id);
        doc.context_mut()
            .mount_view_root(id, move || render_scene(input.clone()))
            .unwrap();
        let mut session = RuntimeAgentSession::new(doc, 320, 120).unwrap();
        session.set_gpu_renderers(crate::ui::effects::renderers());
        session.screenshot_rgba().unwrap();

        // Mutating `state.count` must only invalidate `count`, never `label`.
        stage.set_plugin_state(pkg, "count", BindingValue::Number(2.0));
        session.screenshot_rgba().unwrap();
        assert_eq!(count_computed.get(), "2");
        assert_eq!(label_computed.get(), "Ready");
        assert_eq!(count_reads.load(Ordering::SeqCst), 2);
        assert_eq!(label_reads.load(Ordering::SeqCst), 1);

        let labels: Vec<String> = session
            .accessibility_dump()
            .into_iter()
            .filter_map(|n| n.label)
            .collect();
        assert!(
            labels.iter().any(|l| l == "2"),
            "missing updated count in {labels:?}"
        );
        assert!(
            labels.iter().any(|l| l == "Ready"),
            "missing label in {labels:?}"
        );

        // Clearing package state resets signals cleanly.
        stage.clear_plugin_state(pkg);
        assert_eq!(count_sig.get_untracked(), BindingValue::None);
        assert_eq!(label_sig.get_untracked(), BindingValue::None);
    }

    #[test]
    fn incompatible_skin_renders_placeholder_unless_force_universal() {
        let registry = SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
        // ADV styles neither the panel nor the header of the to-do list.
        let skin = registry.load("nanatype.adv").unwrap().skin;

        let template = Arc::new(
            nanatype_template::builtin_templates()[nanatype_template::TEMPLATE_TODO].clone(),
        );

        // Strict contract: without force_universal_template, show localized compat placeholder.
        let stage = Stage::new(
            Arc::new(Settings::default()),
            skin.clone(),
            crate::i18n::Locale::EnUs,
        );
        let input = SceneInput {
            stage,
            skin: skin.clone(),
            template: template.clone(),
            params: Arc::new(BTreeMap::new()),
            urls: Arc::new(HashMap::new()),
            media: stage.scene.media_scene,
            lyrics: stage.scene.lyrics_scene,
            display: stage.lyrics.display,
            history: stage.history.rows,
            size: signal([480.0, 140.0]),
            single_line: signal(false),
            is_vertical: signal(false),
            dialogue_source: crate::ui::dialogue::Source::Display,
            script_package: None,
            force_universal: false,
        };
        let id = DocumentId::new(1).unwrap();
        let mut doc = RuntimeDocument::new(id);
        doc.context_mut()
            .mount_view_root(id, move || render_scene(input.clone()))
            .unwrap();
        let mut session = RuntimeAgentSession::new(doc, 480, 140).unwrap();
        session.screenshot_rgba().unwrap();
        let labels: Vec<String> = session
            .accessibility_dump()
            .into_iter()
            .filter_map(|n| n.label)
            .collect();
        assert!(
            labels.iter().any(|l| l == "Incompatible"),
            "expected compat placeholder title, got {labels:?}"
        );
        assert!(
            labels
                .iter()
                .any(|l| l.contains(nanatype_template::TEMPLATE_TODO)),
            "expected template ID in compat placeholder, got {labels:?}"
        );

        // Opting into `force_universal` allows rendering with base kit fallback.
        let forced_stage = Stage::new(
            Arc::new(Settings::default()),
            skin.clone(),
            crate::i18n::Locale::EnUs,
        );
        let forced_input = SceneInput {
            stage: forced_stage,
            skin,
            template,
            params: Arc::new(BTreeMap::new()),
            urls: Arc::new(HashMap::new()),
            media: forced_stage.scene.media_scene,
            lyrics: forced_stage.scene.lyrics_scene,
            display: forced_stage.lyrics.display,
            history: forced_stage.history.rows,
            size: signal([480.0, 140.0]),
            single_line: signal(false),
            is_vertical: signal(false),
            dialogue_source: crate::ui::dialogue::Source::Display,
            script_package: None,
            force_universal: true,
        };
        let id2 = DocumentId::new(2).unwrap();
        let mut doc2 = RuntimeDocument::new(id2);
        doc2.context_mut()
            .mount_view_root(id2, move || render_scene(forced_input.clone()))
            .unwrap();
        let mut session2 = RuntimeAgentSession::new(doc2, 480, 140).unwrap();
        session2.screenshot_rgba().unwrap();
        let forced_labels: Vec<String> = session2
            .accessibility_dump()
            .into_iter()
            .filter_map(|n| n.label)
            .collect();
        assert!(
            !forced_labels.iter().any(|l| l == "Incompatible"),
            "expected universal fallback when forced, got {forced_labels:?}"
        );
    }

    #[test]
    fn plugin_list_and_kit_leaf_reactivity_preserve_node_ids() {
        let registry = SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
        let skin = registry.load("nanatype.halo").unwrap().skin;
        let stage = Stage::new(
            Arc::new(Settings::default()),
            skin.clone(),
            crate::i18n::Locale::EnUs,
        );

        let rows_v1 = BindingValue::List(Arc::new(vec![
            BTreeMap::from([
                ("id".to_owned(), BindingValue::String("a".into())),
                ("name".to_owned(), BindingValue::String("Alpha".into())),
            ]),
            BTreeMap::from([
                ("id".to_owned(), BindingValue::String("b".into())),
                ("name".to_owned(), BindingValue::String("Beta".into())),
            ]),
        ]));
        stage
            .plugin_state_signal("acme.feed", "entries")
            .set(rows_v1);
        stage
            .plugin_state_signal("acme.feed", "pct")
            .set(BindingValue::Number(0.25));
        stage
            .plugin_state_signal("acme.feed", "stat_val")
            .set(BindingValue::String("10".into()));
        stage
            .plugin_state_signal("acme.feed", "badge_txt")
            .set(BindingValue::String("NEW".into()));

        let compiled = nanatype_template::compile_sfc(
            "test.plugin.leaf",
            r#"
<template>
  <Column gap="4">
    <NanaHeader title="Dashboard" :subtitle="plugin.acme.feed.badge_txt" />
    <NanaProgress :progress="plugin.acme.feed.pct" :max="1" label="Load" />
    <NanaStat label="Items" :value="plugin.acme.feed.stat_val" />
    <NanaBadge :text="plugin.acme.feed.badge_txt" />
    <Column v-for="item in plugin.acme.feed.entries" :key="item.id">
      <Text>{{ item.name }}</Text>
    </Column>
  </Column>
</template>
"#,
        )
        .unwrap();

        let input = SceneInput {
            stage,
            skin,
            template: Arc::new(compiled.spec),
            params: Arc::new(BTreeMap::new()),
            urls: Arc::new(HashMap::new()),
            media: stage.scene.media_scene,
            lyrics: stage.scene.lyrics_scene,
            display: stage.lyrics.display,
            history: stage.history.rows,
            size: signal([360.0, 240.0]),
            single_line: signal(false),
            is_vertical: signal(false),
            dialogue_source: crate::ui::dialogue::Source::Display,
            script_package: None,
            force_universal: true,
        };

        let id = DocumentId::new(1).unwrap();
        let mut doc = RuntimeDocument::new(id);
        doc.context_mut()
            .mount_view_root(id, move || render_scene(input.clone()))
            .unwrap();
        let mut session = RuntimeAgentSession::new(doc, 360, 240).unwrap();
        session.set_gpu_renderers(crate::ui::effects::renderers());
        session.screenshot_rgba().unwrap();

        let find_id = |session: &RuntimeAgentSession, text: &str| {
            session
                .accessibility_dump()
                .into_iter()
                .find(|n| n.label.as_deref() == Some(text))
                .map(|n| n.id)
        };

        let header_id_before = find_id(&session, "Dashboard").expect("header");
        let stat_id_before = find_id(&session, "10").expect("stat");
        let badge_id_before = find_id(&session, "NEW").expect("badge");
        let beta_id_before = find_id(&session, "Beta").expect("beta row");

        // Update plugin state and list entries (keeping "b", replacing "a" with "c").
        stage
            .plugin_state_signal("acme.feed", "pct")
            .set(BindingValue::Number(0.8));
        stage
            .plugin_state_signal("acme.feed", "stat_val")
            .set(BindingValue::String("99".into()));
        stage
            .plugin_state_signal("acme.feed", "badge_txt")
            .set(BindingValue::String("LIVE".into()));
        stage
            .plugin_state_signal("acme.feed", "entries")
            .set(BindingValue::List(Arc::new(vec![
                BTreeMap::from([
                    ("id".to_owned(), BindingValue::String("b".into())),
                    ("name".to_owned(), BindingValue::String("Beta".into())),
                ]),
                BTreeMap::from([
                    ("id".to_owned(), BindingValue::String("c".into())),
                    ("name".to_owned(), BindingValue::String("Gamma".into())),
                ]),
            ])));
        session.screenshot_rgba().unwrap();

        assert_eq!(
            find_id(&session, "Dashboard"),
            Some(header_id_before),
            "NanaHeader leaf bind should not tear down title node"
        );
        assert_eq!(
            find_id(&session, "99"),
            Some(stat_id_before),
            "NanaStat leaf bind should update value in place"
        );
        assert_eq!(
            find_id(&session, "LIVE"),
            Some(badge_id_before),
            "NanaBadge leaf bind should update text in place"
        );
        assert_eq!(
            find_id(&session, "Beta"),
            Some(beta_id_before),
            "plugin.<pkg>.<list> keyed row should keep StableNodeId"
        );
        assert!(
            find_id(&session, "Gamma").is_some(),
            "new row Gamma mounted"
        );
        assert!(
            find_id(&session, "Alpha").is_none(),
            "removed row Alpha unmounted"
        );
    }

    #[test]
    fn exported_template_part_renders_compiled_ntcss_at_runtime() {
        fn leak(value: String) -> &'static [u8] {
            Box::leak(value.into_bytes().into_boxed_slice())
        }
        let package = leak(
            r#"
format = 1
schema = 6
id = "test.tpl"
version = "1.0.0"
min_app = "1.0.0"
capabilities = ["skin", "template"]
"#
            .into(),
        );
        let css = leak(
            r#"
template[data-template="test.tpl/widget"][part="title"] {
  width: 120px;
  height: 40px;
  background: #123456;
}
"#
            .into(),
        );
        let template = leak(
            r#"
<template>
  <Text part="title">Styled</Text>
</template>
"#
            .into(),
        );
        let files: Arc<dyn nanatype_pkg::SkinFiles> = Arc::new(nanatype_pkg::MemoryFiles::new(&[
            ("package.toml", package),
            ("skin.ntcss", css),
            ("templates/widget.vue", template),
        ]));
        let loaded = nanatype_skin::load(
            files,
            nanatype_pkg::SkinOrigin::Builtin,
            &(),
            env!("CARGO_PKG_VERSION"),
        )
        .expect("css-only template package loads");
        let skin = loaded.skin;
        let template = Arc::new(
            skin.templates
                .get("test.tpl/widget")
                .cloned()
                .expect("template is loaded under its canonical package id"),
        );
        let stage = Stage::new(
            Arc::new(Settings::default()),
            skin.clone(),
            crate::i18n::Locale::EnUs,
        );
        let media = stage.scene.media_scene;
        let lyrics = stage.scene.lyrics_scene;
        let display = stage.lyrics.display;
        let history = stage.history.rows;
        let input = SceneInput {
            stage,
            skin,
            template,
            params: Arc::new(BTreeMap::new()),
            urls: Arc::new(HashMap::new()),
            media,
            lyrics,
            display,
            history,
            size: signal([240.0, 100.0]),
            single_line: signal(false),
            is_vertical: signal(false),
            dialogue_source: crate::ui::dialogue::Source::Display,
            script_package: None,
            force_universal: true,
        };
        let id = DocumentId::new(91).unwrap();
        let mut doc = RuntimeDocument::new(id);
        doc.context_mut()
            .mount_view_root(id, move || render_scene(input.clone()))
            .unwrap();
        let mut session = RuntimeAgentSession::new(doc, 240, 100).unwrap();
        let pixels = session.screenshot_rgba().unwrap();
        assert!(
            pixels
                .1
                .as_chunks::<4>()
                .0
                .iter()
                .any(|pixel| pixel[0..3] == [0x12, 0x34, 0x56]),
            "compiled template part background must be painted"
        );
    }

    #[test]
    fn template_part_state_map_carries_visibility_and_focus_sources() {
        let skin = SkinRegistry::new(None, env!("CARGO_PKG_VERSION"))
            .load("nanatype.halo")
            .unwrap()
            .skin;
        let template = Arc::new(builtin_templates()[TEMPLATE_NOW_PLAYING].clone());
        let stage = Stage::new(
            Arc::new(Settings::default()),
            skin.clone(),
            crate::i18n::Locale::EnUs,
        );
        let input = SceneInput {
            stage,
            skin: stage.display.skin.get(),
            template,
            params: Arc::new(BTreeMap::new()),
            urls: Arc::new(HashMap::new()),
            media: stage.scene.media_scene,
            lyrics: stage.scene.lyrics_scene,
            display: stage.lyrics.display,
            history: stage.history.rows,
            size: signal([360.0, 180.0]),
            single_line: signal(false),
            is_vertical: signal(false),
            dialogue_source: crate::ui::dialogue::Source::Display,
            script_package: None,
            force_universal: false,
        };
        let ctx = RenderCtx {
            scene: input.stage.scene,
            chrome: input.stage.chrome,
            display: input.stage.display,
            plugins: input.stage.plugin,
            input: input.clone(),
            design_system: Arc::new(input.skin.effective_design_system().clone()),
            materials_enabled: false,
            item: None,
            key_suffix: None,
            slot_text: None,
            style_parents: Arc::new(Vec::new()),
            part_path: Arc::new(vec![NodeStep::Root]),
            part_ancestors: Arc::new(Vec::new()),
            template_parts: Arc::new(BTreeMap::new()),
            containers: Arc::new(Vec::new()),
            display_reveal: None,
            shader_admission: Arc::new(RuntimeShaderAdmission::unmanaged()),
        };
        let signals = TemplatePartSignals {
            size: signal(None::<[f32; 2]>),
            interactive: interactive_state(),
            focus_within: signal(false),
        };
        let env = StyleResolveEnv::default();
        let hidden = template_part_states(&ctx, &env, &signals, false);
        assert_eq!(hidden.get("visible").map(String::as_str), Some("false"));
        signals.focus_within.set(true);
        let focused = template_part_states(&ctx, &env, &signals, true);
        assert_eq!(focused.get("visible").map(String::as_str), Some("true"));
        assert_eq!(focused.get("focus").map(String::as_str), Some("true"));
        assert_eq!(
            focused.get("focus-visible").map(String::as_str),
            Some("true")
        );
        assert_eq!(
            focused.get("focus-within").map(String::as_str),
            Some("true")
        );
    }
}
