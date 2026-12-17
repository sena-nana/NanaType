//! Skin Kit v1 host authoritative renderers.
//!
//! Renders the 14 medium-granularity Skin Kit v1 components using the active
//! skin's [`DesignSystem`], [`Surface`], and [`apply_text_style`] primitives,
//! reusing host [`dialogue`], [`history`], [`avatar`], and [`shader_effects`] helpers.
//!
//! Unified onto `nanatype_template::skin_kit` (`SKIN_KIT_VERSION = 1`).

use std::collections::{BTreeMap, HashMap};
use std::hash::{Hash, Hasher};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use nana_ui::runtime::view::{AnyView, IntoView, Signal, widget};
use nana_ui::runtime::{
    BoxPaint, LayoutBox, NodeStyle, PaintContext, PaintPath, PaintText, Painter, Stack, Text,
    TextHorizontalAlignment, TextVerticalAlignment,
};
use nana_ui_core::{
    AlignSpec, BackgroundImage, BackgroundImageFit, JustifySpec, LayoutStyle, LengthSpec,
    OverflowSpec, PointerEventsSpec, PositionSpec, WhiteSpaceSpec,
};
use nanatype_model::Rgba8;
use nanatype_plugins::DrawCommand;
use nanatype_skin::PreparedSkin;
use nanatype_template::{
    DecorLayer, DecorWhen, DesignSystem, LegacyHostStageKind, NodeLayout, ProgressVariant,
    SizeSpec, SurfaceRole, SurfaceSpec, TextAlign, TextStyleSpec, ThemeColor,
};

use super::super::avatar::{asset_avatar_with_fg, reactive_picture};
use super::super::dialogue::{self, Source as DialogueSource};
use super::super::shader_effects;
use super::super::surface::{Surface, apply_text_style, restyle_surface};
use super::super::{Stage, c, restyle, tnum};
use super::context::BindingValue;
use super::renderer::{RingPainter, apply_node_layout};

pub use nanatype_template::{
    KitComponent, KitComponentStyle, KitDensity, KitDensityPatch, KitLayoutHints, KitTextSlot,
    KitVariant, KitVariantPatch, ResolvedKitStyle, SKIN_KIT_VERSION, STANDARD_VARIANTS,
    density_padding_scale, density_spacing_scale, resolve_base_kit_component, resolve_kit_style,
    standard_density_patch, standard_variant_patch,
};

/// Shared host context passed to Skin Kit renderers.
#[derive(Clone)]
pub struct KitContext {
    pub skin: Arc<PreparedSkin>,
    pub ds: Arc<DesignSystem>,
    pub urls: Arc<HashMap<String, String>>,
    pub materials_enabled: bool,
    pub dynamic_accent: Option<Rgba8>,
    pub stage: Option<Stage>,
    pub dialogue_source: DialogueSource,
    pub overrides: Arc<BTreeMap<KitComponent, KitComponentStyle>>,
    pub force_universal: bool,
}

impl KitContext {
    pub fn new(skin: Arc<PreparedSkin>) -> Self {
        let ds = Arc::new(skin.effective_design_system().clone());
        let overrides = Arc::clone(&skin.provided_components);
        Self {
            skin,
            ds,
            urls: Arc::new(HashMap::new()),
            materials_enabled: false,
            dynamic_accent: None,
            stage: None,
            dialogue_source: DialogueSource::Display,
            overrides,
            force_universal: false,
        }
    }

    pub fn resolve_component(
        &self,
        component: KitComponent,
        density: KitDensity,
        variant: Option<&str>,
    ) -> ResolvedKitStyle {
        let base = self.overrides.get(&component).cloned().unwrap_or_else(|| {
            if self.force_universal {
                resolve_base_kit_component(&self.ds, component)
            } else {
                KitComponentStyle::default()
            }
        });
        resolve_kit_style(&self.ds, component, &base, variant, Some(density))
    }

    fn resolve_color(&self, color: ThemeColor) -> Rgba8 {
        nanatype_skin::resolve_color_with_skin(
            &self.ds,
            color,
            self.dynamic_accent,
            Some(&self.skin),
        )
    }

    fn text_style(
        &self,
        spec: &TextStyleSpec,
        override_size: Option<f32>,
        align: Option<TextAlign>,
    ) -> NodeStyle {
        let mut st = NodeStyle::default();
        let l = Arc::make_mut(&mut st.layout);
        l.min_width = Some(LengthSpec::Px(0.0));
        apply_text_style(
            l,
            &self.skin,
            &self.ds,
            spec,
            self.dynamic_accent,
            None,
            override_size,
            align,
            self.materials_enabled,
        );
        st
    }
}

/// Standard slots accepted by Skin Kit components (`#default`, `#decor`, `#title`, `#trailing`, etc.).
#[derive(Default)]
pub struct KitSlots {
    pub default: Vec<AnyView>,
    pub decor: Vec<AnyView>,
    pub title: Option<AnyView>,
    pub subtitle: Option<AnyView>,
    pub leading: Option<AnyView>,
    pub trailing: Option<AnyView>,
    pub footer: Option<AnyView>,
}

impl KitSlots {
    /// Build [`KitSlots`] from a named slot map (`TemplateNodeKind::KitComponent.slots`).
    pub fn from_map(mut map: BTreeMap<String, Vec<AnyView>>) -> Self {
        let take_first = |map: &mut BTreeMap<String, Vec<AnyView>>, name: &str| {
            map.remove(name).and_then(|mut v| {
                if v.is_empty() {
                    None
                } else if v.len() == 1 {
                    Some(v.remove(0))
                } else {
                    Some(widget(Stack::row(0.0)).children(v).into_any())
                }
            })
        };
        let default = map.remove("default").unwrap_or_default();
        let decor = map.remove("decor").unwrap_or_default();
        let title = take_first(&mut map, "title");
        let subtitle = take_first(&mut map, "subtitle");
        let leading = take_first(&mut map, "leading");
        let trailing = take_first(&mut map, "trailing");
        let footer = take_first(&mut map, "footer");
        Self {
            default,
            decor,
            title,
            subtitle,
            leading,
            trailing,
            footer,
        }
    }
}

/// Per-prop reactive evaluator passed by the scene renderer so Skin Kit
/// components update leaf nodes in place via `.bind(...)` without full
/// subtree teardown.
#[derive(Clone)]
pub struct KitPropReader {
    eval_prop: Arc<dyn Fn(&str) -> Option<BindingValue> + Send + Sync>,
    eval_accent: Arc<dyn Fn() -> Option<Rgba8> + Send + Sync>,
    is_dynamic: Arc<dyn Fn(&str) -> bool + Send + Sync>,
    needs_accent: bool,
}

impl std::fmt::Debug for KitPropReader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KitPropReader")
            .field("needs_accent", &self.needs_accent)
            .finish()
    }
}

impl KitPropReader {
    pub fn new(
        eval_prop: impl Fn(&str) -> Option<BindingValue> + Send + Sync + 'static,
        eval_accent: impl Fn() -> Option<Rgba8> + Send + Sync + 'static,
        is_dynamic: impl Fn(&str) -> bool + Send + Sync + 'static,
        needs_accent: bool,
    ) -> Self {
        Self {
            eval_prop: Arc::new(eval_prop),
            eval_accent: Arc::new(eval_accent),
            is_dynamic: Arc::new(is_dynamic),
            needs_accent,
        }
    }

    pub fn get(&self, name: &str) -> Option<BindingValue> {
        (self.eval_prop)(name)
    }

    pub fn text(&self, name: &str) -> Option<String> {
        self.get(name).map(|v| v.as_text())
    }

    pub fn first_text(&self, names: &[&str]) -> Option<String> {
        names.iter().find_map(|n| self.text(n))
    }

    pub fn number(&self, name: &str) -> Option<f64> {
        self.get(name).and_then(|v| v.as_number())
    }

    pub fn bool(&self, name: &str) -> Option<bool> {
        self.get(name).map(|v| v.is_truthy())
    }

    pub fn accent(&self) -> Option<Rgba8> {
        (self.eval_accent)()
    }

    pub fn has_dynamic(&self, names: &[&str]) -> bool {
        names.iter().any(|n| (self.is_dynamic)(n))
    }

    pub fn needs_accent(&self) -> bool {
        self.needs_accent
    }
}

/// Standard props accepted by Skin Kit components.
#[derive(Debug, Clone, Default)]
pub struct KitProps {
    pub id: Option<String>,
    pub layout: NodeLayout,
    pub density: KitDensity,
    pub variant: Option<String>,
    pub title: Option<String>,
    pub subtitle: Option<String>,
    pub label: Option<String>,
    pub value: Option<String>,
    pub text: Option<String>,
    pub delta: Option<String>,
    pub avatar_url: Option<String>,
    pub avatar_name: Option<String>,
    pub progress: Option<f32>,
    pub max: Option<f32>,
    pub progress_variant: ProgressVariant,
    pub thickness: Option<f32>,
    pub vertical: bool,
    pub size: Option<f32>,
    pub active: bool,
    pub feed: Option<String>,
    pub draw: Vec<DrawCommand>,
    pub canvas_signal: Option<Signal<Arc<nanatype_plugins::CanvasBuffer>>>,
    pub reactive: Option<KitPropReader>,
}

impl KitProps {
    /// Apply one evaluated prop value by name.
    pub fn apply_binding(&mut self, name: &str, val: &super::context::BindingValue) {
        use super::context::BindingValue;
        match name {
            "density" => {
                if let Some(d) = KitDensity::parse(&val.as_text()) {
                    self.density = d;
                }
            }
            "variant" => self.variant = Some(val.as_text()),
            "title" => self.title = Some(val.as_text()),
            "subtitle" => self.subtitle = Some(val.as_text()),
            "label" => self.label = Some(val.as_text()),
            "value" => {
                if matches!(val, BindingValue::Number(_)) && self.progress.is_none() {
                    self.progress = val.as_number().map(|n| n as f32);
                }
                self.value = Some(val.as_text());
            }
            "text" => self.text = Some(val.as_text()),
            "delta" => self.delta = Some(val.as_text()),
            "avatar" | "avatar_url" | "src" => {
                let s = val.as_text();
                if !s.is_empty() {
                    self.avatar_url = Some(s);
                }
            }
            "avatar_name" | "name" => self.avatar_name = Some(val.as_text()),
            "progress" => self.progress = val.as_number().map(|n| n as f32),
            "max" | "max_bind" | "max-bind" => self.max = val.as_number().map(|n| n as f32),
            "progress_variant" => {
                self.progress_variant = if val.as_text().eq_ignore_ascii_case("ring") {
                    ProgressVariant::Ring
                } else {
                    ProgressVariant::Bar
                };
            }
            "thickness" => self.thickness = val.as_number().map(|n| n as f32),
            "vertical" => self.vertical = val.is_truthy(),
            "size" => self.size = val.as_number().map(|n| n as f32),
            "active" => self.active = val.is_truthy(),
            "feed" => self.feed = Some(val.as_text()),
            _ => {}
        }
    }
}

/// Clamp padding/min-size hints against caller-specified `width`/`height` so
/// Skin Kit components never overflow or produce negative inner dimensions.
pub fn apply_kit_layout_safety(
    l: &mut LayoutStyle,
    nl: &NodeLayout,
    default_padding: [f32; 4],
    min_w: Option<f32>,
    max_w: Option<f32>,
    min_h: Option<f32>,
    max_h: Option<f32>,
) {
    let [mut pad_l, mut pad_t, mut pad_r, mut pad_b] =
        nl.padding.map(|p| p.to_ltrb()).unwrap_or(default_padding);
    if let Some(SizeSpec::Px(w)) = nl.width {
        let w = w.max(0.0);
        let horiz = pad_l + pad_r;
        if horiz > w && horiz > 0.0 {
            let scale = w / horiz;
            pad_l *= scale;
            pad_r *= scale;
        }
    }
    if let Some(SizeSpec::Px(h)) = nl.height {
        let h = h.max(0.0);
        let vert = pad_t + pad_b;
        if vert > h && vert > 0.0 {
            let scale = h / vert;
            pad_t *= scale;
            pad_b *= scale;
        }
    }

    l.padding_left = Some(LengthSpec::Px(pad_l));
    l.padding_top = Some(LengthSpec::Px(pad_t));
    l.padding_right = Some(LengthSpec::Px(pad_r));
    l.padding_bottom = Some(LengthSpec::Px(pad_b));

    if let Some(mw) = min_w {
        let clamped = match nl.width {
            Some(SizeSpec::Px(w)) => mw.min(w.max(0.0)),
            _ => mw,
        };
        l.min_width = Some(LengthSpec::Px(clamped));
    } else {
        l.min_width = Some(LengthSpec::Px(0.0));
    }
    if let Some(xw) = max_w {
        l.max_width = Some(LengthSpec::Px(xw));
    }
    if let Some(mh) = min_h {
        let clamped = match nl.height {
            Some(SizeSpec::Px(h)) => mh.min(h.max(0.0)),
            _ => mh,
        };
        l.min_height = Some(LengthSpec::Px(clamped));
    } else {
        l.min_height = Some(LengthSpec::Px(0.0));
    }
    if let Some(xh) = max_h {
        l.max_height = Some(LengthSpec::Px(xh));
    }

    apply_node_layout(l, nl);
}

fn attach_id_and_children(stack: Stack, id: Option<&str>, children: impl IntoView) -> AnyView {
    let mut el = widget(stack);
    if let Some(k) = id {
        el = el.key(k.to_owned());
    }
    el.children(children).into_any()
}

fn surface_from_spec(ctx: &KitContext, spec: &SurfaceSpec) -> Surface {
    let frame_url = spec
        .frame
        .as_ref()
        .and_then(|f| ctx.urls.get(&format!("skin:{}", f.image)).cloned());
    Surface::from_design_surface(
        &ctx.skin,
        &ctx.ds,
        spec,
        ctx.dynamic_accent,
        frame_url,
        ctx.materials_enabled,
    )
}

fn decor_overlay_views(ctx: &KitContext, spec: &SurfaceSpec, layer: DecorLayer) -> Vec<AnyView> {
    spec.decor
        .iter()
        // Speaker decor hangs off the dialogue name plate, which a Skin Kit
        // component never has.
        .filter(|d| d.layer == layer && d.when != DecorWhen::Speaker)
        .map(|d| {
            let image_url = d
                .image
                .as_deref()
                .and_then(|p| ctx.urls.get(&format!("skin:{p}")).cloned());
            dialogue::decor(
                &ctx.skin,
                d,
                None::<fn() -> bool>,
                image_url,
                ctx.materials_enabled,
            )
        })
        .collect()
}

fn shader_overlay_views(
    ctx: &KitContext,
    spec: &SurfaceSpec,
    surf: &Surface,
    border_layer: bool,
) -> Vec<AnyView> {
    let Some(stage) = ctx.stage else {
        return Vec::new();
    };
    spec.shader_effects
        .iter()
        .filter(|fx| {
            // Artwork is laid out for the dialogue canvas (its padding, name
            // plate and portrait); scaled onto any other box it covers content.
            if matches!(fx.target, nanatype_pkg::ShaderTarget::Artwork) {
                return false;
            }
            let is_border = matches!(fx.target, nanatype_pkg::ShaderTarget::Border);
            is_border == border_layer
        })
        .filter_map(|fx| {
            shader_effects::scene_shader_view(
                stage,
                ctx.dialogue_source,
                &ctx.skin,
                &fx.shader,
                surf.clone(),
                fx.target,
                [None, None],
                &[],
            )
        })
        .collect()
}

fn wrap_decor_slot(views: Vec<AnyView>) -> Option<AnyView> {
    if views.is_empty() {
        return None;
    }
    Some(
        widget(Stack::overlay_layer().with_layout(|l| {
            l.pointer_events = Some(PointerEventsSpec::None);
        }))
        .children(views)
        .into_any(),
    )
}

/// Shared surface container builder for Skin Kit components: builds the
/// [`Surface`]-styled stack, applies layout safety bounds, and attaches
/// `ShaderEffect` / `DecorSpec` / `#decor` overlay layers.
fn build_surface_container(
    ctx: &KitContext,
    component: KitComponent,
    resolved: &ResolvedKitStyle,
    base_stack: Stack,
    props: &KitProps,
    decor_slot: Vec<AnyView>,
    content: Vec<AnyView>,
) -> AnyView {
    let surf = surface_from_spec(ctx, &resolved.surface);
    let below_shaders = shader_overlay_views(ctx, &resolved.surface, &surf, false);
    let above_shaders = shader_overlay_views(ctx, &resolved.surface, &surf, true);
    let below_decor = decor_overlay_views(ctx, &resolved.surface, DecorLayer::Below);
    let above_decor = decor_overlay_views(ctx, &resolved.surface, DecorLayer::Above);

    let nl = props.layout.clone();
    let clearance = decor_clearance(&resolved.surface.decor);
    let base_pad = nl.padding.unwrap_or(resolved.padding).to_ltrb();
    let pad = [
        base_pad[0].max(clearance[0]),
        base_pad[1].max(clearance[1]),
        base_pad[2].max(clearance[2]),
        base_pad[3].max(clearance[3]),
    ];
    let (min_w, max_w, min_h, max_h) = (
        resolved.min_width,
        resolved.max_width,
        resolved.min_height,
        resolved.max_height,
    );
    let stack = surf.stack(base_stack).with_layout(move |l| {
        l.position = PositionSpec::Relative;
        apply_kit_layout_safety(l, &nl, pad, min_w, max_w, min_h, max_h);
        // Re-apply merged padding when `nl.padding` was None/Some, preserving
        // the box-size clamp above so fixed-size boxes never overflow.
        if nl.padding.is_some() {
            clear_decor(l, clearance);
            if let Some(SizeSpec::Px(w)) = nl.width {
                let w = w.max(0.0);
                if let (Some(LengthSpec::Px(pl)), Some(LengthSpec::Px(pr))) =
                    (l.padding_left, l.padding_right)
                    && pl + pr > w
                    && (pl + pr) > 0.0
                {
                    let scale = w / (pl + pr);
                    l.padding_left = Some(LengthSpec::Px(pl * scale));
                    l.padding_right = Some(LengthSpec::Px(pr * scale));
                }
            }
            if let Some(SizeSpec::Px(h)) = nl.height {
                let h = h.max(0.0);
                if let (Some(LengthSpec::Px(pt)), Some(LengthSpec::Px(pb))) =
                    (l.padding_top, l.padding_bottom)
                    && pt + pb > h
                    && (pt + pb) > 0.0
                {
                    let scale = h / (pt + pb);
                    l.padding_top = Some(LengthSpec::Px(pt * scale));
                    l.padding_bottom = Some(LengthSpec::Px(pb * scale));
                }
            }
        }
    });

    let mut all_children: Vec<AnyView> = Vec::new();
    all_children.extend(below_decor);
    all_children.extend(below_shaders);
    all_children.extend(content);
    all_children.extend(above_shaders);
    all_children.extend(above_decor);
    if let Some(slot_layer) = wrap_decor_slot(decor_slot) {
        all_children.push(slot_layer);
    }

    let mut el = widget(stack);
    if let Some(k) = props.id.as_deref() {
        el = el.key(k.to_owned());
    }
    if let Some(reader) = props.reactive.as_ref() {
        let dynamic_variant = reader.has_dynamic(&["variant"]);
        let dynamic_active =
            component == KitComponent::NanaListItem && reader.has_dynamic(&["active"]);
        if reader.needs_accent() || dynamic_variant || dynamic_active {
            let reader = reader.clone();
            let ctx = ctx.clone();
            let density = props.density;
            let static_variant = props.variant.clone();
            let static_active = props.active;
            el = el.bind(move |s: &mut Stack| {
                let variant = reader.text("variant").or_else(|| static_variant.clone());
                let mut resolved = ctx.resolve_component(component, density, variant.as_deref());
                if component == KitComponent::NanaListItem
                    && reader.bool("active").unwrap_or(static_active)
                {
                    resolved.surface.border_color = ThemeColor::Accent;
                    resolved.surface.border_width = resolved.surface.border_width.max(1.0);
                }
                let mut ctx_eval = ctx.clone();
                if reader.needs_accent() {
                    ctx_eval.dynamic_accent = reader.accent();
                }
                let surf = surface_from_spec(&ctx_eval, &resolved.surface);
                restyle_surface(s, &surf);
            });
        }
    }
    el.children(all_children).into_any()
}

/// Space kept between a foreground decoration and the content it borders.
const DECOR_GAP: f32 = 3.0;

/// Whether `d` is drawn behind content on purpose: a faint backdrop below it.
fn is_backdrop(d: &nanatype_template::DecorSpec) -> bool {
    d.layer == DecorLayer::Below && d.opacity < 0.5
}

/// How far the foreground decorations reach in from each edge, as
/// `[left, top, right, bottom]` padding. Content padding never drops below
/// this, so edge ornaments, keylines and corner marks stay clear of content
/// at every window size. Faint backdrops and decor sized in percent along an
/// axis (which spans the box rather than hugging an edge) do not count.
fn decor_clearance(decor: &[nanatype_template::DecorSpec]) -> [f32; 4] {
    use nanatype_template::{Anchor, Len};
    let mut clear = [0.0_f32; 4];
    for d in decor
        .iter()
        .filter(|d| d.when != DecorWhen::Speaker && !is_backdrop(d))
    {
        if let Some(inset) = d.inset {
            // A keyline: a ring `inset` in from each edge.
            if d.border_width > 0.0 {
                let w = d.border_width;
                for (i, v) in inset.to_ltrb().into_iter().enumerate() {
                    clear[i] = clear[i].max(v + w + DECOR_GAP);
                }
            }
            continue;
        }
        let px = |len: Len| match len {
            Len::Px(v) => Some(v),
            Len::Percent(_) => None,
        };
        let (w, h) = (px(d.size[0]), px(d.size[1]));
        let [ox, oy] = d.offset;
        let (horiz, vert) = match d.anchor {
            Anchor::TopLeft => (Some(false), Some(false)),
            Anchor::Top => (None, Some(false)),
            Anchor::TopRight => (Some(true), Some(false)),
            Anchor::Left => (Some(false), None),
            Anchor::Center => (None, None),
            Anchor::Right => (Some(true), None),
            Anchor::BottomLeft => (Some(false), Some(true)),
            Anchor::Bottom => (None, Some(true)),
            Anchor::BottomRight => (Some(true), Some(true)),
        };
        // Corner marks only need to clear one axis: the shallower edge
        // they reach from, so a corner mark never pads both edges.
        let reach_x = horiz
            .zip(w)
            .map(|(far, w)| if far { w - ox } else { w + ox });
        let reach_y = vert
            .zip(h)
            .map(|(far, h)| if far { h - oy } else { h + oy });
        let (use_x, use_y) = match (reach_x, reach_y) {
            (Some(rx), Some(ry)) => {
                if rx < ry {
                    (true, false)
                } else {
                    (false, true)
                }
            }
            other => (other.0.is_some(), other.1.is_some()),
        };
        if use_x && let (Some(far), Some(r)) = (horiz, reach_x) {
            let i = if far { 2 } else { 0 };
            clear[i] = clear[i].max(r.max(0.0) + DECOR_GAP);
        }
        if use_y && let (Some(far), Some(r)) = (vert, reach_y) {
            let i = if far { 3 } else { 1 };
            clear[i] = clear[i].max(r.max(0.0) + DECOR_GAP);
        }
    }
    clear
}

/// Raise `l`'s padding to at least `clear` (`[left, top, right, bottom]`).
fn clear_decor(l: &mut LayoutStyle, clear: [f32; 4]) {
    let raise = |slot: &mut Option<LengthSpec>, min: f32| {
        if min <= 0.0 {
            return;
        }
        let cur = match slot {
            Some(LengthSpec::Px(v)) => *v,
            _ => 0.0,
        };
        if cur < min {
            *slot = Some(LengthSpec::Px(min));
        }
    };
    raise(&mut l.padding_left, clear[0]);
    raise(&mut l.padding_top, clear[1]);
    raise(&mut l.padding_right, clear[2]);
    raise(&mut l.padding_bottom, clear[3]);
}

fn single_line_text(text: impl Into<String>, mut style: NodeStyle, truncating: bool) -> AnyView {
    if truncating {
        Arc::make_mut(&mut style.layout).white_space = WhiteSpaceSpec::Nowrap;
    }
    let mut t = Text::new(text.into()).style(style);
    if truncating {
        t = t.truncating();
    }
    widget(t).into_any()
}

#[derive(Clone, Copy)]
enum KitTextRole {
    Heading,
    Body,
    Meta,
}

#[allow(clippy::too_many_arguments)]
fn reactive_text_leaf(
    ctx: &KitContext,
    component: KitComponent,
    role: KitTextRole,
    initial: String,
    truncating: bool,
    tabular: bool,
    props: &KitProps,
    prop_keys: &'static [&'static str],
) -> AnyView {
    let resolved_style = |c: &KitContext, var: Option<&str>| {
        let r = c.resolve_component(component, props.density, var);
        let spec = match role {
            KitTextRole::Heading => &r.heading,
            KitTextRole::Body => &r.body,
            KitTextRole::Meta => &r.meta,
        };
        let mut st = c.text_style(spec, None, None);
        if truncating {
            Arc::make_mut(&mut st.layout).white_space = WhiteSpaceSpec::Nowrap;
        }
        if tabular {
            tnum(Arc::make_mut(&mut st.layout));
        }
        st
    };
    let st = resolved_style(ctx, props.variant.as_deref());
    let Some(reader) = props.reactive.as_ref() else {
        return single_line_text(initial, st, truncating);
    };
    let dynamic_text = reader.has_dynamic(prop_keys);
    let dynamic_variant = reader.has_dynamic(&["variant"]);
    let needs_accent = reader.needs_accent();
    if !dynamic_text && !dynamic_variant && !needs_accent {
        return single_line_text(initial, st, truncating);
    }
    let mut t = Text::new(initial).style(st);
    if truncating {
        t = t.truncating();
    }
    let reader = reader.clone();
    let ctx = ctx.clone();
    let density = props.density;
    let static_variant = props.variant.clone();
    widget(t)
        .bind(move |t: &mut Text| {
            if dynamic_text
                && let Some(next) = reader.first_text(prop_keys)
                && t.value != next
            {
                t.value = next;
            }
            if dynamic_variant || needs_accent {
                let variant = reader.text("variant").or_else(|| static_variant.clone());
                let r = ctx.resolve_component(component, density, variant.as_deref());
                let spec = match role {
                    KitTextRole::Heading => &r.heading,
                    KitTextRole::Body => &r.body,
                    KitTextRole::Meta => &r.meta,
                };
                let mut ctx_eval = ctx.clone();
                if needs_accent {
                    ctx_eval.dynamic_accent = reader.accent();
                }
                let mut next_st = ctx_eval.text_style(spec, None, None);
                if truncating {
                    Arc::make_mut(&mut next_st.layout).white_space = WhiteSpaceSpec::Nowrap;
                }
                if tabular {
                    tnum(Arc::make_mut(&mut next_st.layout));
                }
                if t.style != next_st {
                    t.style = next_st;
                }
            }
        })
        .into_any()
}

fn variant_accent_color(ctx: &KitContext, variant: Option<&str>) -> Rgba8 {
    let tc = match variant.and_then(KitVariant::parse) {
        Some(KitVariant::Warning) => ThemeColor::Warning,
        Some(KitVariant::Danger) => ThemeColor::Danger,
        Some(KitVariant::Muted) => ThemeColor::TextMuted,
        _ => ThemeColor::Accent,
    };
    ctx.resolve_color(tc)
}

/// Render any of the 12 Skin Kit v1 components using `ctx`, `props`, and `slots`.
pub fn render_kit_component(
    component: KitComponent,
    ctx: &KitContext,
    props: &KitProps,
    slots: KitSlots,
) -> AnyView {
    match component {
        KitComponent::NanaFrame => render_nana_frame(ctx, props, slots),
        KitComponent::NanaPanel => render_nana_panel(ctx, props, slots),
        KitComponent::NanaCard => render_nana_card(ctx, props, slots),
        KitComponent::NanaBadge => render_nana_badge(ctx, props, slots),
        KitComponent::NanaProgress => render_nana_progress(ctx, props, slots),
        KitComponent::NanaDivider => render_nana_divider(ctx, props, slots),
        KitComponent::NanaAvatar => render_nana_avatar(ctx, props, slots),
        KitComponent::NanaHeader => render_nana_header(ctx, props, slots),
        KitComponent::NanaListItem => render_nana_list_item(ctx, props, slots),
        KitComponent::NanaAlert => render_nana_alert(ctx, props, slots),
        KitComponent::NanaStat => render_nana_stat(ctx, props, slots),
        KitComponent::NanaCanvas => render_nana_canvas(ctx, props, slots),
    }
}

/// Temporary Wave-4 bridge for built-in `<NanaDialogue>` / `<NanaLog>` host stages.
pub fn render_legacy_host_stage(
    kind: LegacyHostStageKind,
    ctx: &KitContext,
    props: &KitProps,
    slots: KitSlots,
) -> AnyView {
    match kind {
        LegacyHostStageKind::Dialogue => render_nana_dialogue(ctx, props, slots),
        LegacyHostStageKind::Log => render_nana_log(ctx, props, slots),
    }
}

/// 1. `NanaFrame`: top-level skin-backed frame supporting shaders, nine-slice, and `#decor`.
pub fn render_nana_frame(ctx: &KitContext, props: &KitProps, slots: KitSlots) -> AnyView {
    let resolved = ctx.resolve_component(
        KitComponent::NanaFrame,
        props.density,
        props.variant.as_deref(),
    );
    let stack = Stack::column(resolved.gap);
    build_surface_container(
        ctx,
        KitComponent::NanaFrame,
        &resolved,
        stack,
        props,
        slots.decor,
        slots.default,
    )
}

/// 2. `NanaPanel`: structured surface panel with optional `#title`, `#default`, `#footer`, `#decor`.
pub fn render_nana_panel(ctx: &KitContext, props: &KitProps, slots: KitSlots) -> AnyView {
    let resolved = ctx.resolve_component(
        KitComponent::NanaPanel,
        props.density,
        props.variant.as_deref(),
    );
    let mut children = Vec::new();
    if let Some(title_view) = slots.title {
        children.push(title_view);
    } else if let Some(title) = &props.title {
        children.push(reactive_text_leaf(
            ctx,
            KitComponent::NanaPanel,
            KitTextRole::Heading,
            title.clone(),
            true,
            false,
            props,
            &["title"],
        ));
    }
    children.extend(slots.default);
    if let Some(footer) = slots.footer {
        children.push(footer);
    }
    let stack = Stack::column(resolved.gap);
    build_surface_container(
        ctx,
        KitComponent::NanaPanel,
        &resolved,
        stack,
        props,
        slots.decor,
        children,
    )
}

/// 3. `NanaCard`: elevated/bordered card with optional header (`#leading`, `#title`, `#trailing`), body, `#footer`, `#decor`.
pub fn render_nana_card(ctx: &KitContext, props: &KitProps, slots: KitSlots) -> AnyView {
    let resolved = ctx.resolve_component(
        KitComponent::NanaCard,
        props.density,
        props.variant.as_deref(),
    );
    let mut children = Vec::new();
    let has_header = slots.leading.is_some()
        || slots.title.is_some()
        || props.title.is_some()
        || slots.trailing.is_some();
    if has_header {
        let mut hdr = Vec::new();
        if let Some(leading) = slots.leading {
            hdr.push(leading);
        }
        let title_el = slots.title.or_else(|| {
            props.title.as_ref().map(|t| {
                reactive_text_leaf(
                    ctx,
                    KitComponent::NanaCard,
                    KitTextRole::Heading,
                    t.clone(),
                    true,
                    false,
                    props,
                    &["title"],
                )
            })
        });
        if let Some(tv) = title_el {
            hdr.push(
                widget(Stack::column(0.0).with_layout(|l| {
                    l.flex_grow = Some(1.0);
                    l.flex_shrink = Some(1.0);
                    l.min_width = Some(LengthSpec::Px(0.0));
                }))
                .children(tv)
                .into_any(),
            );
        }
        if let Some(trailing) = slots.trailing {
            hdr.push(trailing);
        }
        children.push(
            widget(
                Stack::row(resolved.item_gap)
                    .align(AlignSpec::Center)
                    .with_layout(|l| {
                        l.width = Some(LengthSpec::Fill);
                        l.min_width = Some(LengthSpec::Px(0.0));
                    }),
            )
            .children(hdr)
            .into_any(),
        );
    }
    children.extend(slots.default);
    if let Some(footer) = slots.footer {
        children.push(footer);
    }
    let stack = Stack::column(resolved.gap);
    build_surface_container(
        ctx,
        KitComponent::NanaCard,
        &resolved,
        stack,
        props,
        slots.decor,
        children,
    )
}

/// 4. `NanaBadge`: compact pill/tag using `pill` surface & `caption`/`meta` text roles.
pub fn render_nana_badge(ctx: &KitContext, props: &KitProps, slots: KitSlots) -> AnyView {
    let resolved = ctx.resolve_component(
        KitComponent::NanaBadge,
        props.density,
        props.variant.as_deref(),
    );
    let mut children = Vec::new();
    if let Some(leading) = slots.leading {
        children.push(leading);
    }
    if !slots.default.is_empty() {
        children.extend(slots.default);
    } else if let Some(label) = props
        .label
        .as_ref()
        .or(props.text.as_ref())
        .or(props.title.as_ref())
    {
        children.push(reactive_text_leaf(
            ctx,
            KitComponent::NanaBadge,
            KitTextRole::Body,
            label.clone(),
            true,
            false,
            props,
            &["label", "text", "title"],
        ));
    }
    let stack = Stack::row(resolved.item_gap).align(AlignSpec::Center);
    build_surface_container(
        ctx,
        KitComponent::NanaBadge,
        &resolved,
        stack,
        props,
        slots.decor,
        children,
    )
}

/// 5. `NanaProgress`: linear bar or circular ring progress meter, clamped to caller bounds.
pub fn render_nana_progress(ctx: &KitContext, props: &KitProps, slots: KitSlots) -> AnyView {
    let resolved = ctx.resolve_component(
        KitComponent::NanaProgress,
        props.density,
        props.variant.as_deref(),
    );
    let raw_val = props.progress.unwrap_or(0.0);
    let frac = match props.max {
        Some(m) if m > 0.0 => (raw_val / m).clamp(0.0, 1.0),
        _ => raw_val.clamp(0.0, 1.0),
    };
    let thickness = props
        .thickness
        .or(resolved.min_height)
        .unwrap_or(match props.density {
            KitDensity::Compact => 4.0,
            KitDensity::Normal => 6.0,
            KitDensity::Roomy => 8.0,
        })
        .max(2.0);
    let nl = props.layout.clone();
    let compute_frac = |reader: &KitPropReader, static_val: f32, static_max: Option<f32>| {
        let val = reader
            .number("progress")
            .or_else(|| reader.number("value"))
            .map(|n| n as f32)
            .unwrap_or(static_val);
        let max_v = reader
            .number("max")
            .or_else(|| reader.number("max_bind"))
            .or_else(|| reader.number("max-bind"))
            .map(|n| n as f32)
            .or(static_max);
        match max_v {
            Some(m) if m > 0.0 => (val / m).clamp(0.0, 1.0),
            _ => val.clamp(0.0, 1.0),
        }
    };

    match props.progress_variant {
        ProgressVariant::Bar => {
            let track_surf = surface_from_spec(ctx, &resolved.surface);
            let build_fill_spec = |c: &KitContext, var: Option<&str>| {
                let mut fill_spec =
                    c.ds.resolve_surface(&SurfaceRole::Fill)
                        .cloned()
                        .unwrap_or_default();
                if let Some(v) = var.and_then(KitVariant::parse) {
                    match v {
                        KitVariant::Warning => {
                            fill_spec.color = ThemeColor::Warning;
                            fill_spec.shape.gradient = None;
                        }
                        KitVariant::Danger => {
                            fill_spec.color = ThemeColor::Danger;
                            fill_spec.shape.gradient = None;
                        }
                        KitVariant::Muted => {
                            fill_spec.color = ThemeColor::TextMuted;
                            fill_spec.shape.gradient = None;
                        }
                        _ => {}
                    }
                }
                fill_spec
            };
            let fill_spec = build_fill_spec(ctx, props.variant.as_deref());
            let fill_surf = surface_from_spec(ctx, &fill_spec);
            let mut fill_el = widget(fill_surf.stack(Stack::column(0.0)).with_layout(move |l| {
                l.height = Some(LengthSpec::Fill);
                l.width = Some(LengthSpec::Percent(frac * 100.0));
            }));
            if let Some(reader) = props.reactive.as_ref()
                && (reader.has_dynamic(&[
                    "progress", "value", "max", "max_bind", "max-bind", "variant",
                ]) || reader.needs_accent())
            {
                let reader = reader.clone();
                let ctx_fill = ctx.clone();
                let static_val = raw_val;
                let static_max = props.max;
                let static_var = props.variant.clone();
                let dynamic_variant = reader.has_dynamic(&["variant"]);
                fill_el = fill_el.bind(move |s: &mut Stack| {
                    let next_frac = compute_frac(&reader, static_val, static_max);
                    let next_width = LengthSpec::Percent(next_frac * 100.0);
                    let variant = reader.text("variant").or_else(|| static_var.clone());
                    let next_surf = if dynamic_variant || reader.needs_accent() {
                        let mut ctx_eval = ctx_fill.clone();
                        if reader.needs_accent() {
                            ctx_eval.dynamic_accent = reader.accent();
                        }
                        let spec = build_fill_spec(&ctx_eval, variant.as_deref());
                        Some(surface_from_spec(&ctx_eval, &spec))
                    } else {
                        None
                    };
                    if let Some(ref surf) = next_surf {
                        restyle_surface(s, surf);
                    }
                    restyle(s, |l| {
                        l.width = Some(next_width);
                    });
                });
            }
            let track_radius = resolved.surface.radius;
            let below_decor = decor_overlay_views(ctx, &resolved.surface, DecorLayer::Below);
            let above_decor = decor_overlay_views(ctx, &resolved.surface, DecorLayer::Above);
            let below_shaders = shader_overlay_views(ctx, &resolved.surface, &track_surf, false);
            let above_shaders = shader_overlay_views(ctx, &resolved.surface, &track_surf, true);
            let has_overlay = !below_decor.is_empty()
                || !above_decor.is_empty()
                || !below_shaders.is_empty()
                || !above_shaders.is_empty()
                || !slots.decor.is_empty();

            let track_stack = track_surf.stack(Stack::row(0.0)).with_layout(move |l| {
                l.position = PositionSpec::Relative;
                l.width = Some(LengthSpec::Fill);
                l.height = Some(LengthSpec::Px(thickness));
                if !has_overlay {
                    l.overflow_x = OverflowSpec::Hidden;
                    l.overflow_y = OverflowSpec::Hidden;
                }
                apply_kit_layout_safety(l, &nl, [0.0; 4], None, None, Some(thickness), None);
            });
            let mut track_el = widget(track_stack);
            if let Some(k) = props.id.as_deref() {
                track_el = track_el.key(k.to_owned());
            }
            if let Some(reader) = props.reactive.as_ref()
                && (reader.has_dynamic(&["variant"]) || reader.needs_accent())
            {
                let reader = reader.clone();
                let ctx_track = ctx.clone();
                let density = props.density;
                let static_var = props.variant.clone();
                track_el = track_el.bind(move |s: &mut Stack| {
                    let variant = reader.text("variant").or_else(|| static_var.clone());
                    let resolved = ctx_track.resolve_component(
                        KitComponent::NanaProgress,
                        density,
                        variant.as_deref(),
                    );
                    let mut ctx_eval = ctx_track.clone();
                    if reader.needs_accent() {
                        ctx_eval.dynamic_accent = reader.accent();
                    }
                    let surf = surface_from_spec(&ctx_eval, &resolved.surface);
                    restyle_surface(s, &surf);
                });
            }
            if !has_overlay {
                return track_el.children(fill_el).into_any();
            }
            let clipped_fill = widget(Stack::row(0.0).with_layout(move |l| {
                l.width = Some(LengthSpec::Fill);
                l.height = Some(LengthSpec::Fill);
                l.border_radius = Some(track_radius);
                l.overflow_x = OverflowSpec::Hidden;
                l.overflow_y = OverflowSpec::Hidden;
            }))
            .children(fill_el)
            .into_any();
            let mut children = Vec::new();
            children.extend(below_decor);
            children.extend(below_shaders);
            children.push(clipped_fill);
            children.extend(above_shaders);
            children.extend(above_decor);
            if let Some(extra) = wrap_decor_slot(slots.decor) {
                children.push(extra);
            }
            track_el.children(children).into_any()
        }
        ProgressVariant::Ring => {
            let resolve_ring_colors = |c_ctx: &KitContext, var: Option<&str>| {
                let res = c_ctx.resolve_component(KitComponent::NanaProgress, props.density, var);
                let track_rgba = c_ctx.resolve_color(res.surface.color);
                let fill_rgba = match var.and_then(KitVariant::parse) {
                    Some(KitVariant::Warning | KitVariant::Danger | KitVariant::Muted) => {
                        variant_accent_color(c_ctx, var)
                    }
                    _ => c_ctx
                        .ds
                        .resolve_surface(&SurfaceRole::Fill)
                        .map(|f| c_ctx.resolve_color(f.color))
                        .unwrap_or_else(|| variant_accent_color(c_ctx, var)),
                };
                (c(track_rgba), c(fill_rgba))
            };
            let (track_col, fill_col) = resolve_ring_colors(ctx, props.variant.as_deref());
            let default_side = match props.density {
                KitDensity::Compact => 24.0,
                KitDensity::Normal => 32.0,
                KitDensity::Roomy => 40.0,
            };
            let stack = Stack::column(0.0)
                .width(LengthSpec::Px(default_side))
                .height(LengthSpec::Px(default_side))
                .with_layout(move |l| {
                    apply_kit_layout_safety(l, &nl, [0.0; 4], None, None, None, None);
                })
                .painter(RingPainter {
                    progress: frac,
                    thickness,
                    track: track_col,
                    fill: fill_col,
                });
            let mut el = widget(stack);
            if let Some(k) = props.id.as_deref() {
                el = el.key(k.to_owned());
            }
            if let Some(reader) = props.reactive.as_ref()
                && (reader.has_dynamic(&[
                    "progress", "value", "max", "max_bind", "max-bind", "variant",
                ]) || reader.needs_accent())
            {
                let reader = reader.clone();
                let ctx_ring = ctx.clone();
                let static_val = raw_val;
                let static_max = props.max;
                let static_var = props.variant.clone();
                let density = props.density;
                el = el.bind(move |s: &mut Stack| {
                    let next_frac = compute_frac(&reader, static_val, static_max);
                    let variant = reader.text("variant").or_else(|| static_var.clone());
                    let mut ctx_eval = ctx_ring.clone();
                    if reader.needs_accent() {
                        ctx_eval.dynamic_accent = reader.accent();
                    }
                    let res = ctx_eval.resolve_component(
                        KitComponent::NanaProgress,
                        density,
                        variant.as_deref(),
                    );
                    let track_rgba = ctx_eval.resolve_color(res.surface.color);
                    let fill_rgba = match variant.as_deref().and_then(KitVariant::parse) {
                        Some(KitVariant::Warning | KitVariant::Danger | KitVariant::Muted) => {
                            variant_accent_color(&ctx_eval, variant.as_deref())
                        }
                        _ => ctx_eval
                            .ds
                            .resolve_surface(&SurfaceRole::Fill)
                            .map(|f| ctx_eval.resolve_color(f.color))
                            .unwrap_or_else(|| variant_accent_color(&ctx_eval, variant.as_deref())),
                    };
                    *s = s.clone().painter(RingPainter {
                        progress: next_frac,
                        thickness,
                        track: c(track_rgba),
                        fill: c(fill_rgba),
                    });
                });
            }
            el.into_any()
        }
    }
}

/// 6. `NanaDivider`: horizontal or vertical rule. Paints the component
///    surface (colour or gradient, border, shadows) and its decor, so a skin can
///    fade the rule out or hang an ornament on it.
pub fn render_nana_divider(ctx: &KitContext, props: &KitProps, slots: KitSlots) -> AnyView {
    let mut resolved = ctx.resolve_component(
        KitComponent::NanaDivider,
        props.density,
        props.variant.as_deref(),
    );
    let thickness = props
        .thickness
        .or(resolved.min_height)
        .unwrap_or(1.0)
        .max(0.5);
    let vertical = props.vertical;
    if vertical {
        if let Some(grad) = &mut resolved.surface.shape.gradient
            && ((grad.angle - 90.0).abs() < 5.0 || (grad.angle - 270.0).abs() < 5.0)
        {
            grad.angle = 180.0;
        }
        // Horizontal center text strips (like `───`) would poke sideways across
        // a vertical divider; keep only compact marks that stay near the rule.
        resolved.surface.decor.retain(|d| {
            let wide_text = !d.text.is_empty()
                && matches!(d.size[0], nanatype_template::Len::Px(w) if w > thickness * 4.0);
            !wide_text
        });
    }
    let surf = surface_from_spec(ctx, &resolved.surface);
    let nl = props.layout.clone();

    let stack = surf.stack(Stack::column(0.0)).with_layout(move |l| {
        l.position = PositionSpec::Relative;
        l.padding = Default::default();
        if vertical {
            l.width = Some(LengthSpec::Px(thickness));
            l.height = Some(LengthSpec::Fill);
        } else {
            l.width = Some(LengthSpec::Fill);
            l.height = Some(LengthSpec::Px(thickness));
        }
        l.overflow_x = OverflowSpec::Visible;
        l.overflow_y = OverflowSpec::Visible;
        apply_kit_layout_safety(l, &nl, [0.0; 4], None, None, None, None);
    });
    let mut children = decor_overlay_views(ctx, &resolved.surface, DecorLayer::Below);
    children.extend(shader_overlay_views(ctx, &resolved.surface, &surf, false));
    children.extend(shader_overlay_views(ctx, &resolved.surface, &surf, true));
    children.extend(decor_overlay_views(
        ctx,
        &resolved.surface,
        DecorLayer::Above,
    ));
    if let Some(extra) = wrap_decor_slot(slots.decor) {
        children.push(extra);
    }
    attach_id_and_children(stack, props.id.as_deref(), children)
}

/// 7. `NanaAvatar`: circular/rounded avatar with image & initial fallback,
///    reusing [`asset_avatar_with_fg`] when a [`Stage`] is mounted.
pub fn render_nana_avatar(ctx: &KitContext, props: &KitProps, slots: KitSlots) -> AnyView {
    let resolved = ctx.resolve_component(
        KitComponent::NanaAvatar,
        props.density,
        props.variant.as_deref(),
    );
    let default_side = match props.density {
        KitDensity::Compact => 28.0,
        KitDensity::Normal => 36.0,
        KitDensity::Roomy => 48.0,
    };
    let side = props.size.unwrap_or(default_side).max(8.0);
    let name = props
        .avatar_name
        .as_deref()
        .or(props.title.as_deref())
        .or(props.label.as_deref())
        .unwrap_or("");
    let accent_rgba = ctx.resolve_color(resolved.surface.color);
    let accent = c(accent_rgba);
    let fg_rgba = {
        let on_accent = ctx.resolve_color(ThemeColor::TextOnAccent);
        let lum_bg = accent_rgba.luminance();
        let lum_fg = on_accent.luminance();
        let (hi, lo) = if lum_bg > lum_fg {
            (lum_bg, lum_fg)
        } else {
            (lum_fg, lum_bg)
        };
        if (hi + 0.05) / (lo + 0.05) >= 3.0 {
            c(on_accent)
        } else if lum_bg > 0.42 {
            [24.0 / 255.0, 24.0 / 255.0, 28.0 / 255.0, 1.0]
        } else {
            [1.0; 4]
        }
    };
    let nl = props.layout.clone();
    let has_custom_bounds = nl.width.is_some()
        || nl.height.is_some()
        || nl.position != nanatype_template::PositionMode::Flow
        || nl.margin.is_some();

    let below_decor = decor_overlay_views(ctx, &resolved.surface, DecorLayer::Below);
    let above_decor = decor_overlay_views(ctx, &resolved.surface, DecorLayer::Above);
    let has_decor = !below_decor.is_empty() || !above_decor.is_empty() || !slots.decor.is_empty();
    let dynamic_avatar = props.reactive.as_ref().is_some_and(|r| {
        r.has_dynamic(&[
            "avatar",
            "avatar_url",
            "src",
            "avatar_name",
            "name",
            "title",
            "label",
        ]) || r.needs_accent()
    });
    let ring = avatar_ring(ctx, &resolved.surface);
    let inner = if let Some(stage) = ctx.stage {
        if !dynamic_avatar
            && nl.width.is_none()
            && nl.height.is_none()
            && resolved.surface.radius >= 999.0
        {
            let av =
                asset_avatar_with_fg(stage, props.avatar_url.clone(), name, side, accent, fg_rgba);
            if !has_custom_bounds && props.id.is_none() && ring.is_none() && !has_decor {
                return av;
            }
            let stack = Stack::row(0.0).with_layout(move |l| {
                l.position = PositionSpec::Relative;
                l.flex_shrink = Some(0.0);
                l.overflow_x = OverflowSpec::Visible;
                l.overflow_y = OverflowSpec::Visible;
                apply_kit_layout_safety(l, &nl, [0.0; 4], None, None, None, None);
            });
            let mut children = Vec::new();
            children.extend(below_decor);
            children.push(av);
            children.extend(ring);
            children.extend(above_decor);
            if let Some(extra) = wrap_decor_slot(slots.decor) {
                children.push(extra);
            }
            return attach_id_and_children(stack, props.id.as_deref(), children);
        }
        if dynamic_avatar && let Some(reader) = props.reactive.as_ref() {
            let reader = reader.clone();
            let radius = resolved.surface.radius;
            widget(
                super::super::kit::corner(Stack::row(0.0), radius).with_layout(move |l| {
                    l.position = PositionSpec::Absolute;
                    l.offset_left = Some(LengthSpec::Px(0.0));
                    l.offset_top = Some(LengthSpec::Px(0.0));
                    l.offset_right = Some(LengthSpec::Px(0.0));
                    l.offset_bottom = Some(LengthSpec::Px(0.0));
                    l.pointer_events = Some(PointerEventsSpec::None);
                }),
            )
            .bind(move |s: &mut Stack| {
                let raw = reader.first_text(&["avatar", "avatar_url", "src"]);
                let url = raw.filter(|s| !s.is_empty()).and_then(|a| {
                    stage
                        .display
                        .asset_urls
                        .with(|u| u.get(&a).cloned())
                        .or_else(|| {
                            if a.starts_with("blob:") {
                                None
                            } else if a.contains("://") || a.starts_with("data:") {
                                Some(a)
                            } else {
                                crate::media::url(std::path::Path::new(&a), None)
                            }
                        })
                });
                let image =
                    url.map(|u| BackgroundImage::url_with_fit(u, BackgroundImageFit::Cover));
                s.layout_mut().paint.background_layers = image.into_iter().collect();
            })
            .into_any()
        } else {
            reactive_picture(stage, props.avatar_url.clone(), resolved.surface.radius)
        }
    } else {
        widget(Stack::row(0.0).with_layout(|l| {
            l.position = PositionSpec::Absolute;
            l.offset_left = Some(LengthSpec::Px(0.0));
            l.offset_top = Some(LengthSpec::Px(0.0));
            l.offset_right = Some(LengthSpec::Px(0.0));
            l.offset_bottom = Some(LengthSpec::Px(0.0));
            l.pointer_events = Some(PointerEventsSpec::None);
        }))
        .into_any()
    };

    let initial: String = name.chars().next().map(String::from).unwrap_or_default();
    let mut initial_style = ctx.text_style(
        &resolved.heading,
        Some((side * 0.48).round().max(10.0)),
        None,
    );
    Arc::make_mut(&mut initial_style.layout).paint_colors.color =
        Some(nana_ui_core::PaintColor::srgb(fg_rgba));

    let url = props.avatar_url.as_ref().and_then(|raw| {
        ctx.urls
            .get(raw)
            .cloned()
            .or_else(|| (raw.contains("://") || raw.starts_with("data:")).then(|| raw.clone()))
    });

    // Clip picture and initial inside an inner box so outer glow/shadows on
    // `avatar_ring` and surface decor are never clipped on non-circular avatars.
    let picture_box = Stack::row(0.0)
        .width(LengthSpec::Fill)
        .height(LengthSpec::Fill)
        .align(AlignSpec::Center)
        .justify(JustifySpec::Center)
        .with_layout(move |l| {
            l.position = PositionSpec::Relative;
            l.border_radius = Some(resolved.surface.radius);
            l.overflow_x = OverflowSpec::Hidden;
            l.overflow_y = OverflowSpec::Hidden;
            l.paint_colors.background = Some(nana_ui_core::PaintColor::srgb(accent));
            if ctx.stage.is_none()
                && let Some(u) = &url
            {
                l.paint.background_layers = vec![BackgroundImage::url_with_fit(
                    u.clone(),
                    BackgroundImageFit::Cover,
                )];
            }
        });
    let mut initial_el = widget(Text::new(initial).decorative().style(initial_style));
    if dynamic_avatar && let Some(reader) = props.reactive.as_ref() {
        let reader = reader.clone();
        initial_el = initial_el.bind(move |t: &mut Text| {
            let next_name = reader
                .first_text(&["avatar_name", "name", "title", "label"])
                .unwrap_or_default();
            let next_initial: String = next_name
                .chars()
                .next()
                .map(String::from)
                .unwrap_or_default();
            if t.value != next_initial {
                t.value = next_initial;
            }
        });
    }
    let pic_children: Vec<AnyView> = if ctx.stage.is_some() {
        vec![initial_el.into_any(), inner]
    } else {
        vec![initial_el.into_any()]
    };
    let pic_el = widget(picture_box).children(pic_children).into_any();

    let outer = Stack::row(0.0)
        .width(LengthSpec::Px(side))
        .height(LengthSpec::Px(side))
        .with_layout(move |l| {
            l.position = PositionSpec::Relative;
            l.flex_shrink = Some(0.0);
            l.overflow_x = OverflowSpec::Visible;
            l.overflow_y = OverflowSpec::Visible;
            apply_kit_layout_safety(l, &nl, [0.0; 4], None, None, None, None);
        });
    let mut children = Vec::new();
    children.extend(below_decor);
    children.push(pic_el);
    children.extend(ring);
    children.extend(above_decor);
    if let Some(extra) = wrap_decor_slot(slots.decor) {
        children.push(extra);
    }
    attach_id_and_children(outer, props.id.as_deref(), children)
}

/// The avatar surface's border, glow and shadows as a ring laid over the
/// picture (so the picture keeps its size), or `None` when it has none.
fn avatar_ring(ctx: &KitContext, spec: &SurfaceSpec) -> Option<AnyView> {
    let border = ctx.resolve_color(spec.border_color);
    let has_border = spec.border_width > 0.0 && border.a > 0;
    if !has_border && spec.shape.shadows.is_empty() {
        return None;
    }
    let ring_spec = SurfaceSpec {
        color: ThemeColor::Rgba(Rgba8::TRANSPARENT),
        padding: nanatype_template::Edges::ZERO,
        frame: None,
        decor: Vec::new(),
        shader_effects: Vec::new(),
        ..spec.clone()
    };
    let surf = surface_from_spec(ctx, &ring_spec);
    Some(
        widget(surf.stack(Stack::row(0.0)).with_layout(|l| {
            l.position = PositionSpec::Absolute;
            l.offset_left = Some(LengthSpec::Px(0.0));
            l.offset_top = Some(LengthSpec::Px(0.0));
            l.offset_right = Some(LengthSpec::Px(0.0));
            l.offset_bottom = Some(LengthSpec::Px(0.0));
            l.padding = Default::default();
            l.pointer_events = Some(PointerEventsSpec::None);
        }))
        .into_any(),
    )
}

/// 8. `NanaHeader`: composite header with `#leading`, `#title`/`#subtitle`, and `#trailing`.
pub fn render_nana_header(ctx: &KitContext, props: &KitProps, slots: KitSlots) -> AnyView {
    let resolved = ctx.resolve_component(
        KitComponent::NanaHeader,
        props.density,
        props.variant.as_deref(),
    );
    let mut row_children = Vec::new();
    if let Some(leading) = slots.leading {
        row_children.push(leading);
    }

    let mut title_col = Vec::new();
    if let Some(title_view) = slots.title {
        title_col.push(title_view);
    } else if let Some(title) = &props.title {
        title_col.push(reactive_text_leaf(
            ctx,
            KitComponent::NanaHeader,
            KitTextRole::Heading,
            title.clone(),
            true,
            false,
            props,
            &["title"],
        ));
    }
    if let Some(sub_view) = slots.subtitle {
        title_col.push(sub_view);
    } else if let Some(sub) = &props.subtitle {
        title_col.push(reactive_text_leaf(
            ctx,
            KitComponent::NanaHeader,
            KitTextRole::Meta,
            sub.clone(),
            true,
            false,
            props,
            &["subtitle"],
        ));
    }
    title_col.extend(slots.default);

    row_children.push(
        widget(Stack::column(resolved.item_gap).with_layout(|l| {
            l.flex_grow = Some(1.0);
            l.flex_shrink = Some(1.0);
            l.min_width = Some(LengthSpec::Px(0.0));
            l.overflow_x = OverflowSpec::Hidden;
        }))
        .children(title_col)
        .into_any(),
    );

    if let Some(trailing) = slots.trailing {
        row_children.push(trailing);
    }

    let stack = Stack::row(resolved.gap)
        .align(AlignSpec::Center)
        .justify(JustifySpec::SpaceBetween)
        .with_layout(|l| {
            l.width = Some(LengthSpec::Fill);
        });
    build_surface_container(
        ctx,
        KitComponent::NanaHeader,
        &resolved,
        stack,
        props,
        slots.decor,
        row_children,
    )
}

/// 9. `NanaListItem`: composite list row with `#leading`, title/subtitle/`#default`, `#trailing`.
pub fn render_nana_list_item(ctx: &KitContext, props: &KitProps, slots: KitSlots) -> AnyView {
    let mut resolved = ctx.resolve_component(
        KitComponent::NanaListItem,
        props.density,
        props.variant.as_deref(),
    );
    if props.active {
        resolved.surface.border_color = ThemeColor::Accent;
        resolved.surface.border_width = resolved.surface.border_width.max(1.0);
    }
    let mut row_children = Vec::new();
    if let Some(leading) = slots.leading {
        row_children.push(leading);
    }

    let mut center_col = Vec::new();
    if let Some(title_view) = slots.title {
        center_col.push(title_view);
    } else if let Some(title) = &props.title {
        center_col.push(reactive_text_leaf(
            ctx,
            KitComponent::NanaListItem,
            KitTextRole::Heading,
            title.clone(),
            true,
            false,
            props,
            &["title"],
        ));
    }
    if let Some(sub_view) = slots.subtitle {
        center_col.push(sub_view);
    } else if let Some(sub) = &props.subtitle {
        center_col.push(reactive_text_leaf(
            ctx,
            KitComponent::NanaListItem,
            KitTextRole::Meta,
            sub.clone(),
            true,
            false,
            props,
            &["subtitle"],
        ));
    }
    center_col.extend(slots.default);

    row_children.push(
        widget(Stack::column(resolved.item_gap).with_layout(|l| {
            l.flex_grow = Some(1.0);
            l.flex_shrink = Some(1.0);
            l.min_width = Some(LengthSpec::Px(0.0));
        }))
        .children(center_col)
        .into_any(),
    );

    if let Some(trailing) = slots.trailing {
        row_children.push(trailing);
    }

    let stack = Stack::row(resolved.gap)
        .align(AlignSpec::Center)
        .with_layout(|l| {
            l.width = Some(LengthSpec::Fill);
        });
    build_surface_container(
        ctx,
        KitComponent::NanaListItem,
        &resolved,
        stack,
        props,
        slots.decor,
        row_children,
    )
}

/// 10. `NanaAlert`: composite callout/alert banner with tone stripe, `#leading`, `#title`, `#default`, `#trailing`.
pub fn render_nana_alert(ctx: &KitContext, props: &KitProps, slots: KitSlots) -> AnyView {
    let resolved = ctx.resolve_component(
        KitComponent::NanaAlert,
        props.density,
        props.variant.as_deref(),
    );
    let stripe_color = variant_accent_color(ctx, props.variant.as_deref());
    let stripe_radius = resolved.surface.radius.min(2.0);
    let mut stripe_el = widget(Stack::column(0.0).with_layout(move |l| {
        l.width = Some(LengthSpec::Px(3.0));
        l.align_self = Some(AlignSpec::Stretch);
        l.min_height = Some(LengthSpec::Px(16.0));
        l.flex_shrink = Some(0.0);
        l.border_radius = Some(stripe_radius);
        l.paint_colors.background = Some(nana_ui_core::PaintColor::srgb(c(stripe_color)));
    }));
    if let Some(reader) = props.reactive.as_ref()
        && (reader.has_dynamic(&["variant"]) || reader.needs_accent())
    {
        let reader = reader.clone();
        let ctx_stripe = ctx.clone();
        let static_var = props.variant.clone();
        stripe_el = stripe_el.bind(move |s: &mut Stack| {
            let variant = reader.text("variant").or_else(|| static_var.clone());
            let mut ctx_eval = ctx_stripe.clone();
            if reader.needs_accent() {
                ctx_eval.dynamic_accent = reader.accent();
            }
            let col = variant_accent_color(&ctx_eval, variant.as_deref());
            restyle(s, |l| {
                l.paint_colors.background = Some(nana_ui_core::PaintColor::srgb(c(col)));
            });
        });
    }
    let stripe = stripe_el.into_any();

    let mut row_children = vec![stripe];
    if let Some(leading) = slots.leading {
        row_children.push(leading);
    }

    let mut body_col = Vec::new();
    if let Some(title_view) = slots.title {
        body_col.push(title_view);
    } else if let Some(title) = &props.title {
        body_col.push(reactive_text_leaf(
            ctx,
            KitComponent::NanaAlert,
            KitTextRole::Heading,
            title.clone(),
            true,
            false,
            props,
            &["title"],
        ));
    }
    if let Some(text) = &props.text {
        body_col.push(reactive_text_leaf(
            ctx,
            KitComponent::NanaAlert,
            KitTextRole::Body,
            text.clone(),
            false,
            false,
            props,
            &["text"],
        ));
    }
    body_col.extend(slots.default);

    row_children.push(
        widget(Stack::column(resolved.item_gap).with_layout(|l| {
            l.flex_grow = Some(1.0);
            l.flex_shrink = Some(1.0);
            l.min_width = Some(LengthSpec::Px(0.0));
        }))
        .children(body_col)
        .into_any(),
    );

    if let Some(trailing) = slots.trailing {
        row_children.push(trailing);
    }

    let stack = Stack::row(resolved.gap)
        .align(AlignSpec::Center)
        .with_layout(|l| {
            l.width = Some(LengthSpec::Fill);
        });
    build_surface_container(
        ctx,
        KitComponent::NanaAlert,
        &resolved,
        stack,
        props,
        slots.decor,
        row_children,
    )
}

/// 11. `NanaStat`: composite metric/KPI display using tabular figures (`tnum`).
pub fn render_nana_stat(ctx: &KitContext, props: &KitProps, slots: KitSlots) -> AnyView {
    let resolved = ctx.resolve_component(
        KitComponent::NanaStat,
        props.density,
        props.variant.as_deref(),
    );
    let mut children = Vec::new();
    if let Some(title_view) = slots.title {
        children.push(title_view);
    } else if let Some(label) = props.label.as_ref().or(props.title.as_ref()) {
        children.push(reactive_text_leaf(
            ctx,
            KitComponent::NanaStat,
            KitTextRole::Meta,
            label.clone(),
            true,
            false,
            props,
            &["label", "title"],
        ));
    }

    let mut val_row = Vec::new();
    if let Some(val) = &props.value {
        val_row.push(reactive_text_leaf(
            ctx,
            KitComponent::NanaStat,
            KitTextRole::Heading,
            val.clone(),
            true,
            true,
            props,
            &["value"],
        ));
    }
    if let Some(delta) = &props.delta {
        val_row.push(reactive_text_leaf(
            ctx,
            KitComponent::NanaStat,
            KitTextRole::Meta,
            delta.clone(),
            true,
            true,
            props,
            &["delta"],
        ));
    }
    if let Some(trailing) = slots.trailing {
        val_row.push(trailing);
    }
    if !val_row.is_empty() {
        children.push(
            widget(
                Stack::row(resolved.item_gap)
                    .align(AlignSpec::End)
                    .with_layout(|l| l.min_width = Some(LengthSpec::Px(0.0))),
            )
            .children(val_row)
            .into_any(),
        );
    }
    children.extend(slots.default);

    let stack = Stack::column(resolved.gap);
    build_surface_container(
        ctx,
        KitComponent::NanaStat,
        &resolved,
        stack,
        props,
        slots.decor,
        children,
    )
}

/// 12. `NanaDialogue`: specialized primitive delegating to the host's authoritative
///     [`dialogue`] module without duplicating layout/typewriter/shader logic.
pub fn render_nana_dialogue(ctx: &KitContext, props: &KitProps, slots: KitSlots) -> AnyView {
    let nl = props.layout.clone();
    let wrap_bounds = |inner: AnyView| -> AnyView {
        if nl == NodeLayout::default() && props.id.is_none() {
            return inner;
        }
        let stack = Stack::fill_column(0.0).with_layout(move |l| {
            l.min_width = Some(LengthSpec::Px(0.0));
            l.min_height = Some(LengthSpec::Px(0.0));
            l.overflow_x = OverflowSpec::Visible;
            l.overflow_y = OverflowSpec::Visible;
            l.position = PositionSpec::Relative;
            apply_kit_layout_safety(l, &nl, [0.0; 4], None, None, None, None);
        });
        attach_id_and_children(stack, props.id.as_deref(), inner)
    };

    let host_frame = ctx
        .stage
        .map(|stage| dialogue::dialogue_box(stage, ctx.dialogue_source));
    if let Some(frame) = host_frame {
        let has_extra =
            slots.title.is_some() || !slots.default.is_empty() || !slots.decor.is_empty();
        if !has_extra {
            return wrap_bounds(frame);
        }
        let mut children = Vec::new();
        if let Some(t) = slots.title {
            children.push(t);
        }
        children.push(frame);
        children.extend(slots.default);
        if let Some(extra_decor) = wrap_decor_slot(slots.decor) {
            children.push(extra_decor);
        }
        let stack = Stack::column(0.0).with_layout(|l| {
            l.position = PositionSpec::Relative;
        });
        return wrap_bounds(attach_id_and_children(stack, None, children));
    }

    // Static fallback when mounted without a live Stage (e.g. isolated unit render).
    let resolved = ctx.resolve_component(
        KitComponent::NanaFrame,
        props.density,
        props.variant.as_deref(),
    );
    let mut children = Vec::new();
    if let Some(t) = slots.title {
        children.push(t);
    } else if let Some(title) = &props.title {
        children.push(single_line_text(
            title.clone(),
            ctx.text_style(&resolved.heading, None, None),
            true,
        ));
    }
    if !slots.default.is_empty() {
        children.extend(slots.default);
    } else if let Some(text) = &props.text {
        children.push(single_line_text(
            text.clone(),
            ctx.text_style(&resolved.body, None, None),
            false,
        ));
    }
    build_surface_container(
        ctx,
        KitComponent::NanaFrame,
        &resolved,
        Stack::column(resolved.gap),
        props,
        slots.decor,
        children,
    )
}

static NEXT_CANVAS_PAINTER_REV: AtomicU64 = AtomicU64::new(1);

enum CanvasPainterSource {
    Static(Vec<DrawCommand>),
    Reactive {
        _signal: Signal<Arc<nanatype_plugins::CanvasBuffer>>,
        buffer: Arc<nanatype_plugins::CanvasBuffer>,
    },
}

struct KitCanvasPainter {
    source: CanvasPainterSource,
    padding: [f32; 4],
    radius: f32,
    key: u64,
}

impl KitCanvasPainter {
    fn from_static(draw: Vec<DrawCommand>, padding: [f32; 4], radius: f32) -> Self {
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        padding.map(f32::to_bits).hash(&mut hash);
        radius.to_bits().hash(&mut hash);
        for cmd in &draw {
            std::mem::discriminant(cmd).hash(&mut hash);
            match cmd {
                DrawCommand::Clear { color } => {
                    color.hash(&mut hash);
                }
                DrawCommand::Rect { rect, color } => {
                    rect.map(f32::to_bits).hash(&mut hash);
                    color.hash(&mut hash);
                }
                DrawCommand::RoundRect {
                    rect,
                    radius,
                    color,
                } => {
                    rect.map(f32::to_bits).hash(&mut hash);
                    radius.to_bits().hash(&mut hash);
                    color.hash(&mut hash);
                }
                DrawCommand::Circle {
                    center,
                    radius,
                    color,
                } => {
                    center.map(f32::to_bits).hash(&mut hash);
                    radius.to_bits().hash(&mut hash);
                    color.hash(&mut hash);
                }
                DrawCommand::Line {
                    from,
                    to,
                    width,
                    color,
                } => {
                    from.map(f32::to_bits).hash(&mut hash);
                    to.map(f32::to_bits).hash(&mut hash);
                    width.to_bits().hash(&mut hash);
                    color.hash(&mut hash);
                }
                DrawCommand::Polyline {
                    points,
                    color,
                    closed,
                    width,
                } => {
                    points.len().hash(&mut hash);
                    for p in points {
                        p.map(f32::to_bits).hash(&mut hash);
                    }
                    color.hash(&mut hash);
                    closed.hash(&mut hash);
                    width.to_bits().hash(&mut hash);
                }
                DrawCommand::Text {
                    pos,
                    text,
                    color,
                    size,
                } => {
                    pos.map(f32::to_bits).hash(&mut hash);
                    text.hash(&mut hash);
                    color.hash(&mut hash);
                    size.to_bits().hash(&mut hash);
                }
            }
        }
        Self {
            source: CanvasPainterSource::Static(draw),
            padding,
            radius,
            key: hash.finish(),
        }
    }

    fn from_signal(
        signal: Signal<Arc<nanatype_plugins::CanvasBuffer>>,
        buffer: Arc<nanatype_plugins::CanvasBuffer>,
        padding: [f32; 4],
        radius: f32,
        revision: u64,
    ) -> Self {
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        padding.map(f32::to_bits).hash(&mut hash);
        radius.to_bits().hash(&mut hash);
        revision.hash(&mut hash);
        Self {
            source: CanvasPainterSource::Reactive {
                _signal: signal,
                buffer,
            },
            padding,
            radius,
            key: hash.finish(),
        }
    }

    fn commands(&self) -> &[DrawCommand] {
        match &self.source {
            CanvasPainterSource::Static(cmds) => cmds.as_slice(),
            CanvasPainterSource::Reactive { buffer, .. } => buffer.commands.as_slice(),
        }
    }
}

fn rgba8_to_f32(color: [u8; 4]) -> [f32; 4] {
    color.map(|ch| f32::from(ch) / 255.0)
}

impl Painter for KitCanvasPainter {
    fn paint(&self, cx: &mut PaintContext<'_>) {
        let b = cx.bounds();
        let [pl, pt, pr, pb] = self.padding;
        let cx_x = b.x + pl;
        let cx_y = b.y + pt;
        let inner_w = (b.width - pl - pr).max(1.0);
        let inner_h = (b.height - pt - pb).max(1.0);
        let mut clip = PaintPath::new();
        let r = self.radius.clamp(0.0, (inner_w * 0.5).min(inner_h * 0.5));
        if r > 0.5 {
            let k = r * 0.552_284_8;
            let (x0, y0, x1, y1) = (cx_x, cx_y, cx_x + inner_w, cx_y + inner_h);
            clip.move_to(x0 + r, y0);
            clip.line_to(x1 - r, y0);
            clip.cubic_to(x1 - r + k, y0, x1, y0 + r - k, x1, y0 + r);
            clip.line_to(x1, y1 - r);
            clip.cubic_to(x1, y1 - r + k, x1 - r + k, y1, x1 - r, y1);
            clip.line_to(x0 + r, y1);
            clip.cubic_to(x0 + r - k, y1, x0, y1 - r + k, x0, y1 - r);
            clip.line_to(x0, y0 + r);
            clip.cubic_to(x0, y0 + r - k, x0 + r - k, y0, x0 + r, y0);
        } else {
            clip.move_to(cx_x, cx_y);
            clip.line_to(cx_x + inner_w, cx_y);
            clip.line_to(cx_x + inner_w, cx_y + inner_h);
            clip.line_to(cx_x, cx_y + inner_h);
        }
        clip.close();

        cx.save();
        cx.push_clip(&clip);
        cx.translate(cx_x, cx_y);
        for cmd in self.commands() {
            match cmd {
                DrawCommand::Clear { color } => {
                    cx.rounded_rect(
                        LayoutBox {
                            x: 0.0,
                            y: 0.0,
                            width: inner_w,
                            height: inner_h,
                        },
                        0.0,
                        BoxPaint::fill(rgba8_to_f32(*color)),
                    );
                }
                DrawCommand::Rect { rect, color } => {
                    cx.rounded_rect(
                        LayoutBox {
                            x: rect[0],
                            y: rect[1],
                            width: rect[2],
                            height: rect[3],
                        },
                        0.0,
                        BoxPaint::fill(rgba8_to_f32(*color)),
                    );
                }
                DrawCommand::RoundRect {
                    rect,
                    radius,
                    color,
                } => {
                    cx.rounded_rect(
                        LayoutBox {
                            x: rect[0],
                            y: rect[1],
                            width: rect[2],
                            height: rect[3],
                        },
                        *radius,
                        BoxPaint::fill(rgba8_to_f32(*color)),
                    );
                }
                DrawCommand::Circle {
                    center,
                    radius,
                    color,
                } => {
                    if *radius > 0.0 {
                        let r = *radius;
                        cx.rounded_rect(
                            LayoutBox {
                                x: center[0] - r,
                                y: center[1] - r,
                                width: r * 2.0,
                                height: r * 2.0,
                            },
                            r,
                            BoxPaint::fill(rgba8_to_f32(*color)),
                        );
                    }
                }
                DrawCommand::Line {
                    from,
                    to,
                    width,
                    color,
                } => {
                    let mut path = PaintPath::new();
                    path.move_to(from[0], from[1]);
                    path.line_to(to[0], to[1]);
                    cx.stroke_path(&path, width.max(1.0), rgba8_to_f32(*color));
                }
                DrawCommand::Polyline {
                    points,
                    color,
                    closed,
                    width,
                } => {
                    let mut path = PaintPath::new();
                    if let Some(first) = points.first() {
                        path.move_to(first[0], first[1]);
                        for p in &points[1..] {
                            path.line_to(p[0], p[1]);
                        }
                    }
                    if *closed {
                        path.close();
                    }
                    let rgba = rgba8_to_f32(*color);
                    if *width > 0.0 {
                        cx.stroke_path(&path, *width, rgba);
                    } else {
                        cx.fill_path(&path, rgba);
                    }
                }
                DrawCommand::Text {
                    pos,
                    text,
                    color,
                    size,
                } => {
                    if !text.is_empty() {
                        let mut pt = PaintText::new(text.as_str())
                            .color(rgba8_to_f32(*color))
                            .align(TextHorizontalAlignment::Start, TextVerticalAlignment::Top);
                        if *size > 0.0 {
                            pt = pt.size(*size);
                        }
                        cx.text(
                            LayoutBox {
                                x: pos[0],
                                y: pos[1],
                                width: (inner_w - pos[0]).max(1.0),
                                height: (inner_h - pos[1]).max(1.0),
                            },
                            pt,
                        );
                    }
                }
            }
        }
        cx.pop_clip();
        cx.restore();
    }

    fn paint_key(&self) -> u64 {
        self.key
    }
}

/// 13. `NanaLog`: specialized primitive delegating to the host's authoritative
///     [`history`] module.
pub fn render_nana_log(ctx: &KitContext, props: &KitProps, slots: KitSlots) -> AnyView {
    let nl = props.layout.clone();
    let host_frame = ctx.stage.map(|stage| {
        let log_stage = if props.feed.as_deref() == Some("danmaku") {
            stage.danmaku_log()
        } else {
            stage
        };
        super::super::history::history_window_with(log_stage, true, || {
            widget(Stack::column(0.0)).into_any()
        })
        .into_any()
    });
    if let Some(frame) = host_frame {
        let has_decor = !slots.decor.is_empty();
        if nl == NodeLayout::default() && props.id.is_none() && !has_decor {
            return frame;
        }
        let stack = Stack::fill_column(0.0).with_layout(move |l| {
            l.min_width = Some(LengthSpec::Px(0.0));
            l.min_height = Some(LengthSpec::Px(0.0));
            l.overflow_x = OverflowSpec::Visible;
            l.overflow_y = OverflowSpec::Visible;
            l.position = PositionSpec::Relative;
            apply_kit_layout_safety(l, &nl, [0.0; 4], None, None, None, None);
        });
        let mut children = vec![frame];
        if let Some(extra) = wrap_decor_slot(slots.decor) {
            children.push(extra);
        }
        return attach_id_and_children(stack, props.id.as_deref(), children);
    }

    // Static fallback when mounted without a live Stage (e.g. isolated unit render).
    let resolved = ctx.resolve_component(
        KitComponent::NanaPanel,
        props.density,
        props.variant.as_deref(),
    );
    let mut children = Vec::new();
    if let Some(t) = slots.title {
        children.push(t);
    } else if let Some(title) = &props.title {
        children.push(single_line_text(
            title.clone(),
            ctx.text_style(&resolved.heading, None, None),
            true,
        ));
    }
    if !slots.default.is_empty() {
        children.extend(slots.default);
    } else if let Some(text) = &props.text {
        children.push(single_line_text(
            text.clone(),
            ctx.text_style(&resolved.body, None, None),
            false,
        ));
    }
    build_surface_container(
        ctx,
        KitComponent::NanaPanel,
        &resolved,
        Stack::column(resolved.gap),
        props,
        slots.decor,
        children,
    )
}

/// 14. `NanaCanvas`: bounded 2D drawing surface clipped to caller dimensions.
pub fn render_nana_canvas(ctx: &KitContext, props: &KitProps, slots: KitSlots) -> AnyView {
    let resolved = ctx.resolve_component(
        KitComponent::NanaCanvas,
        props.density,
        props.variant.as_deref(),
    );
    let surf = surface_from_spec(ctx, &resolved.surface);
    let below_decor = decor_overlay_views(ctx, &resolved.surface, DecorLayer::Below);
    let above_decor = decor_overlay_views(ctx, &resolved.surface, DecorLayer::Above);
    let below_shaders = shader_overlay_views(ctx, &resolved.surface, &surf, false);
    let above_shaders = shader_overlay_views(ctx, &resolved.surface, &surf, true);
    let clearance = decor_clearance(&resolved.surface.decor);
    let nl = props.layout.clone();
    let base_pad = nl.padding.unwrap_or(resolved.padding).to_ltrb();
    let pad = [
        base_pad[0].max(clearance[0]),
        base_pad[1].max(clearance[1]),
        base_pad[2].max(clearance[2]),
        base_pad[3].max(clearance[3]),
    ];
    let mut stack = surf.stack(Stack::column(0.0)).with_layout(move |l| {
        l.position = PositionSpec::Relative;
        l.overflow_x = OverflowSpec::Hidden;
        l.overflow_y = OverflowSpec::Hidden;
        if nl.width.is_none() {
            l.width = Some(LengthSpec::Px(64.0));
        }
        if nl.height.is_none() {
            l.height = Some(LengthSpec::Px(32.0));
        }
        apply_kit_layout_safety(
            l,
            &nl,
            pad,
            resolved.min_width,
            resolved.max_width,
            resolved.min_height,
            resolved.max_height,
        );
    });
    if props.canvas_signal.is_none() && !props.draw.is_empty() {
        stack = stack.painter(KitCanvasPainter::from_static(
            props.draw.clone(),
            pad,
            resolved.surface.radius,
        ));
    }
    let mut children = Vec::new();
    children.extend(below_decor);
    children.extend(below_shaders);
    children.extend(slots.default);
    children.extend(above_shaders);
    children.extend(above_decor);
    if let Some(extra) = wrap_decor_slot(slots.decor) {
        children.push(extra);
    }
    let mut el = widget(stack);
    if let Some(k) = &props.id {
        el = el.key(k.clone());
    }
    if let Some(canvas_sig) = props.canvas_signal {
        let last_ptr = AtomicUsize::new(0);
        let rev = AtomicU64::new(0);
        let radius = resolved.surface.radius;
        el = el.bind(move |s: &mut Stack| {
            let buf = canvas_sig.get();
            let ptr = Arc::as_ptr(&buf) as usize;
            let prev = last_ptr.swap(ptr, Ordering::Relaxed);
            let cur_rev = if prev != ptr {
                let next = NEXT_CANVAS_PAINTER_REV.fetch_add(1, Ordering::Relaxed);
                rev.store(next, Ordering::Relaxed);
                next
            } else {
                rev.load(Ordering::Relaxed)
            };
            *s = s.clone().painter(KitCanvasPainter::from_signal(
                canvas_sig, buf, pad, radius, cur_rev,
            ));
        });
    }
    el.children(children).into_any()
}

#[cfg(test)]
mod tests {
    use super::*;
    use nana_ui::runtime::{DocumentId, RuntimeDocument};
    use nana_ui_devtools::agent::RuntimeAgentSession;
    use nanatype_skin::SkinRegistry;

    #[test]
    fn kit_component_names_and_density_variants_parse_cleanly() {
        assert_eq!(KitComponent::ALL.len(), 12);
        for c in KitComponent::ALL {
            assert_eq!(
                KitComponent::from_pascal_case(c.pascal_case_name()),
                Some(c)
            );
            assert_eq!(KitComponent::from_snake_case(c.snake_case_name()), Some(c));
            assert_eq!(KitComponent::parse(c.pascal_case_name()), Some(c));
            assert_eq!(KitComponent::parse(c.snake_case_name()), Some(c));
        }
        assert_eq!(KitDensity::parse("compact"), Some(KitDensity::Compact));
        assert_eq!(KitDensity::parse("normal"), Some(KitDensity::Normal));
        assert_eq!(KitDensity::parse("roomy"), Some(KitDensity::Roomy));
        for v in STANDARD_VARIANTS {
            assert!(KitVariant::parse(v).is_some(), "missing variant {v}");
        }
    }

    #[test]
    fn layout_safety_clamps_padding_and_respects_caller_bounds() {
        let mut l = LayoutStyle::default();
        let nl = NodeLayout {
            width: Some(SizeSpec::Px(20.0)),
            height: Some(SizeSpec::Px(10.0)),
            ..NodeLayout::default()
        };
        apply_kit_layout_safety(
            &mut l,
            &nl,
            [16.0, 12.0, 16.0, 12.0],
            Some(100.0),
            None,
            Some(40.0),
            None,
        );
        assert_eq!(l.width, Some(LengthSpec::Px(20.0)));
        assert_eq!(l.height, Some(LengthSpec::Px(10.0)));
        assert_eq!(l.min_width, Some(LengthSpec::Px(20.0)));
        assert_eq!(l.min_height, Some(LengthSpec::Px(10.0)));
        let (LengthSpec::Px(pl), LengthSpec::Px(pr)) =
            (l.padding_left.unwrap(), l.padding_right.unwrap())
        else {
            panic!("expected px padding");
        };
        assert!((pl + pr - 20.0).abs() < 1e-3);
        let (LengthSpec::Px(pt), LengthSpec::Px(pb)) =
            (l.padding_top.unwrap(), l.padding_bottom.unwrap())
        else {
            panic!("expected px padding");
        };
        assert!((pt + pb - 10.0).abs() < 1e-3);
    }

    #[test]
    fn all_14_skin_kit_components_render_headlessly_within_bounds() {
        let registry = SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
        let skin = registry.load("nanatype.halo").unwrap().skin;
        let ctx = KitContext::new(skin);

        let id = DocumentId::new(1).unwrap();
        let mut doc = RuntimeDocument::new(id);
        let ctx_render = ctx.clone();
        doc.context_mut()
            .mount_view_root(id, move || {
                render_kit_component(
                    KitComponent::NanaFrame,
                    &ctx_render,
                    &KitProps {
                        id: Some("frame".into()),
                        layout: NodeLayout {
                            width: Some(SizeSpec::Px(440.0)),
                            ..NodeLayout::default()
                        },
                        density: KitDensity::Compact,
                        ..Default::default()
                    },
                    KitSlots {
                        default: vec![
                            render_kit_component(
                                KitComponent::NanaHeader,
                                &ctx_render,
                                &KitProps {
                                    title: Some("Kit Header".into()),
                                    subtitle: Some("Sub".into()),
                                    ..Default::default()
                                },
                                KitSlots {
                                    trailing: Some(render_kit_component(
                                        KitComponent::NanaBadge,
                                        &ctx_render,
                                        &KitProps {
                                            label: Some("LIVE".into()),
                                            variant: Some("accent".into()),
                                            ..Default::default()
                                        },
                                        KitSlots::default(),
                                    )),
                                    ..Default::default()
                                },
                            ),
                            render_kit_component(
                                KitComponent::NanaDivider,
                                &ctx_render,
                                &KitProps::default(),
                                KitSlots::default(),
                            ),
                            render_kit_component(
                                KitComponent::NanaPanel,
                                &ctx_render,
                                &KitProps {
                                    title: Some("Panel Title".into()),
                                    density: KitDensity::Roomy,
                                    ..Default::default()
                                },
                                KitSlots {
                                    default: vec![render_kit_component(
                                        KitComponent::NanaCard,
                                        &ctx_render,
                                        &KitProps {
                                            title: Some("Card Title".into()),
                                            ..Default::default()
                                        },
                                        KitSlots {
                                            default: vec![
                                                render_kit_component(
                                                    KitComponent::NanaListItem,
                                                    &ctx_render,
                                                    &KitProps {
                                                        title: Some("Row Item".into()),
                                                        active: true,
                                                        ..Default::default()
                                                    },
                                                    KitSlots {
                                                        leading: Some(render_kit_component(
                                                            KitComponent::NanaAvatar,
                                                            &ctx_render,
                                                            &KitProps {
                                                                id: Some("avatar".into()),
                                                                avatar_name: Some("Mio".into()),
                                                                ..Default::default()
                                                            },
                                                            KitSlots::default(),
                                                        )),
                                                        ..Default::default()
                                                    },
                                                ),
                                                render_kit_component(
                                                    KitComponent::NanaProgress,
                                                    &ctx_render,
                                                    &KitProps {
                                                        progress: Some(0.65),
                                                        ..Default::default()
                                                    },
                                                    KitSlots::default(),
                                                ),
                                                render_kit_component(
                                                    KitComponent::NanaAlert,
                                                    &ctx_render,
                                                    &KitProps {
                                                        title: Some("Alert!".into()),
                                                        text: Some("Check bounds".into()),
                                                        variant: Some("warning".into()),
                                                        ..Default::default()
                                                    },
                                                    KitSlots::default(),
                                                ),
                                                render_kit_component(
                                                    KitComponent::NanaStat,
                                                    &ctx_render,
                                                    &KitProps {
                                                        label: Some("TOTAL".into()),
                                                        value: Some("420".into()),
                                                        delta: Some("+12%".into()),
                                                        ..Default::default()
                                                    },
                                                    KitSlots::default(),
                                                ),
                                                render_legacy_host_stage(
                                                    LegacyHostStageKind::Dialogue,
                                                    &ctx_render,
                                                    &KitProps {
                                                        text: Some("Dialogue line".into()),
                                                        ..Default::default()
                                                    },
                                                    KitSlots::default(),
                                                ),
                                                render_legacy_host_stage(
                                                    LegacyHostStageKind::Log,
                                                    &ctx_render,
                                                    &KitProps {
                                                        title: Some("Log title".into()),
                                                        text: Some("Log row".into()),
                                                        ..Default::default()
                                                    },
                                                    KitSlots::default(),
                                                ),
                                                render_kit_component(
                                                    KitComponent::NanaCanvas,
                                                    &ctx_render,
                                                    &KitProps {
                                                        id: Some("canvas".into()),
                                                        layout: NodeLayout {
                                                            width: Some(SizeSpec::Px(60.0)),
                                                            height: Some(SizeSpec::Px(20.0)),
                                                            ..Default::default()
                                                        },
                                                        draw: vec![DrawCommand::RoundRect {
                                                            rect: [0.0, 0.0, 120.0, 40.0],
                                                            color: [255, 80, 120, 255],
                                                            radius: 4.0,
                                                        }],
                                                        ..Default::default()
                                                    },
                                                    KitSlots::default(),
                                                ),
                                            ],
                                            ..Default::default()
                                        },
                                    )],
                                    ..Default::default()
                                },
                            ),
                        ],
                        ..Default::default()
                    },
                )
            })
            .unwrap();

        let mut session = RuntimeAgentSession::new(doc, 460, 640).unwrap();
        session.screenshot_rgba().unwrap();

        let dump = session.accessibility_dump();
        let labels: Vec<&str> = dump.iter().filter_map(|n| n.label.as_deref()).collect();
        for expected in [
            "Kit Header",
            "LIVE",
            "Panel Title",
            "Card Title",
            "Row Item",
            "Alert!",
            "Check bounds",
            "TOTAL",
            "420",
            "Dialogue line",
            "Log title",
            "Log row",
        ] {
            assert!(
                labels.contains(&expected),
                "missing expected Skin Kit label `{expected}` in {labels:?}"
            );
        }

        // Verify caller layout bounds are respected (frame=440px, avatar=36x36, canvas=60x20).
        let world = session.document().context().world();
        let mut root = nana_ui::runtime::StableNodeId::new(dump[0].id).unwrap();
        while let Some(snap) = world.node(root) {
            let Some(parent) = snap.parent else { break };
            root = parent;
        }
        let mut stack = vec![root];
        let mut boxes = Vec::new();
        while let Some(nid) = stack.pop() {
            if let Some(lb) = world.layout_box(nid) {
                boxes.push((lb.width, lb.height));
            }
            if let Some(snap) = world.node(nid) {
                stack.extend(snap.children);
            }
        }
        assert!(
            boxes.iter().any(|&(w, _)| (w - 440.0).abs() < 0.5),
            "NanaFrame should respect caller width 440px, got {boxes:?}"
        );
        assert!(
            boxes
                .iter()
                .any(|&(w, h)| (w - 36.0).abs() < 0.5 && (h - 36.0).abs() < 0.5),
            "NanaAvatar should render 36x36, got {boxes:?}"
        );
        assert!(
            boxes
                .iter()
                .any(|&(w, h)| (w - 60.0).abs() < 0.5 && (h - 20.0).abs() < 0.5),
            "NanaCanvas should respect caller bounds 60x20, got {boxes:?}"
        );
    }

    #[test]
    fn render_nana_log_and_dialogue_static_fallbacks_pass_their_own_component() {
        use nana_ui::runtime::{DocumentId, RuntimeDocument};
        use nana_ui_devtools::agent::RuntimeAgentSession;

        let mut skin = PreparedSkin::default();
        let mut log_style =
            resolve_base_kit_component(skin.effective_design_system(), KitComponent::NanaPanel);
        log_style.surface.border_width = 7.0;
        let mut dlg_style =
            resolve_base_kit_component(skin.effective_design_system(), KitComponent::NanaFrame);
        dlg_style.surface.border_width = 5.0;
        Arc::make_mut(&mut skin.provided_components).insert(KitComponent::NanaPanel, log_style);
        Arc::make_mut(&mut skin.provided_components).insert(KitComponent::NanaFrame, dlg_style);

        let ctx = KitContext::new(Arc::new(skin));
        let has_border = |view: AnyView, expected_width: f32| -> bool {
            let id = DocumentId::new(1).unwrap();
            let mut doc = RuntimeDocument::new(id);
            doc.context_mut().mount_view_root(id, move || view).unwrap();
            let mut session = RuntimeAgentSession::new(doc, 400, 200).unwrap();
            session.screenshot_rgba().unwrap();
            let dump = session.accessibility_dump();
            let world = session.document().context().world();
            let mut root = nana_ui::runtime::StableNodeId::new(dump[0].id).unwrap();
            while let Some(snap) = world.node(root) {
                let Some(parent) = snap.parent else { break };
                root = parent;
            }
            let mut stack = vec![root];
            while let Some(nid) = stack.pop() {
                if world
                    .node_style(nid)
                    .is_some_and(|st| st.layout.border_sides.top_width == Some(expected_width))
                {
                    return true;
                }
                if let Some(snap) = world.node(nid) {
                    stack.extend(snap.children);
                }
            }
            false
        };

        let reactive_props = KitProps {
            reactive: Some(KitPropReader::new(
                |name| (name == "variant").then(|| BindingValue::String("default".into())),
                || None,
                |name| name == "variant",
                false,
            )),
            ..Default::default()
        };

        let log_view = render_nana_log(
            &ctx,
            &reactive_props,
            KitSlots {
                default: vec![widget(Text::new("Log row")).into_any()],
                ..Default::default()
            },
        );
        assert!(
            has_border(log_view, 7.0),
            "render_nana_log static fallback should pass KitComponent::NanaPanel"
        );

        let dlg_view = render_nana_dialogue(
            &ctx,
            &reactive_props,
            KitSlots {
                default: vec![widget(Text::new("Dialogue row")).into_any()],
                ..Default::default()
            },
        );
        assert!(
            has_border(dlg_view, 5.0),
            "render_nana_dialogue static fallback should pass KitComponent::NanaFrame"
        );
    }
}
