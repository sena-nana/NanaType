//! Declarative [`TemplateNode`] → NanaUI runtime renderer.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::sync::{Arc, Mutex};

use nana_ui::runtime::view::{
    AnyView, Computed, El, IntoView, Signal, StyledComponent, computed, dynamic, each, signal,
    untrack, watch_effect, when as when_view, widget,
};
use nana_ui::runtime::{
    AccessibilityRole, AccessibilityState, ComponentView, MutationQueue, NodeKind, NodeStyle,
    PaintContext, PaintPath, Painter, RichTextView, SizeChanged, StableNodeId, Stack, Text,
    UiMutation, UiWorld,
};
use nana_ui::runtime::scene_contract::TypeBehavior;
use nana_ui_core::{
    AlignSpec, BackgroundImage, BackgroundImageFit, BackgroundPosition, BackgroundRepeat,
    JustifySpec, LayoutStyle, LengthSpec, OverflowSpec, PointerEventsSpec, PositionSpec, RichText,
    WhiteSpaceSpec,
};
use nanatype_core::{DisplayView, HistoryRow};
use nanatype_model::{Document, ParamValue, Rgba8};
use nanatype_theme::{
    AxisAlign, BindingNamespace, Condition, DesignSystem, ImageFit, ImageSource, JustifyContent,
    KitPropValue, ListDirection, LogFeed, NodeLayout, PositionMode, ProgressVariant, SizeSpec,
    Skin, SurfaceRole, SurfaceSpec, TemplateFit, TemplateNode, TemplateSpec, TextPart, TextStyleSpec,
    ThemeColor, place, resolve_base_kit_component,
};

use super::super::rich::{Env, Look, MentionLook, RevealPlan, to_rich_with_palette};
use super::super::shader_effects;
use super::super::surface::{Surface, affine, apply_text_style, calc, len};
use super::super::dialogue::{DialogueScope, Source as DialogueSource};
use super::super::history::LogScope;
use super::super::{Stage, c, restyle};
use super::context::{
    BindingValue, LazyScene, ListItemOwned, LyricsSceneState, MediaSceneState,
    PartnerSceneState, SceneEvalCtx, eval_binding, eval_condition, eval_text_template,
};
use super::kit::{KitContext, KitProps, KitSlots, render_kit_component};
use super::live::{ChatSceneItem, ChatSceneState};

#[derive(Clone)]
pub struct SceneInput {
    pub stage: Stage,
    pub skin: Arc<Skin>,
    pub template: Arc<TemplateSpec>,
    pub params: Arc<BTreeMap<String, ParamValue>>,
    pub urls: Arc<HashMap<String, String>>,
    pub media: Signal<Arc<MediaSceneState>>,
    pub lyrics: Signal<Arc<LyricsSceneState>>,
    pub display: Signal<Arc<DisplayView>>,
    pub history: Signal<Arc<Vec<HistoryRow>>>,
    pub partner: Signal<Arc<PartnerSceneState>>,
    pub size: Signal<[f32; 2]>,
    pub single_line: Signal<bool>,
    pub is_vertical: Signal<bool>,
    /// What the template's `dialogue_*` parts show: the window's line, or a
    /// skin picker's sample.
    pub dialogue_source: DialogueSource,
    /// Owning package ID for `state.*` and `<NanaCanvas>` bindings (when scripted).
    pub script_package: Option<String>,
}

#[derive(Clone)]
struct RenderCtx {
    input: SceneInput,
    design_system: Arc<DesignSystem>,
    materials_enabled: bool,
    item: Option<Signal<Arc<ListItemOwned>>>,
    key_suffix: Option<String>,
    /// The enclosing `dialogue_frame`'s scope, for its parts.
    dialogue: Option<DialogueScope>,
    /// The enclosing `log_frame`'s scope, for its parts.
    log: Option<LogScope>,
    /// Text style of the Skin Kit component whose slot is being rendered,
    /// for body and caption text that does not set a colour of its own
    /// (text on a badge's own fill).
    slot_text: Option<Arc<TextStyleSpec>>,
}

fn surface_uses_dynamic_accent(spec: &SurfaceSpec) -> bool {
    spec.color == ThemeColor::DynamicCoverAccent
        || spec.border_color == ThemeColor::DynamicCoverAccent
        || spec.inner_border_color == Some(ThemeColor::DynamicCoverAccent)
        || spec.glow == Some(ThemeColor::DynamicCoverAccent)
}

fn text_style_uses_dynamic_accent(spec: &TextStyleSpec) -> bool {
    spec.color == ThemeColor::DynamicCoverAccent
}

fn slot_uses_dynamic_accent(slot: Option<&nanatype_theme::KitTextSlot>) -> bool {
    slot.and_then(|s| s.style.as_ref())
        .is_some_and(text_style_uses_dynamic_accent)
}

fn kit_style_uses_dynamic_accent(style: &nanatype_theme::KitComponentStyle) -> bool {
    surface_uses_dynamic_accent(&style.surface)
        || slot_uses_dynamic_accent(style.heading.as_ref())
        || slot_uses_dynamic_accent(style.body.as_ref())
        || slot_uses_dynamic_accent(style.meta.as_ref())
        || style.variants.values().any(|v| {
            v.color == Some(ThemeColor::DynamicCoverAccent)
                || v.border_color == Some(ThemeColor::DynamicCoverAccent)
                || v.glow == Some(ThemeColor::DynamicCoverAccent)
                || v.heading_color == Some(ThemeColor::DynamicCoverAccent)
                || v.body_color == Some(ThemeColor::DynamicCoverAccent)
                || v.meta_color == Some(ThemeColor::DynamicCoverAccent)
        })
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
            base: Stack::column(0.0)
                .hittable()
                .focusable()
                .with_layout(|l| {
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

fn binding_to_param_value(bv: &BindingValue) -> Option<ParamValue> {
    match bv {
        BindingValue::Bool(b) => Some(ParamValue::Bool(*b)),
        BindingValue::Number(n) if n.is_finite() => Some(ParamValue::Number(*n)),
        BindingValue::String(s) | BindingValue::ImageUrl(s) => Some(ParamValue::Text(s.clone())),
        _ => None,
    }
}

impl RenderCtx {
    fn eval_now<R>(&self, f: impl FnOnce(&SceneEvalCtx<'_>) -> R) -> R {
        let input = &self.input;
        let stage = input.stage;
        let media = || input.media.get();
        let lyrics = || input.lyrics.get();
        let display = || input.display.get();
        let history = || input.history.get();
        let partner = || input.partner.get();
        let overlay_size = || input.size.get();
        let is_single_line = || input.single_line.get();
        let is_vertical = || input.is_vertical.get();
        let chat = || stage.chat_scene.get();
        let clock = || stage.clock_scene.get();
        let item_sig = self.item;
        let lazy_item_loader = || item_sig.map(|sig| sig.get());
        let pkg_id = input.script_package.as_deref();
        let state_lookup = |key: &str| -> BindingValue {
            pkg_id.map_or(BindingValue::None, |pkg| {
                stage.plugin_state_signal(pkg, key).get()
            })
        };

        let eval_ctx = SceneEvalCtx {
            media: LazyScene::new(&media),
            lyrics: LazyScene::new(&lyrics),
            display: LazyScene::new(&display),
            history: LazyScene::new(&history),
            partner: LazyScene::new(&partner),
            overlay_size: LazyScene::new(&overlay_size),
            is_single_line: LazyScene::new(&is_single_line),
            is_vertical: LazyScene::new(&is_vertical),
            params: &input.params,
            urls: &input.urls,
            chat: LazyScene::new(&chat),
            clock: LazyScene::new(&clock),
            item: None,
            lazy_item: self.item.is_some().then(|| LazyScene::new(&lazy_item_loader)),
            state_lookup: Some(&state_lookup),
        };
        f(&eval_ctx)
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
            .map(|(i, s)| {
                let row = super::context::song_row(s, i + 1);
                (format!("s{}", s.seq), ListItemOwned::Generic(row))
            })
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
                (format!("t{i}"), ListItemOwned::Generic(super::context::todo_row(t, i)))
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

pub fn select_responsive_root<'a>(
    template: &'a TemplateSpec,
    size: [f32; 2],
    single_line: bool,
) -> &'a TemplateNode {
    let Some(resp) = &template.responsive else {
        return &template.root;
    };
    if single_line
        && let Some(node) = &resp.single_line
    {
        return node;
    }
    let portrait = size[0] > 0.0 && size[1] > size[0];
    let mut selected = if portrait {
        resp.portrait.as_ref().unwrap_or(&template.root)
    } else {
        &template.root
    };
    for rule in &resp.rules {
        if size[0] <= rule.max_width
            && size[1] <= rule.max_height
            && rule.portrait.is_none_or(|p| p == portrait)
        {
            selected = &rule.root;
        }
    }
    selected
}

/// Render a declarative [`TemplateSpec`] into a reactive NanaUI view tree.
pub fn render_scene(mut input: SceneInput) -> AnyView {
    // Fields bound to `{ param = … }` take this overlay's values.
    input.template = input.template.with_params(&input.params);
    let compat = super::compat::check_skin_template(&input.skin, &input.template);
    if !compat.compatible {
        nanatype_diag::report!(
            crate::diag::SKIN_TEMPLATE_INCOMPATIBLE;
            "skin={} template={} reasons={}",
            input.skin.meta.id,
            input.template.name.values().next().map(String::as_str).unwrap_or(""),
            compat.reasons.join("; ")
        );
    }
    let ds = Arc::new(input.skin.effective_design_system().clone());
    let materials_enabled = super::super::materials::enabled(input.stage);
    let overscan = input.template.overscan;
    let tmpl_for_key = input.template.clone();
    let size_sig = input.size;
    let single_sig = input.single_line;

    let outer = widget(
        Stack::fill_column(0.0).with_layout(move |l| {
            l.padding_top = Some(LengthSpec::Px(overscan));
            l.padding_right = Some(LengthSpec::Px(overscan));
            l.padding_bottom = Some(LengthSpec::Px(overscan));
            l.padding_left = Some(LengthSpec::Px(overscan));
            l.position = PositionSpec::Relative;
            l.overflow_x = OverflowSpec::Visible;
            l.overflow_y = OverflowSpec::Visible;
        }),
    );

    let fit = input.template.fit;
    let design_size = [
        input.template.default_size[0].max(1.0),
        input.template.default_size[1].max(1.0),
    ];
    let content = dynamic(
                move || {
                    let s = size_sig.get();
                    let sl = single_sig.get();
                    let ptr = select_responsive_root(&tmpl_for_key, s, sl) as *const TemplateNode
                        as usize;
                    (ptr, sl)
                },
                move |_| {
                    let s = untrack(|| size_sig.get());
                    let sl = untrack(|| single_sig.get());
                    let root = select_responsive_root(&input.template, s, sl);
                    let ctx = RenderCtx {
                        input: input.clone(),
                        design_system: ds.clone(),
                        materials_enabled,
                        item: None,
                        key_suffix: None,
                        dialogue: None,
                        log: None,
                        slot_text: None,
                    };
                    render_node(root, &ctx)
                },
            )
            .into_any();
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
    if let Some([left, top, right, bottom]) = nl.padding {
        l.padding_left = Some(LengthSpec::Px(left));
        l.padding_top = Some(LengthSpec::Px(top));
        l.padding_right = Some(LengthSpec::Px(right));
        l.padding_bottom = Some(LengthSpec::Px(bottom));
    }
    if let Some([left, top, right, bottom]) = nl.margin {
        l.margin_left = Some(LengthSpec::Px(left));
        l.margin_top = Some(LengthSpec::Px(top));
        l.margin_right = Some(LengthSpec::Px(right));
        l.margin_bottom = Some(LengthSpec::Px(bottom));
    }
    if nl.position == PositionMode::Absolute {
        l.position = PositionSpec::Absolute;
        if let Some([t, r, b, left]) = nl.inset {
            l.offset_top = Some(LengthSpec::Px(t));
            l.offset_right = Some(LengthSpec::Px(r));
            l.offset_bottom = Some(LengthSpec::Px(b));
            l.offset_left = Some(LengthSpec::Px(left));
        } else if let Some(anchor) = nl.anchor {
            use nanatype_theme::Anchor;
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

/// Marquees mounted now; while any is, custom overlays draw every frame.
static MARQUEES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// A marquee is on screen and may be moving.
pub fn marquees_live() -> bool {
    MARQUEES.load(std::sync::atomic::Ordering::Relaxed) > 0
}

struct MarqueeGuard;

impl MarqueeGuard {
    fn new() -> Self {
        MARQUEES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        Self
    }
}

impl Drop for MarqueeGuard {
    fn drop(&mut self) {
        MARQUEES.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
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
    let now = ctx.input.stage.now;
    let reduced = ctx.input.stage.reduced_motion;
    // Children side by side, as one copy of the line.
    let copy = |ctx: &RenderCtx| -> AnyView {
        let views: Vec<AnyView> = children.iter().map(|c| render_node(c, ctx)).collect();
        widget(
            Stack::row(0.0)
                .align(nana_ui_core::AlignSpec::Center)
                .with_layout(max_content),
        )
        .children(views)
        .into_any()
    };
    let moving = move || {
        speed > 0.0 && content_w.get() > view_w.get() + 0.5 && !reduced.get()
    };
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
    let guard = Arc::new(MarqueeGuard::new());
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
        s.layout_mut().transforms.transform =
            (dx != 0.0).then(|| affine(dx, 0.0, 0.0, 1.0));
    })
    .children((first, second));
    let mut el = widget(Stack::row(0.0).align(nana_ui_core::AlignSpec::Center).with_layout(
        move |l| {
            l.width = Some(LengthSpec::Fill);
            l.min_width = Some(LengthSpec::Px(0.0));
            l.position = PositionSpec::Relative;
            l.overflow_x = OverflowSpec::Hidden;
            l.overflow_y = OverflowSpec::Hidden;
            apply_node_layout(l, &nl);
        },
    ))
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
    match node {
        TemplateNode::Box {
            id,
            when,
            layout,
            surface: role,
            tail,
            child,
            children,
        } => {
            let nl = layout.clone();
            let role = role.clone();
            let tail = tail.clone();
            let ds = ctx.design_system.clone();
            let skin = ctx.input.skin.clone();
            let urls = ctx.input.urls.clone();
            let materials_enabled = ctx.materials_enabled;
            let media_sig = ctx.input.media;
            let role_for_surface = role.clone();

            let surface_spec_opt = ds.resolve_surface(&role).cloned();
            let needs_accent = surface_spec_opt
                .as_ref()
                .is_some_and(surface_uses_dynamic_accent);
            let build_surface = move |accent: Option<Rgba8>| -> Surface {
                let mut surf = match ds.resolve_surface(&role_for_surface) {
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
                if surf.tail.is_none() {
                    surf.tail = tail.clone();
                }
                surf
            };

            let init_accent = if needs_accent {
                untrack(|| media_sig.with(|m| m.cover_accent))
            } else {
                None
            };
            let init_surface = build_surface(init_accent);
            let mut stack = init_surface.stack(Stack::column(0.0)).with_layout(|l| {
                l.min_width = Some(LengthSpec::Px(0.0));
                l.min_height = Some(LengthSpec::Px(0.0));
                l.position = PositionSpec::Relative;
                apply_node_layout(l, &nl);
            });
            if let Some(surface_spec) = &surface_spec_opt
                && nl.padding.is_none()
            {
                let [left, top, right, bottom] = surface_spec.padding;
                stack = stack.with_layout(move |l| {
                    l.padding_left = Some(LengthSpec::Px(left));
                    l.padding_top = Some(LengthSpec::Px(top));
                    l.padding_right = Some(LengthSpec::Px(right));
                    l.padding_bottom = Some(LengthSpec::Px(bottom));
                });
            }

            let mut el = widget(stack);
            if let Some(key) = ctx.scoped_key(id.as_ref()) {
                el = el.key(key);
            }
            if needs_accent {
                el = el.bind(move |s: &mut Stack| {
                    let accent = media_sig.with(|m| m.cover_accent);
                    let surf = build_surface(accent);
                    restyle(s, |l| {
                        surf.apply(l);
                        apply_node_layout(l, &nl);
                    });
                });
            }
            el = attach_when(el, when.as_ref(), ctx);

            if let Some(c_node) = child {
                el.children(render_node(c_node, ctx)).into_any()
            } else {
                let views: Vec<AnyView> = children.iter().map(|c| render_node(c, ctx)).collect();
                el.children(views).into_any()
            }
        }
        TemplateNode::Row {
            id,
            when,
            layout,
            gap,
            align,
            justify,
            wrap,
            children,
        } => {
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
            let views: Vec<AnyView> = children.iter().map(|c| render_node(c, ctx)).collect();
            el.children(views).into_any()
        }
        TemplateNode::Column {
            id,
            when,
            layout,
            gap,
            align,
            justify,
            children,
        } => {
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
            let views: Vec<AnyView> = children.iter().map(|c| render_node(c, ctx)).collect();
            el.children(views).into_any()
        }
        TemplateNode::Marquee {
            id,
            when,
            layout,
            speed,
            gap,
            reverse,
            children,
        } => render_marquee(ctx, id.as_ref(), when.as_ref(), layout, *speed, *gap, *reverse, children),
        TemplateNode::Overlay {
            id,
            when,
            layout,
            children,
        } => {
            let nl = layout.clone();
            let stack = Stack::column(0.0).with_layout(|l| {
                l.position = PositionSpec::Relative;
                l.min_width = Some(LengthSpec::Px(0.0));
                l.min_height = Some(LengthSpec::Px(0.0));
                apply_node_layout(l, &nl);
            });
            let mut el = widget(stack);
            if let Some(key) = ctx.scoped_key(id.as_ref()) {
                el = el.key(key);
            }
            el = attach_when(el, when.as_ref(), ctx);
            let views: Vec<AnyView> = children.iter().map(|c| render_node(c, ctx)).collect();
            el.children(views).into_any()
        }
        TemplateNode::Text {
            id,
            when,
            layout,
            text,
            role,
            color,
            size,
            align,
            max_lines,
            ellipsis,
        } => {
            let nl = layout.clone();
            let inherit = color.is_none()
                && matches!(
                    role,
                    nanatype_theme::TextRole::Body
                        | nanatype_theme::TextRole::Caption
                        | nanatype_theme::TextRole::Meta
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
            let color_override = *color;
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
        TemplateNode::RichText {
            id,
            when,
            layout,
            bind,
            role,
            reveal_mode,
            vertical_capable,
            max_lines,
        } => {
            use nanatype_theme::RevealBindingMode;

            let nl = layout.clone();
            let style_spec = ctx
                .design_system
                .resolve_text_style(role)
                .cloned()
                .unwrap_or_default();
            let ds = ctx.design_system.clone();
            let skin = ctx.input.skin.clone();
            let urls = ctx.input.urls.clone();
            let locale = ctx.input.stage.locale;
            let bind_path = bind.clone();
            let reveal_mode = *reveal_mode;
            let vertical_capable = *vertical_capable;
            let max_lines = *max_lines;
            let ctx_base = ctx.clone();

            let inner_nl = if when.is_some() && nl.position == PositionMode::Absolute {
                NodeLayout {
                    width: Some(SizeSpec::Fill),
                    height: Some(SizeSpec::Fill),
                    ..NodeLayout::default()
                }
            } else {
                nl.clone()
            };
            let wrapper_nl = nl;
            let build_style = {
                let style_spec = style_spec.clone();
                let ds = ds.clone();
                let skin = skin.clone();
                Arc::new(move |accent: Option<Rgba8>, vertical: bool| {
                    let mut st = NodeStyle::default();
                    let l = Arc::make_mut(&mut st.layout);
                    l.min_width = Some(LengthSpec::Px(0.0));
                    apply_text_style(l, &skin, &ds, &style_spec, accent, None, None, None);
                    apply_node_layout(l, &inner_nl);
                    if vertical_capable {
                        l.writing_mode = Some(if vertical {
                            nana_ui_core::WritingModeSpec::VerticalRl
                        } else {
                            nana_ui_core::WritingModeSpec::HorizontalTb
                        });
                        l.text_ext.text_orientation =
                            Some(nana_ui_core::TextOrientationSpec::Mixed);
                    }
                    if let Some(ml) = max_lines {
                        l.text_ext.line_clamp = Some(u16::from(ml));
                        l.overflow_y = OverflowSpec::Hidden;
                    }
                    st
                })
            };

            let build_look = {
                let skin = ctx.input.skin.clone();
                let ds = ctx.design_system.clone();
                let style_spec = style_spec.clone();
                Arc::new(move |accent: Option<Rgba8>| {
                    let resolved_col =
                        ds.resolve_color_with_dynamic(style_spec.color, accent, Some(&skin));
                    Look {
                        size: style_spec.size,
                        color: resolved_col,
                        weight: skin.fonts.role(style_spec.font).weight,
                        line_height: style_spec.line_height,
                        sticker_scale: 1.0,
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
                let build_style = build_style.clone();
                let build_look = build_look.clone();
                let urls = urls.clone();
                let bind_path = bind_path.clone();
                el = el.bind(move |v: &mut RichTextView| {
                    let (doc, accent, vertical) = ctx_base.eval_now(|eval_ctx| {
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
                    let look = build_look(accent);
                    let env = Env {
                        look: &look,
                        urls: &urls,
                        editor: false,
                        locale: locale.get(),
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
                dynamic(
                    move || {
                        let display = ctx_key.input.display.get();
                        let reduced = ctx_key.input.stage.reduced_motion.get();
                        let accent = needs_accent
                            .then(|| ctx_key.input.media.with(|m| m.cover_accent))
                            .flatten();
                        let vertical = vertical_capable && ctx_key.input.is_vertical.get();
                        let lyric_text = is_lyrics_bind
                            .then(|| ctx_key.input.lyrics.with(|l| l.current.clone()));
                        let segment_key = display.reveal.segment.as_ref().map(|s| {
                            (s.origin_ms, s.start, s.reveal_ms.len())
                        });
                        (
                            display.line,
                            display.revision,
                            display.reveal.shown,
                            segment_key,
                            reduced,
                            accent,
                            vertical,
                            lyric_text,
                        )
                    },
                    move |&(_, _, _, _, reduced, accent, vertical, _)| {
                        let (doc, reveal_val, entrance) = untrack(|| {
                            ctx_build.eval_now(|eval_ctx| {
                                let doc = match eval_binding(&bind_path, eval_ctx) {
                                    BindingValue::RichDoc(d) => d,
                                    other => Arc::new(Document::plain(&other.as_text())),
                                };
                                let doc_units = doc.units().len() as u32;
                                let display = eval_ctx.display.get();
                                let reveal_val = if is_dialogue_bind
                                    || (!display.empty
                                        && display.doc.units().len() as u32 == doc_units)
                                {
                                    display.reveal.clone()
                                } else {
                                    nanatype_core::Reveal::full(doc_units)
                                };
                                (doc, reveal_val, display.entrance)
                            })
                        });
                        let look = build_look(accent);
                        let urls_now = untrack(|| urls.clone());
                        let env = Env {
                            look: &look,
                            urls: &urls_now,
                            editor: false,
                            locale: locale.get_untracked(),
                        };
                        let (rich, palette) = to_rich_with_palette(&doc, &env);
                        let plan = RevealPlan::new(&rich, &reveal_val, entrance);
                        let schedule = (!reduced || super::super::dialogue::has_effects(&doc)).then(
                            || plan.schedule(std::time::Duration::ZERO, crate::clock::frame_ms(), reduced),
                        );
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
                        let ctx_bind = ctx_build.clone();
                        let bind_path = bind_path.clone();
                        let build_style = build_style.clone();
                        let build_look = build_look.clone();
                        let urls_bind = urls.clone();
                        el.bind(move |v: &mut RichTextView| {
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
                            let look = build_look(accent);
                            let env = Env {
                                look: &look,
                                urls: &urls_bind,
                                editor: false,
                                locale: locale.get(),
                            };
                            let (rich, _) = to_rich_with_palette(&doc, &env);
                            if v.value != rich {
                                v.value = rich;
                            }
                            let next_st = build_style(accent, vertical);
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
        TemplateNode::Image {
            id,
            when,
            layout,
            source,
            fit,
            radius,
            fallback,
            blur: _,
            tint,
        } => {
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
                        ImageSource::Asset(path) => {
                            eval_ctx.urls.get(&format!("skin:{path}")).cloned()
                        }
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
                        let col = ds.resolve_color_with_dynamic(tc, accent, Some(&skin));
                        l.paint_colors.background = Some(nana_ui_core::PaintColor::srgb(c(col)));
                    }
                });
            });
            attach_when(el, when.as_ref(), ctx).into_any()
        }
        TemplateNode::Progress {
            id,
            when,
            layout,
            value,
            max,
            max_bind,
            variant,
            track_surface,
            fill_surface,
            thickness,
        } => {
            let nl = layout.clone();
            let value_path = value.clone();
            let static_max = (*max).max(1e-5);
            let max_path = max_bind.clone();
            // Share of the bar to fill: value over the bound maximum, or the
            // static `max` while that binding reads as nothing.
            let frac_of = move |ec: &SceneEvalCtx<'_>| -> f32 {
                let max_val = max_path
                    .as_ref()
                    .and_then(|p| eval_binding(p, ec).as_number())
                    .filter(|m| m.is_finite() && *m > 0.0)
                    .map_or(static_max, |m| m as f32);
                (eval_binding(&value_path, ec).as_number().unwrap_or(0.0) as f32 / max_val)
                    .clamp(0.0, 1.0)
            };
            let thickness = *thickness;
            let ds = ctx.design_system.clone();
            let skin = ctx.input.skin.clone();
            let urls = ctx.input.urls.clone();
            let materials_enabled = ctx.materials_enabled;
            let track_role = track_surface.clone();
            let fill_role = fill_surface.clone();
            let ctx_bind = ctx.clone();

            match variant {
                ProgressVariant::Bar => {
                    let track_spec = ds.resolve_surface(&track_role).cloned().unwrap_or_default();
                    let fill_spec = ds.resolve_surface(&fill_role).cloned().unwrap_or_default();
                    let needs_accent = surface_uses_dynamic_accent(&track_spec)
                        || surface_uses_dynamic_accent(&fill_spec);
                    let init_accent = if needs_accent {
                        untrack(|| ctx.input.media.with(|m| m.cover_accent))
                    } else {
                        None
                    };
                    let init_track_surf = Surface::from_design_surface(
                        &skin,
                        &ds,
                        &track_spec,
                        init_accent,
                        None,
                        materials_enabled,
                    );
                    let init_fill_surf = Surface::from_design_surface(
                        &skin,
                        &ds,
                        &fill_spec,
                        init_accent,
                        None,
                        materials_enabled,
                    );

                    let ds_fill = ds.clone();
                    let skin_fill = skin.clone();
                    let fill_needs_accent = surface_uses_dynamic_accent(&fill_spec);
                    let fill_el = widget(init_fill_surf.stack(Stack::column(0.0)).with_layout(
                        move |l| {
                            l.height = Some(LengthSpec::Fill);
                            l.width = Some(LengthSpec::Percent(0.0));
                        },
                    ))
                    .bind(move |s: &mut Stack| {
                        let frac = ctx_bind.eval_now(&frac_of);
                        let accent = if fill_needs_accent {
                            ctx_bind.input.media.with(|m| m.cover_accent)
                        } else {
                            None
                        };
                        let surf = Surface::from_design_surface(
                            &skin_fill,
                            &ds_fill,
                            &fill_spec,
                            accent,
                            None,
                            materials_enabled,
                        );
                        restyle(s, |l| {
                            surf.apply(l);
                            l.width = Some(LengthSpec::Percent(frac * 100.0));
                            l.height = Some(LengthSpec::Fill);
                        });
                    });

                    let track_stack =
                        init_track_surf.stack(Stack::row(0.0)).with_layout(move |l| {
                            l.width = Some(LengthSpec::Fill);
                            l.height = Some(LengthSpec::Px(thickness));
                            l.overflow_x = OverflowSpec::Hidden;
                            l.overflow_y = OverflowSpec::Hidden;
                            apply_node_layout(l, &nl);
                        });
                    let mut el = widget(track_stack);
                    if let Some(key) = ctx.scoped_key(id.as_ref()) {
                        el = el.key(key);
                    }
                    el = attach_when(el, when.as_ref(), ctx);
                    el.children(fill_el).into_any()
                }
                ProgressVariant::Ring => {
                    let track_col_ref = ds
                        .resolve_surface(&track_role)
                        .map_or(ThemeColor::SurfaceSubtle, |s| s.color);
                    let fill_col_ref = ds
                        .resolve_surface(&fill_role)
                        .map_or(ThemeColor::Legacy(nanatype_theme::ColorRole::Accent), |s| {
                            s.color
                        });
                    let needs_accent = track_col_ref == ThemeColor::DynamicCoverAccent
                        || fill_col_ref == ThemeColor::DynamicCoverAccent;
                    let mut el = widget(
                        Stack::column(0.0)
                            .width(LengthSpec::Px(32.0))
                            .height(LengthSpec::Px(32.0))
                            .with_layout(|l| apply_node_layout(l, &nl)),
                    );
                    if let Some(key) = ctx.scoped_key(id.as_ref()) {
                        el = el.key(key);
                    }
                    let ds_ring = ds.clone();
                    let skin_ring = skin.clone();
                    el = el.bind(move |s: &mut Stack| {
                        let frac = ctx_bind.eval_now(&frac_of);
                        let accent = if needs_accent {
                            ctx_bind.input.media.with(|m| m.cover_accent)
                        } else {
                            None
                        };
                        let track_rgba = ds_ring.resolve_color_with_dynamic(
                            track_col_ref,
                            accent,
                            Some(&skin_ring),
                        );
                        let fill_rgba = ds_ring.resolve_color_with_dynamic(
                            fill_col_ref,
                            accent,
                            Some(&skin_ring),
                        );
                        *s = s.clone().painter(RingPainter {
                            progress: frac,
                            thickness,
                            track: c(track_rgba),
                            fill: c(fill_rgba),
                        });
                    });
                    let _ = urls;
                    attach_when(el, when.as_ref(), ctx).into_any()
                }
            }
        }
        TemplateNode::Badge {
            id,
            when,
            layout,
            text,
            surface: role,
            text_role,
        } => {
            let nl = layout.clone();
            let role = role.clone();
            let ds = ctx.design_system.clone();
            let skin = ctx.input.skin.clone();
            let urls = ctx.input.urls.clone();
            let materials_enabled = ctx.materials_enabled;
            let text_style = ds.resolve_text_style(text_role).cloned().unwrap_or_default();
            let init_accent = untrack(|| ctx.input.media.with(|m| m.cover_accent));
            let pill_spec = ds.resolve_surface(&role).cloned().unwrap_or_default();
            let init_surf = Surface::from_design_surface(
                &skin,
                &ds,
                &pill_spec,
                init_accent,
                pill_spec
                    .frame
                    .as_ref()
                    .and_then(|f| urls.get(&format!("skin:{}", f.image)).cloned()),
                materials_enabled,
            );

            let mut st = NodeStyle::default();
            {
                let l = Arc::make_mut(&mut st.layout);
                apply_text_style(l, &skin, &ds, &text_style, init_accent, None, None, None);
            }
            let tmpl = text.clone();
            let ctx_bind = ctx.clone();
            let label = widget(Text::new("").style(st)).bind(move |t: &mut Text| {
                let val = ctx_bind.eval_now(|eval_ctx| eval_text_template(&tmpl, eval_ctx));
                if t.value != val {
                    t.value = val;
                }
            });

            let [pad_l, pad_t, pad_r, pad_b] = pill_spec.padding;
            let pill_stack = init_surf.stack(Stack::row(0.0)).with_layout(move |l| {
                l.padding_left = Some(LengthSpec::Px(pad_l));
                l.padding_top = Some(LengthSpec::Px(pad_t));
                l.padding_right = Some(LengthSpec::Px(pad_r));
                l.padding_bottom = Some(LengthSpec::Px(pad_b));
                l.align_items = AlignSpec::Center;
                apply_node_layout(l, &nl);
            });
            let mut el = widget(pill_stack);
            if let Some(key) = ctx.scoped_key(id.as_ref()) {
                el = el.key(key);
            }
            el = attach_when(el, when.as_ref(), ctx);
            el.children(label).into_any()
        }
        TemplateNode::Divider {
            id,
            when,
            layout,
            color,
            thickness,
            vertical,
        } => {
            let nl = layout.clone();
            let col = *color;
            let thickness = *thickness;
            let vertical = *vertical;
            let ds = ctx.design_system.clone();
            let skin = ctx.input.skin.clone();
            let media_sig = ctx.input.media;

            let needs_accent = col == ThemeColor::DynamicCoverAccent;
            let static_rgba = (!needs_accent).then(|| ds.resolve_color_with_dynamic(col, None, Some(&skin)));

            let stack = Stack::column(0.0).with_layout(move |l| {
                if vertical {
                    l.width = Some(LengthSpec::Px(thickness));
                    l.height = Some(LengthSpec::Fill);
                } else {
                    l.width = Some(LengthSpec::Fill);
                    l.height = Some(LengthSpec::Px(thickness));
                }
                if let Some(rgba) = static_rgba {
                    l.paint_colors.background = Some(nana_ui_core::PaintColor::srgb(c(rgba)));
                }
                apply_node_layout(l, &nl);
            });
            let mut el = widget(stack);
            if let Some(key) = ctx.scoped_key(id.as_ref()) {
                el = el.key(key);
            }
            if needs_accent {
                el = el.bind(move |s: &mut Stack| {
                    let accent = media_sig.with(|m| m.cover_accent);
                    let rgba = ds.resolve_color_with_dynamic(col, accent, Some(&skin));
                    restyle(s, |l| {
                        l.paint_colors.background = Some(nana_ui_core::PaintColor::srgb(c(rgba)));
                    });
                });
            }
            attach_when(el, when.as_ref(), ctx).into_any()
        }
        TemplateNode::Decor {
            id,
            when,
            layout,
            spec,
        } => {
            let nl = layout.clone();
            let image_url = spec
                .image
                .as_deref()
                .and_then(|p| ctx.input.urls.get(&format!("skin:{p}")).cloned());
            let surf =
                Surface::decor_image(&ctx.input.skin, spec, image_url).materials(ctx.materials_enabled);
            let placement = place(spec.anchor, spec.offset, spec.size);
            let [width, height] = spec.size.map(len);
            let inset = spec.inset;
            let opacity = spec.opacity;
            let stack = surf.stack(Stack::row(0.0)).with_layout(move |l| {
                l.position = PositionSpec::Absolute;
                l.pointer_events = Some(PointerEventsSpec::None);
                match inset {
                    Some([t, r, b, left]) => {
                        l.offset_top = Some(LengthSpec::Px(t));
                        l.offset_right = Some(LengthSpec::Px(r));
                        l.offset_bottom = Some(LengthSpec::Px(b));
                        l.offset_left = Some(LengthSpec::Px(left));
                    }
                    None => {
                        l.offset_left = Some(calc(placement.left.percent, placement.left.px));
                        l.offset_top = Some(calc(placement.top.percent, placement.top.px));
                        l.width = Some(width);
                        l.height = Some(height);
                    }
                }
                l.opacity = Some(opacity);
                apply_node_layout(l, &nl);
            });
            let mut el = widget(stack);
            if let Some(key) = ctx.scoped_key(id.as_ref()) {
                el = el.key(key);
            }
            let inner = (!spec.text.is_empty()).then(|| {
                let mut st = NodeStyle::default();
                let l = Arc::make_mut(&mut st.layout);
                l.font_size = Some(spec.text_size);
                l.paint_colors.color = Some(nana_ui_core::PaintColor::srgb(c(
                    ctx.input.skin.color(spec.text_color),
                )));
                widget(Text::new(spec.text.clone()).style(st)).into_any()
            });
            el = attach_when(el, when.as_ref(), ctx);
            if let Some(text_view) = inner {
                el.children(text_view).into_any()
            } else {
                el.into_any()
            }
        }
        TemplateNode::Shader {
            id,
            when,
            layout,
            effect,
            dynamic_textures,
            active,
        } => {
            let nl = layout.clone();
            let effect = effect.clone();
            let dyn_slots = dynamic_textures.clone();
            let active_list = active.clone();
            let ctx_dyn = ctx.clone();

            let dyn_keys: Vec<nanatype_theme::BindingPath> =
                dyn_slots.iter().map(|dt| dt.bind.clone()).collect();
            let key_fn = move || {
                ctx_dyn.eval_now(|eval_ctx| {
                    let bound_urls: Vec<Option<String>> = dyn_keys
                        .iter()
                        .map(|bp| match eval_binding(bp, eval_ctx) {
                            BindingValue::ImageUrl(u) if !u.is_empty() => Some(u),
                            _ => None,
                        })
                        .collect();
                    let media = eval_ctx.media.get();
                    (
                        media.cover_hash.clone(),
                        media.cover_accent,
                        bound_urls,
                    )
                })
            };
            let ctx_build = ctx.clone();
            let view = dynamic(key_fn, move |_| {
                let (media, textures) = untrack(|| {
                    ctx_build.eval_now(|eval_ctx| {
                        let mut textures: [Option<Arc<nanatype_theme::ShaderTexture>>; 2] =
                            [None, None];
                        for dt in &dyn_slots {
                            if dt.slot >= 2 {
                                continue;
                            }
                            let idx = usize::from(dt.slot);
                            if dt.bind.as_str() == "media.cover" {
                                textures[idx] = eval_ctx.media.get().cover_texture.clone();
                            } else if let BindingValue::ImageUrl(url) =
                                eval_binding(&dt.bind, eval_ctx)
                                && let Some(path) = crate::assets::file_path(&url)
                                && let Ok(bytes) = std::fs::read(&path)
                            {
                                textures[idx] =
                                    crate::media::decode_cover_shader_texture(&bytes, 256);
                            }
                        }
                        (eval_ctx.media.get().clone(), textures)
                    })
                });
                let surf = ctx_build
                    .design_system
                    .resolve_surface(&SurfaceRole::Primary)
                    .map(|spec| {
                        Surface::from_design_surface(
                            &ctx_build.input.skin,
                            &ctx_build.design_system,
                            spec,
                            media.cover_accent,
                            None,
                            ctx_build.materials_enabled,
                        )
                    })
                    .unwrap_or_default();
                shader_effects::scene_shader_view(
                    ctx_build.input.stage,
                    &ctx_build.input.skin,
                    &effect.shader,
                    surf,
                    effect.target,
                    textures,
                    &active_list,
                )
            });

            let mut el = widget(Stack::column(0.0).with_layout(move |l| {
                l.position = PositionSpec::Absolute;
                l.offset_top = Some(LengthSpec::Px(0.0));
                l.offset_left = Some(LengthSpec::Px(0.0));
                l.offset_right = Some(LengthSpec::Px(0.0));
                l.offset_bottom = Some(LengthSpec::Px(0.0));
                l.pointer_events = Some(PointerEventsSpec::None);
                apply_node_layout(l, &nl);
            }));
            if let Some(key) = ctx.scoped_key(id.as_ref()) {
                el = el.key(key);
            }
            el = attach_when(el, when.as_ref(), ctx);
            el.children(view).into_any()
        }
        TemplateNode::List {
            id,
            when,
            layout,
            bind,
            gap,
            direction,
            reverse,
            max_items,
            key_expr,
            item,
            empty,
        } => {
            let nl = layout.clone();
            let gap = *gap;
            let row = *direction == ListDirection::Row;
            let reverse = *reverse;
            let max_items = max_items.map(usize::from).unwrap_or(64);
            let key_field = key_expr
                .as_ref()
                .map(|b| b.as_str().strip_prefix("item.").unwrap_or(b.as_str()).to_owned());
            let item_tmpl = (**item).clone();
            let empty_tmpl = empty.as_deref().cloned();
            let bind_ns = bind.namespace();
            let bind_path = bind.as_str().to_owned();
            let ctx_list = ctx.clone();

            let rows_computed: Option<Computed<Arc<Vec<(String, ListItemOwned)>>>> = match bind_ns {
                BindingNamespace::Lyrics => {
                    let ctx_src = ctx_list.clone();
                    Some(computed(move || {
                        let mut slice: Vec<(String, ListItemOwned)> = ctx_src.input.lyrics.with(|l| {
                            l.lines
                                .iter()
                                .take(max_items)
                                .map(|li| (format!("l{}", li.index), ListItemOwned::Lyric(li.clone())))
                                .collect()
                        });
                        if reverse {
                            slice.reverse();
                        }
                        Arc::new(slice)
                    }))
                }
                BindingNamespace::History => {
                    let ctx_src = ctx_list.clone();
                    Some(computed(move || {
                        let mut slice: Vec<(String, ListItemOwned)> = ctx_src.input.history.with(|rows| {
                            let start = rows.len().saturating_sub(max_items);
                            rows[start..]
                                .iter()
                                .map(|hr| (format!("h{}", hr.key), ListItemOwned::History(hr.clone())))
                                .collect()
                        });
                        if reverse {
                            slice.reverse();
                        }
                        Arc::new(slice)
                    }))
                }
                BindingNamespace::State => {
                    let ctx_src = ctx_list.clone();
                    let path = bind_path.clone();
                    let key_field = key_field.clone();
                    Some(computed(move || {
                        let key = path.as_str().strip_prefix("state.").unwrap_or("");
                        let rows = match ctx_src.input.script_package.as_deref() {
                            Some(pkg) => {
                                match ctx_src.input.stage.plugin_state_signal(pkg, key).get() {
                                    BindingValue::List(items) => items.as_ref().clone(),
                                    _ => Vec::new(),
                                }
                            }
                            None => Vec::new(),
                        };
                        let mut used = HashSet::new();
                        let mut slice: Vec<(String, ListItemOwned)> = rows
                            .into_iter()
                            .take(max_items)
                            .enumerate()
                            .map(|(idx, map)| {
                                let k = key_field
                                    .as_deref()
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
                    }))
                }
                BindingNamespace::Plugin => None,
                BindingNamespace::Chat | BindingNamespace::Stream => {
                    let ctx_src = ctx_list.clone();
                    let path = bind_path.clone();
                    Some(computed(move || {
                        let all_rows = ctx_src
                            .input
                            .stage
                            .chat_scene
                            .with(|c| chat_list_rows(c, &path));
                        let mut slice: Vec<(String, ListItemOwned)> =
                            all_rows.into_iter().take(max_items).collect();
                        if reverse {
                            slice.reverse();
                        }
                        Arc::new(slice)
                    }))
                }
                _ => None,
            };

            let list_view = if let Some(source_rows) = rows_computed {
                let item_signals: Arc<Mutex<HashMap<String, Signal<Arc<ListItemOwned>>>>> =
                    Arc::default();
                let signals_effect = item_signals.clone();
                watch_effect(move || {
                    source_rows.with(|rows| sync_list_item_signals(&signals_effect, rows));
                });
                let keys = computed(move || {
                    source_rows.with(|rows| rows.iter().map(|(k, _)| k.clone()).collect::<Vec<_>>())
                });
                let is_empty = computed(move || keys.with(Vec::is_empty));
                let ctx_row = ctx_list.clone();
                let signals_row = item_signals;
                let mut stack_el = widget(list_stack(row, gap));
                if empty_tmpl.is_some() {
                    stack_el = stack_el.visible(move || !is_empty.get());
                }
                let each_el = each(
                    keys,
                    |k: &String| k.clone(),
                    move |key: String| {
                        let Some(item_sig) =
                            list_item_signal_for(&signals_row, source_rows, &key)
                        else {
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
                        render_node(&item_tmpl, &item_ctx)
                    },
                )
                .container(stack_el);

                if let Some(empty_node) = empty_tmpl {
                    let ctx_empty = ctx_list.clone();
                    let empty_view = when_view(
                        move || is_empty.get(),
                        move || render_node(&empty_node, &ctx_empty),
                    );
                    widget(list_stack(row, 0.0))
                        .children((each_el.into_any(), empty_view.into_any()))
                        .into_any()
                } else {
                    each_el.into_any()
                }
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
        TemplateNode::Component {
            id,
            when,
            layout,
            plugin,
            component,
            props,
        } => {
            let nl = layout.clone();
            let pkg_lookup = plugin.clone();
            let pkg_owner = plugin.clone();
            let comp = component.clone();
            let comp_name = component.clone();
            let comp_props = props.clone();
            let ctx_comp = ctx.clone();
            let comp_view = dynamic(
                move || {
                    let ext = ctx_comp.input.stage.external_templates.get();
                    ext.get(&format!("{pkg_lookup}.{comp}"))
                        .or_else(|| ext.get(&comp))
                        .cloned()
                },
                move |tmpl| {
                    if let Some(tmpl) = tmpl {
                        let compat = super::compat::check_skin_template(&ctx_comp.input.skin, tmpl);
                        if !compat.compatible {
                            nanatype_diag::report!(
                                crate::diag::SKIN_TEMPLATE_INCOMPATIBLE;
                                "skin={} template={}.{} reasons={}",
                                ctx_comp.input.skin.meta.id,
                                pkg_owner,
                                comp_name,
                                compat.reasons.join("; ")
                            );
                        }
                        let mut merged_params = (*ctx_comp.input.params).clone();
                        for (k, p) in &tmpl.params {
                            if let Some(def) = &p.default {
                                merged_params.entry(k.clone()).or_insert_with(|| def.clone());
                            }
                        }
                        if !comp_props.is_empty() {
                            ctx_comp.eval_now(|eval_ctx| {
                                for (k, bind) in &comp_props {
                                    let bv = eval_binding(bind, eval_ctx);
                                    if let Some(pv) = binding_to_param_value(&bv) {
                                        merged_params.insert(k.clone(), pv);
                                    }
                                }
                            });
                        }
                        let mut next_input = ctx_comp.input.clone();
                        let patched = Arc::new(tmpl.clone()).with_params(&merged_params);
                        next_input.params = Arc::new(merged_params);
                        next_input.template = Arc::clone(&patched);
                        next_input.script_package = Some(pkg_owner.clone());
                        let sub = RenderCtx {
                            input: next_input,
                            design_system: ctx_comp.design_system.clone(),
                            materials_enabled: ctx_comp.materials_enabled,
                            dialogue: ctx_comp.dialogue.clone(),
                            log: ctx_comp.log.clone(),
                            slot_text: None,
                            item: ctx_comp.item,
                            key_suffix: ctx_comp.scoped_key(Some(&comp_name)),
                        };
                        render_node(&patched.root, &sub)
                    } else {
                        widget(Stack::column(0.0)).into_any()
                    }
                },
            );
            let mut el = widget(Stack::column(0.0).with_layout(move |l| {
                l.min_width = Some(LengthSpec::Px(0.0));
                apply_node_layout(l, &nl);
            }));
            if let Some(key) = ctx.scoped_key(id.as_ref()) {
                el = el.key(key);
            }
            el = attach_when(el, when.as_ref(), ctx);
            el.children(comp_view).into_any()
        }
        TemplateNode::KitComponent {
            id,
            when,
            layout,
            component,
            variant,
            density,
            props,
            slots,
            actions,
        } => {
            let id = id.clone();
            let layout = layout.clone();
            let component = *component;
            let variant = variant.clone();
            let density = *density;
            let props = props.clone();
            let props_for_key = props.clone();
            let slots = slots.clone();
            let click_command = actions.get("click").cloned();
            let click_pkg = ctx.input.script_package.clone();
            let canvas_sig = if component == nanatype_theme::KitComponent::NanaCanvas {
                match (ctx.input.script_package.as_deref(), id.as_deref()) {
                    (Some(pkg), Some(cid)) => Some(ctx.input.stage.plugin_canvas_signal(pkg, cid)),
                    _ => None,
                }
            } else {
                None
            };
            let ctx_kit = ctx.clone();

            let style_spec = ctx
                .input
                .skin
                .provided_components
                .get(&component)
                .cloned()
                .unwrap_or_else(|| resolve_base_kit_component(&ctx.design_system, component));
            let needs_accent = kit_style_uses_dynamic_accent(&style_spec);
            let has_dynamic_props = props.values().any(|v| match v {
                KitPropValue::Bind(_) => true,
                KitPropValue::Text(tmpl) => tmpl
                    .parse_parts()
                    .map(|parts| {
                        parts
                            .iter()
                            .any(|p| matches!(p, TextPart::Binding { .. }))
                    })
                    .unwrap_or(false),
                KitPropValue::Number(_) | KitPropValue::Bool(_) => false,
            });

            let render_once = move |eval_ctx: &SceneEvalCtx<'_>,
                                    dynamic_accent: Option<Rgba8>,
                                    canvas_buf: Option<Arc<nanatype_plugins::CanvasBuffer>>| {
                let mut kp = KitProps {
                    id: ctx_kit.scoped_key(id.as_ref()),
                    layout: layout.clone(),
                    density: density.unwrap_or_default(),
                    variant: variant.clone(),
                    ..Default::default()
                };
                for (name, val) in &props {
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
                if let Some(buf) = canvas_buf {
                    kp.draw = buf.commands.clone();
                }
                let kit_ctx = KitContext {
                    skin: ctx_kit.input.skin.clone(),
                    ds: ctx_kit.design_system.clone(),
                    urls: ctx_kit.input.urls.clone(),
                    materials_enabled: ctx_kit.materials_enabled,
                    dynamic_accent,
                    stage: Some(ctx_kit.input.stage),
                    dialogue: ctx_kit.dialogue.clone(),
                    dialogue_source: ctx_kit.input.dialogue_source,
                    overrides: ctx_kit.input.skin.provided_components.clone(),
                };
                // A badge or variant container draws its own fill/surface, so
                // untinted slot text inherits the component's resolved body style.
                let slot_ctx = if component == nanatype_theme::KitComponent::NanaBadge
                    || kp.variant.is_some()
                {
                    let body = kit_ctx
                        .resolve_component(component, kp.density, kp.variant.as_deref())
                        .body;
                    RenderCtx {
                        slot_text: Some(Arc::new(body)),
                        ..ctx_kit.clone()
                    }
                } else {
                    ctx_kit.clone()
                };
                let slot_views: BTreeMap<String, Vec<AnyView>> = slots
                    .iter()
                    .map(|(k, nodes)| {
                        (
                            k.clone(),
                            nodes.iter().map(|n| render_node(n, &slot_ctx)).collect(),
                        )
                    })
                    .collect();
                let mut kit_slots = KitSlots::from_map(slot_views);
                // The dialogue box and the message log are the host's own part
                // trees; the component only names the standard arrangement.
                kit_slots.host = match component {
                    nanatype_theme::KitComponent::NanaDialogue if ctx_kit.dialogue.is_none() => {
                        Some(render_node(&nanatype_theme::dialogue_tree(), &ctx_kit))
                    }
                    nanatype_theme::KitComponent::NanaLog => {
                        let feed = if kp.feed.as_deref() == Some("danmaku") {
                            LogFeed::Danmaku
                        } else {
                            LogFeed::History
                        };
                        Some(render_node(&nanatype_theme::log_tree(feed), &ctx_kit))
                    }
                    _ => None,
                };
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
            };

            let ctx_dyn = ctx.clone();
            let render_inner = move || -> AnyView {
                if has_dynamic_props || needs_accent || canvas_sig.is_some() {
                    let ctx_key = ctx_dyn.clone();
                    let ctx_eval = ctx_dyn.clone();
                    let render_dyn = render_once.clone();
                    let props_key = props_for_key.clone();
                    let media_sig = ctx_dyn.input.media;
                    dynamic(
                        move || {
                            let accent = if needs_accent {
                                media_sig.with(|m| m.cover_accent)
                            } else {
                                None
                            };
                            let canvas_buf = canvas_sig.map(|sig| sig.get());
                            let vals: Vec<(String, String)> = ctx_key.eval_now(|ec| {
                                props_key
                                    .iter()
                                    .map(|(k, v)| {
                                        let s = match v {
                                            KitPropValue::Bind(path) => {
                                                eval_binding(path, ec).as_text()
                                            }
                                            KitPropValue::Text(tmpl) => {
                                                eval_text_template(tmpl, ec)
                                            }
                                            KitPropValue::Number(n) => n.to_string(),
                                            KitPropValue::Bool(b) => b.to_string(),
                                        };
                                        (k.clone(), s)
                                    })
                                    .collect()
                            });
                            (accent, vals, canvas_buf)
                        },
                        move |_| {
                            let accent = if needs_accent {
                                untrack(|| media_sig.with(|m| m.cover_accent))
                            } else {
                                None
                            };
                            let canvas_buf = canvas_sig.map(|sig| untrack(|| sig.get()));
                            untrack(|| ctx_eval.eval_now(|ec| render_dyn(ec, accent, canvas_buf)))
                        },
                    )
                    .into_any()
                } else {
                    let accent = untrack(|| ctx_dyn.input.media.with(|m| m.cover_accent));
                    ctx_dyn.eval_now(|ec| render_once(ec, accent, None))
                }
            };

            if let Some(cond) = when.clone() {
                let ctx_when = ctx.clone();
                when_view(
                    move || ctx_when.eval_now(|ec| eval_condition(&cond, ec)),
                    render_inner,
                )
                .into_any()
            } else {
                render_inner()
            }
        }
        TemplateNode::DialogueFrame {
            id,
            when,
            layout,
            children,
        } => {
            use super::super::dialogue as d;
            let children = children.clone();
            let parts_ctx = ctx.clone();
            let frame = d::dialogue_frame(ctx.input.stage, ctx.input.dialogue_source, move |scope| {
                let ctx = RenderCtx {
                    dialogue: Some(scope.clone()),
                    ..parts_ctx.clone()
                };
                children.iter().map(|c| render_node(c, &ctx)).collect()
            });
            dialogue_part(frame, id, when, layout, false, ctx)
        }
        TemplateNode::DialogueSurface {
            id,
            when,
            layout,
            children,
        }
        | TemplateNode::DialogueContent {
            id,
            when,
            layout,
            children,
        } => {
            use super::super::dialogue as d;
            let Some(scope) = &ctx.dialogue else {
                return ().into_any();
            };
            let views: Vec<AnyView> = children.iter().map(|c| render_node(c, ctx)).collect();
            let view = if matches!(node, TemplateNode::DialogueSurface { .. }) {
                d::dialogue_surface(scope, views)
            } else {
                d::dialogue_content(scope, views)
            };
            dialogue_part(view, id, when, layout, false, ctx)
        }
        TemplateNode::DialogueText { id, when, layout }
        | TemplateNode::DialogueReply { id, when, layout }
        | TemplateNode::DialoguePortrait { id, when, layout }
        | TemplateNode::DialogueContinue { id, when, layout }
        | TemplateNode::DialogueSweep { id, when, layout }
        | TemplateNode::DialogueNameplate { id, when, layout, .. }
        | TemplateNode::DialogueDecor { id, when, layout, .. }
        | TemplateNode::DialogueShaders { id, when, layout, .. }
        | TemplateNode::DialogueTail { id, when, layout, .. } => {
            use super::super::dialogue as d;
            let Some(scope) = &ctx.dialogue else {
                return ().into_any();
            };
            let (view, layer) = match node {
                TemplateNode::DialogueText { .. } => (d::dialogue_text(scope), false),
                TemplateNode::DialogueReply { .. } => (d::dialogue_reply(scope), false),
                TemplateNode::DialoguePortrait { .. } => (d::dialogue_portrait(scope), true),
                TemplateNode::DialogueContinue { .. } => (d::dialogue_continue(scope), true),
                TemplateNode::DialogueSweep { .. } => (d::dialogue_sweep(scope), true),
                TemplateNode::DialogueNameplate { placement, .. } => (
                    d::dialogue_nameplate(scope, *placement),
                    *placement == nanatype_theme::NameplatePlacement::Anchored,
                ),
                TemplateNode::DialogueDecor { layer, .. } => (d::dialogue_decor(scope, *layer), true),
                TemplateNode::DialogueShaders { layer, .. } => {
                    (d::dialogue_shaders(scope, *layer), true)
                }
                TemplateNode::DialogueTail { layer, .. } => (d::dialogue_tail(scope, *layer), true),
                _ => unreachable!(),
            };
            dialogue_part(view, id, when, layout, layer, ctx)
        }
        TemplateNode::LogFrame {
            id,
            when,
            layout,
            feed,
            children,
        } => {
            use super::super::history as h;
            let nl = layout.clone();
            let stage = match feed {
                LogFeed::History => ctx.input.stage,
                LogFeed::Danmaku => ctx.input.stage.danmaku_log(),
            };
            let children = children.clone();
            let parts_ctx = ctx.clone();
            let frame = h::log_frame(stage, move |scope| {
                let ctx = RenderCtx {
                    log: Some(scope.clone()),
                    ..parts_ctx.clone()
                };
                children.iter().map(|c| render_node(c, &ctx)).collect()
            });
            let mut el = widget(Stack::fill_column(0.0).with_layout(move |l| {
                l.min_width = Some(LengthSpec::Px(0.0));
                l.min_height = Some(LengthSpec::Px(0.0));
                l.position = PositionSpec::Relative;
                apply_node_layout(l, &nl);
            }));
            if let Some(key) = ctx.scoped_key(id.as_ref()) {
                el = el.key(key);
            }
            attach_when(el, when.as_ref(), ctx).children(frame).into_any()
        }
        TemplateNode::LogPanel {
            id,
            when,
            layout,
            children,
        } => {
            let Some(scope) = &ctx.log else {
                return ().into_any();
            };
            let views: Vec<AnyView> = children.iter().map(|c| render_node(c, ctx)).collect();
            dialogue_part(super::super::history::log_panel(scope, views), id, when, layout, false, ctx)
        }
        TemplateNode::LogDecor { id, when, layout, .. }
        | TemplateNode::LogTitle { id, when, layout }
        | TemplateNode::LogList { id, when, layout, .. }
        | TemplateNode::LogSearch { id, when, layout } => {
            use super::super::history as h;
            let Some(scope) = &ctx.log else {
                return ().into_any();
            };
            let view = match node {
                TemplateNode::LogDecor { layer, .. } => h::log_decor(scope, *layer),
                TemplateNode::LogTitle { .. } => h::log_title(scope),
                TemplateNode::LogList { rows, .. } => {
                    h::log_list(scope, Arc::new((**rows).clone()))
                }
                TemplateNode::LogSearch { .. } => h::log_search(scope),
                _ => unreachable!(),
            };
            dialogue_part(view, id, when, layout, false, ctx)
        }
        // Row parts live only in a `log_list`'s rows, which the list builds
        // itself; validation keeps them out of the template proper.
        TemplateNode::LogRow { .. }
        | TemplateNode::LogRowField { .. }
        | TemplateNode::LogRowSection { .. } => ().into_any(),
    }
}

/// A dialogue or log part as it is, or, when the template gives it an id,
/// a condition or layout, in a wrapper carrying them. A `layer` part covers
/// its frame or box, so its wrapper does too; any other part keeps its place
/// in the flow.
fn dialogue_part(
    view: AnyView,
    id: &Option<String>,
    when: &Option<Condition>,
    layout: &NodeLayout,
    layer: bool,
    ctx: &RenderCtx,
) -> AnyView {
    if id.is_none() && when.is_none() && *layout == NodeLayout::default() {
        return view;
    }
    let nl = layout.clone();
    let mut el = widget(Stack::fill_column(0.0).with_layout(move |l| {
        l.min_width = Some(LengthSpec::Px(0.0));
        l.min_height = Some(LengthSpec::Px(0.0));
        l.overflow_x = OverflowSpec::Visible;
        l.overflow_y = OverflowSpec::Visible;
        if layer {
            l.position = PositionSpec::Absolute;
            l.offset_top = Some(LengthSpec::Px(0.0));
            l.offset_right = Some(LengthSpec::Px(0.0));
            l.offset_bottom = Some(LengthSpec::Px(0.0));
            l.offset_left = Some(LengthSpec::Px(0.0));
            l.pointer_events = Some(PointerEventsSpec::None);
        } else {
            l.position = PositionSpec::Relative;
        }
        apply_node_layout(l, &nl);
    }));
    if let Some(key) = ctx.scoped_key(id.as_ref()) {
        el = el.key(key);
    }
    attach_when(el, when.as_ref(), ctx).children(view).into_any()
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
    use nanatype_theme::{SkinRegistry, TEMPLATE_NOW_PLAYING, builtin_templates};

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
            let history_sig = signal(Arc::new(Vec::new()));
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
                partner: stage.partner_scene,
                size: size_sig,
                single_line: single_sig,
                is_vertical: signal(false),
                dialogue_source: crate::ui::dialogue::Source::Display,
                script_package: None,
            };

            let id = DocumentId::new(1).unwrap();
            let mut doc = RuntimeDocument::new(id);
            doc.context_mut()
                .mount_view_root(id, move || render_scene(input.clone()))
                .unwrap();
            let mut session = RuntimeAgentSession::new(doc, 476, 144).unwrap();
            session.set_gpu_renderers(crate::ui::sweep::renderers());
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
        use nanatype_theme::{BindingPath, KitComponent, KitPropValue, TextRole, TextTemplate};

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
            .event(&serde_json::json!({"type": "media_update", "title": "Song A"}))
            .unwrap();
        apply_update(&stage, first_update);

        let template = Arc::new(TemplateSpec {
            default_size: [460.0, 140.0],
            overscan: 8.0,
            root: TemplateNode::Box {
                id: Some("card".into()),
                when: None,
                layout: NodeLayout {
                    width: Some(SizeSpec::Fill),
                    height: Some(SizeSpec::Fill),
                    ..NodeLayout::default()
                },
                surface: SurfaceRole::Primary,
                tail: None,
                child: None,
                children: vec![TemplateNode::Column {
                    id: Some("col".into()),
                    when: None,
                    layout: NodeLayout::default(),
                    gap: 6.0,
                    align: AxisAlign::Start,
                    justify: JustifyContent::Start,
                    children: vec![
                        TemplateNode::Text {
                            id: Some("tag_txt".into()),
                            when: None,
                            layout: NodeLayout::default(),
                            text: TextTemplate::from("TAG:{state.tag}"),
                            role: TextRole::Body,
                            color: None,
                            size: None,
                            align: None,
                            max_lines: None,
                            ellipsis: false,
                        },
                        TemplateNode::List {
                            direction: Default::default(),
                            id: Some("item_list".into()),
                            when: None,
                            layout: NodeLayout::default(),
                            bind: BindingPath::parse("state.items").unwrap(),
                            gap: 4.0,
                            reverse: false,
                            max_items: None,
                            key_expr: None,
                            item: Box::new(TemplateNode::Text {
                                id: None,
                                when: None,
                                layout: NodeLayout::default(),
                                text: TextTemplate::from("{item.label}"),
                                role: TextRole::Caption,
                                color: None,
                                size: None,
                                align: None,
                                max_lines: None,
                                ellipsis: false,
                            }),
                            empty: None,
                        },
                        TemplateNode::KitComponent {
                            id: Some("comp_badge".into()),
                            when: None,
                            layout: NodeLayout::default(),
                            component: KitComponent::NanaBadge,
                            variant: Some("accent".into()),
                            density: None,
                            props: BTreeMap::from([(
                                "text".into(),
                                KitPropValue::Text(TextTemplate::from("COMP:{state.tag}")),
                            )]),
                            slots: BTreeMap::new(),
                            actions: BTreeMap::new(),
                        },
                        TemplateNode::KitComponent {
                            id: Some("comp_canvas".into()),
                            when: None,
                            layout: NodeLayout {
                                width: Some(SizeSpec::Px(20.0)),
                                height: Some(SizeSpec::Px(12.0)),
                                ..NodeLayout::default()
                            },
                            component: KitComponent::NanaCanvas,
                            variant: None,
                            density: None,
                            props: BTreeMap::new(),
                            slots: BTreeMap::new(),
                            actions: BTreeMap::new(),
                        },
                    ],
                }],
            },
            ..Default::default()
        });

        let input = SceneInput {
            stage,
            skin,
            template,
            params: Arc::new(BTreeMap::new()),
            urls: Arc::new(HashMap::new()),
            media: stage.media_scene,
            lyrics: stage.lyrics_scene,
            display: stage.lyrics_display,
            history: stage.history,
            partner: stage.partner_scene,
            size: signal([460.0, 140.0]),
            single_line: signal(false),
            is_vertical: signal(false),
            dialogue_source: crate::ui::dialogue::Source::Display,
            script_package: Some("example.music".into()),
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
            .event(&serde_json::json!({"type": "media_update", "title": "Song B"}))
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
    fn rich_text_reveal_vertical_anchor_partner_and_component_props_render_cleanly() {
        use nanatype_model::{Document, Rgba8};
        use nanatype_theme::{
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
        stage.partner_scene.set(Arc::new(PartnerSceneState {
            connected: true,
            name: "CoopPartner".into(),
            text: "Ready!".into(),
            speaking: true,
            accent: Some(Rgba8::rgb(255, 110, 64)),
            ..Default::default()
        }));
        stage.media_scene.set(Arc::new(MediaSceneState {
            has_track: true,
            title: "Encore".into(),
            cover_accent: Some(Rgba8::rgb(80, 190, 255)),
            ..Default::default()
        }));
        stage.lyrics_display.update(|d| {
            let mut next = (**d).clone();
            next.empty = false;
            next.doc = Arc::new(Document::plain("Revealed line"));
            *d = Arc::new(next);
        });

        let template = Arc::new(TemplateSpec {
            default_size: [480.0, 180.0],
            overscan: 0.0,
            root: TemplateNode::Box {
                id: Some("root".into()),
                when: None,
                layout: NodeLayout {
                    width: Some(SizeSpec::Fill),
                    height: Some(SizeSpec::Fill),
                    ..NodeLayout::default()
                },
                surface: nanatype_theme::SurfaceRole::Primary,
                tail: None,
                child: None,
                children: vec![
                    TemplateNode::RichText {
                        id: Some("rt".into()),
                        when: Some(nanatype_theme::Condition::Truthy(
                            BindingPath::parse("partner.connected").unwrap(),
                        )),
                        layout: NodeLayout {
                            position: PositionMode::Absolute,
                            anchor: Some(Anchor::Center),
                            width: Some(SizeSpec::Px(220.0)),
                            height: Some(SizeSpec::Px(100.0)),
                            ..NodeLayout::default()
                        },
                        bind: BindingPath::parse("dialogue.document").unwrap(),
                        role: TextRole::Body,
                        reveal_mode: RevealBindingMode::Dialogue,
                        vertical_capable: true,
                        max_lines: None,
                    },
                    TemplateNode::Text {
                        id: Some("partner_lbl".into()),
                        when: None,
                        layout: NodeLayout::default(),
                        text: TextTemplate::from("{partner.name}:{partner.text}"),
                        role: TextRole::Heading,
                        color: None,
                        size: None,
                        align: None,
                        max_lines: None,
                        ellipsis: false,
                    },
                    TemplateNode::KitComponent {
                        id: Some("comp".into()),
                        when: None,
                        layout: NodeLayout::default(),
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
                ],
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
            media: stage.media_scene,
            lyrics: stage.lyrics_scene,
            display: stage.lyrics_display,
            history: stage.history,
            partner: stage.partner_scene,
            size: signal([480.0, 180.0]),
            single_line: signal(false),
            is_vertical: vert_sig,
            dialogue_source: crate::ui::dialogue::Source::Display,
            script_package: None,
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
            labels.contains(&"CoopPartner:Ready!") && labels.contains(&"PROP:Encore"),
            "expected partner and component props labels in {labels:?}"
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
        use nanatype_theme::{BindingPath, NodeLayout, SizeSpec, TemplateNode, TemplateSpec, TextRole, TextTemplate};

        let registry = SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
        let skin = registry.load("nanatype.halo").unwrap().skin;
        let stage = Stage::new(
            Arc::new(Settings::default()),
            skin.clone(),
            crate::i18n::Locale::EnUs,
        );
        stage.lyrics_scene.set(Arc::new(LyricsSceneState {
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
            root: TemplateNode::Box {
                id: Some("root".into()),
                when: None,
                layout: NodeLayout {
                    width: Some(SizeSpec::Fill),
                    height: Some(SizeSpec::Fill),
                    ..NodeLayout::default()
                },
                surface: nanatype_theme::SurfaceRole::Primary,
                tail: None,
                child: None,
                children: vec![TemplateNode::List {
                    id: Some("lyric_list".into()),
                    when: None,
                    layout: NodeLayout::default(),
                    bind: BindingPath::parse("lyrics.lines").unwrap(),
                    gap: 4.0,
                    direction: ListDirection::Column,
                    reverse: false,
                    max_items: None,
                    key_expr: None,
                    item: Box::new(TemplateNode::Text {
                        id: Some("row_txt".into()),
                        when: None,
                        layout: NodeLayout::default(),
                        text: TextTemplate::from("{item.text}"),
                        role: TextRole::Body,
                        color: None,
                        size: None,
                        align: None,
                        max_lines: None,
                        ellipsis: false,
                    }),
                    empty: Some(Box::new(TemplateNode::Text {
                        id: Some("empty_txt".into()),
                        when: None,
                        layout: NodeLayout::default(),
                        text: TextTemplate::from("EMPTY"),
                        role: TextRole::Meta,
                        color: None,
                        size: None,
                        align: None,
                        max_lines: None,
                        ellipsis: false,
                    })),
                }],
            },
            ..Default::default()
        });

        let input = SceneInput {
            stage,
            skin,
            template,
            params: Arc::new(BTreeMap::new()),
            urls: Arc::new(HashMap::new()),
            media: stage.media_scene,
            lyrics: stage.lyrics_scene,
            display: stage.lyrics_display,
            history: stage.history,
            partner: stage.partner_scene,
            size: signal([400.0, 200.0]),
            single_line: signal(false),
            is_vertical: signal(false),
            dialogue_source: crate::ui::dialogue::Source::Display,
            script_package: None,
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
        stage.lyrics_scene.set(Arc::new(LyricsSceneState {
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
        stage.lyrics_scene.set(Arc::new(LyricsSceneState::default()));
        session.screenshot_rgba().unwrap();
        assert!(
            find_node_id(&session, "EMPTY").is_some(),
            "empty fallback should appear when list becomes empty"
        );
    }

    #[test]
    fn lazy_signal_subscription_skips_unaffected_namespaces_in_render_scene() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use super::super::live::ClockSceneState;
        use nanatype_theme::{BindingPath, NodeLayout, SizeSpec, TemplateNode, TemplateSpec, TextRole, TextTemplate};

        let registry = SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
        let skin = registry.load("nanatype.halo").unwrap().skin;
        let stage = Stage::new(
            Arc::new(Settings::default()),
            skin.clone(),
            crate::i18n::Locale::EnUs,
        );

        let partner_evals = Arc::new(AtomicUsize::new(0));
        let partner_evals_hook = partner_evals.clone();

        // Build a scene referencing only `media.title` and `partner.name` (in separate nodes),
        // with a static `clock`-free template so mutating `clock_scene` or `history` never re-runs.
        let template = Arc::new(TemplateSpec {
            default_size: [360.0, 120.0],
            overscan: 0.0,
            root: TemplateNode::Column {
                id: Some("col".into()),
                when: None,
                layout: NodeLayout {
                    width: Some(SizeSpec::Fill),
                    height: Some(SizeSpec::Fill),
                    ..NodeLayout::default()
                },
                gap: 4.0,
                align: AxisAlign::Start,
                justify: JustifyContent::Start,
                children: vec![
                    TemplateNode::Text {
                        id: Some("media_txt".into()),
                        when: None,
                        layout: NodeLayout::default(),
                        text: TextTemplate::from("{media.title}"),
                        role: TextRole::Body,
                        color: None,
                        size: None,
                        align: None,
                        max_lines: None,
                        ellipsis: false,
                    },
                    TemplateNode::Text {
                        id: Some("partner_txt".into()),
                        when: None,
                        layout: NodeLayout::default(),
                        text: TextTemplate::from("{partner.name}"),
                        role: TextRole::Meta,
                        color: None,
                        size: None,
                        align: None,
                        max_lines: None,
                        ellipsis: false,
                    },
                ],
            },
            ..Default::default()
        });

        stage.partner_scene.set(Arc::new(PartnerSceneState {
            name: "Aria".into(),
            ..Default::default()
        }));
        stage.media_scene.set(Arc::new(MediaSceneState {
            title: "Track A".into(),
            ..Default::default()
        }));

        let input = SceneInput {
            stage,
            skin,
            template,
            params: Arc::new(BTreeMap::new()),
            urls: Arc::new(HashMap::new()),
            media: stage.media_scene,
            lyrics: stage.lyrics_scene,
            display: stage.lyrics_display,
            history: stage.history,
            partner: stage.partner_scene,
            size: signal([360.0, 120.0]),
            single_line: signal(false),
            is_vertical: signal(false),
            dialogue_source: crate::ui::dialogue::Source::Display,
            script_package: None,
        };

        let ctx_probe = RenderCtx {
            input: input.clone(),
            design_system: Arc::new(input.skin.effective_design_system().clone()),
            materials_enabled: false,
            item: None,
            key_suffix: None,
            dialogue: None,
            log: None,
            slot_text: None,
        };
        let partner_bp = BindingPath::parse("partner.name").unwrap();

        let id = DocumentId::new(1).unwrap();
        let mut doc = RuntimeDocument::new(id);
        doc.context_mut()
            .mount_view_root(id, move || {
                let last_partner = signal(String::new());
                watch_effect(move || {
                    partner_evals_hook.fetch_add(1, Ordering::SeqCst);
                    let val = ctx_probe.eval_now(|ec| eval_binding(&partner_bp, ec).as_text());
                    last_partner.set_if_changed(val);
                });
                render_scene(input.clone())
            })
            .unwrap();
        let mut session = RuntimeAgentSession::new(doc, 360, 120).unwrap();
        session.screenshot_rgba().unwrap();
        assert_eq!(partner_evals.load(Ordering::SeqCst), 1);

        // Mutating unrelated signals (`clock_scene`, `media_scene`, `lyrics_scene`)
        // MUST NOT re-trigger the `partner.name` observer!
        stage.clock_scene.set(ClockSceneState {
            unix_ms: 9_999_000,
            session_ms: 1_000,
            offset_secs: 0,
        });
        stage.media_scene.set(Arc::new(MediaSceneState {
            title: "Track B".into(),
            ..Default::default()
        }));
        stage.lyrics_scene.set(Arc::new(LyricsSceneState {
            current: "New lyric".into(),
            ..Default::default()
        }));
        session.screenshot_rgba().unwrap();
        assert_eq!(
            partner_evals.load(Ordering::SeqCst),
            1,
            "unaffected signal mutations must not re-run unsubscribed LazyScene observer"
        );

        let labels: Vec<String> = session
            .accessibility_dump()
            .into_iter()
            .filter_map(|n| n.label)
            .collect();
        assert!(labels.contains(&"Track B".to_owned()), "media_txt should update: {labels:?}");
        assert!(labels.contains(&"Aria".to_owned()), "partner_txt should remain: {labels:?}");

        // Mutating `partner_scene` DOES re-trigger the `partner.name` observer.
        stage.partner_scene.set(Arc::new(PartnerSceneState {
            name: "Mio".into(),
            ..Default::default()
        }));
        session.screenshot_rgba().unwrap();
        assert_eq!(partner_evals.load(Ordering::SeqCst), 2);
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
        let compiled = nanatype_theme::compile_sfc("card.vue", sfc).unwrap();
        let registry = SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
        let skin = registry.load("nanatype.halo").unwrap().skin;
        let stage = Stage::new(
            Arc::new(Settings::default()),
            skin.clone(),
            crate::i18n::Locale::EnUs,
        );
        stage.media_scene.set(Arc::new(MediaSceneState {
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
            media: stage.media_scene,
            lyrics: stage.lyrics_scene,
            display: stage.lyrics_display,
            history: stage.history,
            partner: stage.partner_scene,
            size: signal([420.0, 160.0]),
            single_line: signal(false),
            is_vertical: signal(false),
            dialogue_source: crate::ui::dialogue::Source::Display,
            script_package: None,
        };

        let id = DocumentId::new(1).unwrap();
        let mut doc = RuntimeDocument::new(id);
        doc.context_mut()
            .mount_view_root(id, move || render_scene(input.clone()))
            .unwrap();
        let mut session = RuntimeAgentSession::new(doc, 420, 160).unwrap();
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
        stage.media_scene.set(Arc::new(MediaSceneState {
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
        use std::sync::atomic::{AtomicUsize, Ordering};
        use nanatype_theme::{ScriptPolicy, compile_sfc_with_policy};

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
            media: stage.media_scene,
            lyrics: stage.lyrics_scene,
            display: stage.lyrics_display,
            history: stage.history,
            partner: stage.partner_scene,
            size: signal([320.0, 120.0]),
            single_line: signal(false),
            is_vertical: signal(false),
            dialogue_source: crate::ui::dialogue::Source::Display,
            script_package: Some(pkg.into()),
        };

        let id = DocumentId::new(1).unwrap();
        let mut doc = RuntimeDocument::new(id);
        doc.context_mut()
            .mount_view_root(id, move || render_scene(input.clone()))
            .unwrap();
        let mut session = RuntimeAgentSession::new(doc, 320, 120).unwrap();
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
        assert!(labels.iter().any(|l| l == "2"), "missing updated count in {labels:?}");
        assert!(labels.iter().any(|l| l == "Ready"), "missing label in {labels:?}");

        // Clearing package state resets signals cleanly.
        stage.clear_plugin_state(pkg);
        assert_eq!(count_sig.get_untracked(), BindingValue::None);
        assert_eq!(label_sig.get_untracked(), BindingValue::None);
    }
}
