//! Skin Kit v1 host authoritative renderers.
//!
//! Renders the 12 medium-granularity Skin Kit v1 components using the active
//! skin's [`DesignSystem`], [`Surface`], and [`apply_text_style`] primitives,
//! reusing host [`avatar`] and [`shader_effects`] helpers.
//!
//! Unified onto `nanatype_template::skin_kit` (`SKIN_KIT_VERSION = 1`).

use std::collections::{BTreeMap, HashMap};
use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, RwLock};

use nana_ui::runtime::view::{AnyView, Computed, El, IntoView, Signal, computed, dynamic, widget};
use nana_ui::runtime::{
    BoxPaint, LayoutBox, NodeStyle, PaintContext, PaintPath, PaintText, Painter, SizeChanged,
    Stack, Text, TextHorizontalAlignment, TextVerticalAlignment,
};
use nana_ui_core::{
    AlignSpec, BackgroundImage, BackgroundImageFit, ContainerType, JustifySpec, LayoutStyle,
    LengthSpec, OverflowSpec, PointerEventsSpec, PositionSpec, WhiteSpaceSpec,
};
use nanatype_model::Rgba8;
use nanatype_plugins::DrawCommand;
use nanatype_skin::PreparedSkin;
use nanatype_style::{ContainerContext, PartId, PartNode, PartRegistry, PartTree, StyleResolveEnv};
use nanatype_template::{
    DecorLayer, DecorWhen, DesignSystem, NodeLayout, ProgressVariant, SizeSpec, SurfaceRole,
    SurfaceSpec, TextAlign, TextStyleSpec, ThemeColor,
};

use super::super::avatar::{asset_avatar_with_fg, reactive_picture, resolve_asset_url};
use super::super::dialogue::{self, Source as DialogueSource};
use super::super::shader_effects;
use super::super::shader_effects::RuntimeShaderAdmission;
use super::super::surface::{
    CssDecor, Surface, SurfaceLayers, apply_text_style, render_surface_with_layers_by,
    render_surface_with_layers_exact_by, restyle_surface, surface_stack,
};
use super::super::{Stage, c, restyle, tnum};
use super::context::BindingValue;
use super::renderer::{RingPainter, apply_node_layout};
use super::style_runtime::{
    ContainerSource, HostPartPresentation, StylePatch, apply_node_text_style_with_materials,
    apply_to_surface, container_declaration, css_motion_node, css_transition_implicits, length_px,
    qualify_patch_resources, reapply_surface_owned_style_ops, resolve_part_with_scratch,
    rewrite_layout_asset_urls, rgba8, set_container_sources,
};

pub use nanatype_template::{
    KitComponent, KitDensity, KitVariant, ResolvedKitStyle, SKIN_KIT_VERSION, STANDARD_VARIANTS,
};

/// Shared host context passed to Skin Kit renderers.
#[derive(Clone)]
pub struct KitContext {
    pub skin: Arc<PreparedSkin>,
    pub ds: Arc<DesignSystem>,
    pub urls: Arc<HashMap<String, String>>,
    pub materials_enabled: bool,
    pub stage: Option<Stage>,
    pub dialogue_source: DialogueSource,
    pub style_parents: Arc<Vec<PartNode>>,
    pub style_env: StyleResolveEnv,
    pub(super) shader_admission: Option<Arc<RuntimeShaderAdmission>>,
    /// Live query sources for component-local `@container` evaluation.
    pub(super) reactive_style: Option<ReactiveStyleContext>,
    /// Set when the host needs the real component box for `@container`.
    pub(super) size_tracker: Option<KitSizeTracker>,
}

/// Signal-backed viewport, reduced-motion, and container inputs used by
/// node-local style bindings. The component stays mounted while these values
/// change; only the nodes reading them restyle.
#[derive(Clone)]
pub(super) struct ReactiveStyleContext {
    containers: Arc<Vec<ContainerSource>>,
    viewport: Signal<[f32; 2]>,
    reduced_motion: Signal<bool>,
}

impl ReactiveStyleContext {
    pub(super) fn new(
        containers: Arc<Vec<ContainerSource>>,
        viewport: Signal<[f32; 2]>,
        reduced_motion: Signal<bool>,
    ) -> Self {
        Self {
            containers,
            viewport,
            reduced_motion,
        }
    }
}

/// The real laid-out box of one Skin Kit component root.
#[derive(Clone, Copy)]
pub(super) struct KitSizeTracker {
    container: ContainerSource,
}

impl KitSizeTracker {
    pub(super) fn new(container: ContainerSource) -> Self {
        Self { container }
    }

    fn set(&self, size: [f32; 2]) {
        let mut state = self.container.state();
        if state.measured != Some(size) {
            state.measured = Some(size);
            self.container.set_state(state);
        }
    }
}

impl KitContext {
    pub fn new(skin: Arc<PreparedSkin>) -> Self {
        let ds = Arc::new(skin.effective_design_system().clone());
        Self {
            skin,
            ds,
            urls: Arc::new(HashMap::new()),
            materials_enabled: false,
            stage: None,
            dialogue_source: DialogueSource::Display,
            style_parents: Arc::new(Vec::new()),
            style_env: StyleResolveEnv::default(),
            shader_admission: None,
            reactive_style: None,
            size_tracker: None,
        }
    }

    /// Resolve an environment against the live container/viewport signals.
    /// Reading this inside a NanaUI `bind` establishes only that node-local
    /// style dependency.
    fn current_style_env(&self) -> StyleResolveEnv {
        let mut env = self.style_env.clone();
        if let Some(reactive) = &self.reactive_style {
            let [width, height] = reactive.viewport.get();
            env.media.width = width.max(0.0);
            env.media.height = height.max(0.0);
            env.media.reduced_motion = if reactive.reduced_motion.get() {
                nana_ui_core::MediaReducedMotion::Reduce
            } else {
                nana_ui_core::MediaReducedMotion::NoPreference
            };
            set_container_sources(&mut env, &reactive.containers);
        }
        env
    }

    /// Resolve the component root's declared container name/type against the
    /// surrounding container environment. The component's own box is then
    /// supplied as the implicit container for its parts.
    pub(super) fn root_container_declaration(
        &self,
        component: KitComponent,
        props: &KitProps,
    ) -> (ContainerType, Vec<Arc<str>>) {
        let extra = static_component_states(component, props);
        let patch = self.css_patch(
            component,
            "root",
            props.density,
            props.variant.as_deref(),
            &extra,
        );
        container_declaration(&patch)
    }

    /// Return only the container signals that can change this component's
    /// resolved contract styles. Unrelated queries elsewhere in the sheet are
    /// excluded before any `bind` is created.
    pub(super) fn relevant_container_sources(
        &self,
        component: KitComponent,
        props: &KitProps,
        sources: &[ContainerSource],
    ) -> Vec<(usize, ContainerSource)> {
        let style = self.skin.compiled_style();
        if !style.has_container_queries() {
            return Vec::new();
        }
        let Some(tree) = component_tree(
            component,
            &self.skin.part_registry,
            component_style_states(component, props),
            |_| true,
        ) else {
            return Vec::new();
        };
        let paths: Vec<_> = self
            .skin
            .part_registry
            .parts(&tree.root.part.contract)
            .flat_map(|part| tree.paths_to_part(&part.id))
            .collect();
        sources
            .iter()
            .enumerate()
            .filter_map(|(index, source)| {
                let state = source.state();
                if state.container_type == ContainerType::Normal {
                    return None;
                }
                container_extent_matters(style, self.style_env.media, sources, index, |env| {
                    paths
                        .iter()
                        .map(|path| resolve_part_with_scratch(style, &tree, path, env))
                        .collect::<Vec<_>>()
                })
                .then_some((index, *source))
            })
            .collect()
    }

    pub fn resolve_component(
        &self,
        component: KitComponent,
        density: KitDensity,
        variant: Option<&str>,
    ) -> ResolvedKitStyle {
        self.resolve_component_with_states(component, density, variant, &[])
    }

    pub fn resolve_component_with_states(
        &self,
        component: KitComponent,
        density: KitDensity,
        variant: Option<&str>,
        extra: &[(&'static str, &'static str)],
    ) -> ResolvedKitStyle {
        let mut resolved = ResolvedKitStyle::unstyled(&self.ds);
        let root = self.css_patch(component, "root", density, variant, extra);
        let surface = self.css_patch(component, "surface", density, variant, extra);
        apply_patch_to_resolved(&self.skin, &mut resolved, &root);
        apply_patch_to_resolved(&self.skin, &mut resolved, &surface);
        resolved
    }

    /// The text style untinted slot content of `component` inherits: that of
    /// the part the component would set its own text in.
    pub fn slot_text(
        &self,
        component: KitComponent,
        density: KitDensity,
        variant: Option<&str>,
    ) -> TextStyleSpec {
        let mut text = self.resolve_component(component, density, variant).body;
        let part = match component {
            KitComponent::NanaBadge => "label",
            KitComponent::NanaFrame => "content",
            _ => "body",
        };
        self.css_patch(component, part, density, variant, &[])
            .apply_to_text(&mut text);
        text
    }

    pub fn css_patch(
        &self,
        component: KitComponent,
        part: &str,
        density: KitDensity,
        variant: Option<&str>,
        extra: &[(&'static str, &'static str)],
    ) -> StylePatch {
        let style = self.skin.compiled_style();
        let env = self.current_style_env();
        self.css_patch_in_env(style, &env, component, part, density, variant, extra)
    }

    pub(super) fn host_presentation(&self, patch: &StylePatch) -> HostPartPresentation {
        let _admission_guard = self
            .shader_admission
            .as_ref()
            .map(|admission| shader_effects::enter_scene_shader_admission((**admission).clone()));
        HostPartPresentation::from_patch(&self.skin, patch, &self.urls, self.materials_enabled)
    }

    #[allow(clippy::too_many_arguments)]
    fn css_patch_in_env(
        &self,
        style: &nanatype_style::CompiledSkinStyle,
        env: &StyleResolveEnv,
        component: KitComponent,
        part: &str,
        density: KitDensity,
        variant: Option<&str>,
        extra: &[(&'static str, &'static str)],
    ) -> StylePatch {
        let mut states = BTreeMap::new();
        states.insert("variant".into(), variant.unwrap_or("default").to_owned());
        states.insert("density".into(), density.as_str().to_owned());
        states.insert(
            "reduced-motion".into(),
            if env.media.reduced_motion == nana_ui_core::MediaReducedMotion::Reduce {
                "true".into()
            } else {
                "false".into()
            },
        );
        for (name, value) in extra {
            states.insert((*name).to_owned(), (*value).to_owned());
        }
        let registry = &self.skin.part_registry;
        let Some(target) = kit_part_id(component, part, registry) else {
            return StylePatch::default();
        };
        let own = registry
            .lineage(&target.contract, target.name())
            .into_iter()
            .map(|part| PartNode::new(part).with_states(states.clone()));
        let Some((tree, target_path)) =
            PartTree::chain(self.style_parents.iter().cloned().chain(own))
        else {
            return StylePatch::default();
        };
        let mut patch = resolve_part_with_scratch(style, &tree, &target_path, env)
            .map(StylePatch::from_resolved)
            .unwrap_or_default();
        qualify_patch_resources(&mut patch, &self.skin.style);
        patch
    }

    /// Whether one addressed part's resolved patch can change with any of the
    /// live container sources. Parts outside a query stay on their original
    /// structural path with no binding node.
    #[allow(clippy::too_many_arguments)]
    fn part_needs_reactive_style(
        &self,
        component: KitComponent,
        part: &str,
        density: KitDensity,
        variant: Option<&str>,
        extra: &[(&'static str, &'static str)],
    ) -> bool {
        let style = self.skin.compiled_style();
        let Some(reactive) = &self.reactive_style else {
            return false;
        };
        let media = self.current_style_env().media;
        (0..reactive.containers.len()).any(|index| {
            container_extent_matters(style, media, &reactive.containers, index, |env| {
                self.css_patch_in_env(style, env, component, part, density, variant, extra)
            })
        })
    }

    /// Whether the component's root/surface presentation depends on any live
    /// container source. A query that only targets an inner part must not add a
    /// root-surface binding.
    pub(super) fn component_root_needs_reactive_style(
        &self,
        component: KitComponent,
        props: &KitProps,
    ) -> bool {
        let style = self.skin.compiled_style();
        let Some(reactive) = &self.reactive_style else {
            return false;
        };
        let media = self.current_style_env().media;
        let extra = static_component_states(component, props);
        (0..reactive.containers.len()).any(|index| {
            container_extent_matters(style, media, &reactive.containers, index, |env| {
                ["root", "surface"].map(|part| {
                    self.css_patch_in_env(
                        style,
                        env,
                        component,
                        part,
                        props.density,
                        props.variant.as_deref(),
                        &extra,
                    )
                })
            })
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub fn style_text_part(
        &self,
        mut spec: TextStyleSpec,
        component: KitComponent,
        part: &str,
        density: KitDensity,
        variant: Option<&str>,
        extra: &[(&'static str, &'static str)],
    ) -> TextStyleSpec {
        let patch = self.css_patch(component, part, density, variant, extra);
        patch.apply_to_text(&mut spec);
        spec
    }

    fn resolve_color(&self, color: ThemeColor) -> Rgba8 {
        nanatype_skin::resolve_color_with_skin(&self.ds, color, None, Some(&self.skin))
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
            None,
            None,
            override_size,
            align,
            self.materials_enabled,
        );
        st
    }
}

/// The parts of one component instance, those that are `present`.
pub(super) fn component_tree(
    component: KitComponent,
    registry: &nanatype_style::PartRegistry,
    states: BTreeMap<String, String>,
    present: impl Fn(&str) -> bool,
) -> Option<PartTree> {
    let root = kit_part_id(component, "root", registry)?;
    registry
        .skeleton(&root.contract, &states, present)
        .map(PartTree::new)
}

/// Whether what `resolve` yields depends on the size of container `index`,
/// at any size it could have.
fn container_extent_matters<T: PartialEq>(
    style: &nanatype_style::CompiledSkinStyle,
    media: nana_ui_core::MediaEnv,
    sources: &[ContainerSource],
    index: usize,
    resolve: impl Fn(&StyleResolveEnv) -> T,
) -> bool {
    let mut results = style
        .container_breakpoints()
        .into_iter()
        .map(|extent| resolve(&container_sources_env(media, sources, index, extent)));
    let first = results.next();
    results.any(|result| Some(&result) != first.as_ref())
}

fn container_sources_env(
    media: nana_ui_core::MediaEnv,
    sources: &[ContainerSource],
    override_index: usize,
    override_extent: f32,
) -> StyleResolveEnv {
    let mut contexts = Vec::new();
    for (index, source) in sources.iter().enumerate().rev() {
        let state = source.state();
        if state.container_type == ContainerType::Normal {
            continue;
        }
        let measured = if index == override_index {
            Some([override_extent, override_extent])
        } else {
            state.measured
        };
        let Some([width, height]) = measured else {
            continue;
        };
        if state.names.is_empty() {
            contexts.push(ContainerContext {
                name: None,
                container_type: state.container_type,
                width,
                height,
            });
        } else {
            contexts.extend(state.names.iter().map(|name| ContainerContext {
                name: Some(Arc::clone(name)),
                container_type: state.container_type,
                width,
                height,
            }));
        }
    }
    let mut contexts = contexts.into_iter();
    StyleResolveEnv {
        media,
        container: contexts.next(),
        container_ancestors: contexts.collect(),
    }
}

fn component_style_states(component: KitComponent, props: &KitProps) -> BTreeMap<String, String> {
    let mut states = BTreeMap::new();
    states.insert(
        "variant".into(),
        props.variant.clone().unwrap_or_else(|| "default".into()),
    );
    states.insert("density".into(), props.density.as_str().into());
    for (name, value) in static_component_states(component, props) {
        states.insert(name.into(), value.into());
    }
    states
}

fn apply_patch_to_resolved(skin: &PreparedSkin, style: &mut ResolvedKitStyle, patch: &StylePatch) {
    // A later part's list replaces the one before it.
    if patch.nana_ops.iter().any(|op| {
        matches!(
            op,
            nanatype_style::NanaStyleOp::Decor(_)
                | nanatype_style::NanaStyleOp::DecorSpec(_)
                | nanatype_style::NanaStyleOp::ClearDecor
        )
    }) {
        style.surface.decor.clear();
    }
    if patch
        .nana_ops
        .iter()
        .any(|op| matches!(op, nanatype_style::NanaStyleOp::Shader(_)))
    {
        style.surface.shader_effects.clear();
    }
    apply_to_surface(patch, skin, &mut style.surface);
    patch.apply_to_text(&mut style.heading);
    patch.apply_to_text(&mut style.body);
    patch.apply_to_text(&mut style.meta);
    let layout = &patch.layout;
    let px = |length: Option<LengthSpec>| length.and_then(length_px);
    if let Some(padding) = patch.padding() {
        style.padding = padding;
        style.surface.padding = padding;
    }
    style.gap = px(layout.gap.or(layout.row_gap)).unwrap_or(style.gap);
    style.item_gap = px(layout.row_gap.or(layout.column_gap)).unwrap_or(style.item_gap);
    style.min_width = px(layout.min_width).or(style.min_width);
    style.max_width = px(layout.max_width).or(style.max_width);
    style.min_height = px(layout.min_height).or(style.min_height);
    style.max_height = px(layout.max_height).or(style.max_height);
}

fn progress_states(variant: ProgressVariant, progress: f32) -> [(&'static str, &'static str); 2] {
    let variant = match variant {
        ProgressVariant::Bar => "bar",
        ProgressVariant::Ring => "ring",
    };
    let complete = if progress >= 1.0 { "true" } else { "false" };
    [("progress-variant", variant), ("complete", complete)]
}

fn static_component_states(
    component: KitComponent,
    props: &KitProps,
) -> Vec<(&'static str, &'static str)> {
    let mut extra = Vec::new();
    if component == KitComponent::NanaListItem && props.active {
        extra.push(("active", "true"));
        extra.push(("selected", "true"));
    }
    if component == KitComponent::NanaProgress {
        let value = props.progress.unwrap_or(0.0);
        let fraction = props
            .max
            .filter(|max| *max > 0.0)
            .map(|max| (value / max).clamp(0.0, 1.0))
            .unwrap_or_else(|| value.clamp(0.0, 1.0));
        extra.extend(progress_states(props.progress_variant, fraction));
    }
    extra
}

fn apply_layout_patch_to_stack(
    stack: Stack,
    patch: &StylePatch,
    urls: &Arc<HashMap<String, String>>,
) -> Stack {
    let mut stack = stack;
    if let Some(align) = patch.align_items() {
        stack = stack.align(align);
    }
    if let Some(justify) = patch.justify_content() {
        stack = stack.justify(justify);
    }
    let mut nl = NodeLayout::default();
    patch.apply_to_layout(&mut nl);
    let style_ops = patch.style_ops.clone();
    let urls = urls.clone();
    stack.with_layout(move |l| {
        if l.position == PositionSpec::Static {
            l.position = PositionSpec::Relative;
        }
        apply_node_layout(l, &nl);
        for op in &style_ops {
            op.apply(l);
        }
        super::style_runtime::rewrite_layout_asset_urls(l, &urls);
    })
}

fn has_surface_extensions(patch: &StylePatch) -> bool {
    patch
        .nana_ops
        .iter()
        .any(|op| !matches!(op, nanatype_style::NanaStyleOp::Motion(_)))
}

#[allow(clippy::too_many_arguments)]
fn render_styled_part(
    ctx: &KitContext,
    component: KitComponent,
    part: &'static str,
    density: KitDensity,
    variant: Option<&str>,
    extra: &[(&'static str, &'static str)],
    stack: Stack,
    children: Vec<AnyView>,
) -> AnyView {
    let reactive = ctx.part_needs_reactive_style(component, part, density, variant, extra);
    render_component_part(
        ctx, component, part, density, variant, extra, stack, children, reactive,
    )
}

fn kit_motion_suppressed(ctx: &KitContext) -> bool {
    ctx.current_style_env().media.reduced_motion == nana_ui_core::MediaReducedMotion::Reduce
        || ctx
            .stage
            .is_some_and(|stage| !stage.chrome.settings.with(|settings| settings.skin.motion))
}

#[allow(clippy::too_many_arguments)]
fn render_component_part(
    ctx: &KitContext,
    component: KitComponent,
    part: &'static str,
    density: KitDensity,
    variant: Option<&str>,
    extra: &[(&'static str, &'static str)],
    stack: Stack,
    children: Vec<AnyView>,
    reactive: bool,
) -> AnyView {
    let patch = ctx.css_patch(component, part, density, variant, extra);
    let admission_reactive = patch
        .nana_ops
        .iter()
        .any(|op| matches!(op, nanatype_style::NanaStyleOp::Material(_)))
        && matches!(
            ctx.shader_admission.as_deref(),
            Some(RuntimeShaderAdmission::Dynamic(_))
        );
    if !reactive && !admission_reactive {
        return render_with_style_patch(ctx, &patch, stack, children);
    }

    let base_layout = stack.node_style().layout.as_ref().clone();
    let motion_suppressed = kit_motion_suppressed(ctx);
    let motion_node = css_motion_node(&ctx.skin, std::iter::once(&patch), motion_suppressed);
    let transitions = css_transition_implicits(&patch, motion_suppressed);
    let mut stack = stack;
    apply_reactive_style_patch(ctx, &patch, &base_layout, &mut stack);

    let style_ctx = ctx.clone();
    let extra = extra.to_vec();
    let variant = variant.map(str::to_owned);
    let base_layout = base_layout.clone();
    let patch_ctx = style_ctx.clone();
    let patch_extra = extra.clone();
    let patch_variant = variant.clone();
    let patch_signal = computed(move || {
        patch_ctx.css_patch(
            component,
            part,
            density,
            patch_variant.as_deref(),
            &patch_extra,
        )
    });
    let (initial_surface, layers) = reactive_host_layers(ctx, &patch, patch_signal, children);
    let layout_patch = patch.clone();
    let layout_urls = Arc::clone(&ctx.urls);
    render_surface_with_layers_exact_by(
        Some(&initial_surface),
        stack,
        move |layout| {
            reapply_surface_owned_style_ops(&layout_patch, layout);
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
            el.bind(move |s: &mut Stack| {
                let next = patch_signal.get();
                apply_reactive_style_patch(&style_ctx, &next, &base_layout, s);
            })
        },
    )
}

pub(super) fn render_with_style_patch(
    ctx: &KitContext,
    patch: &StylePatch,
    stack: Stack,
    children: Vec<AnyView>,
) -> AnyView {
    if patch.hidden() {
        return widget(Stack::row(0.0)).into_any();
    }
    let stack = apply_layout_patch_to_stack(stack, patch, &ctx.urls);
    let motion_suppressed = kit_motion_suppressed(ctx);
    let motion_node = css_motion_node(&ctx.skin, std::iter::once(patch), motion_suppressed);
    let transitions = css_transition_implicits(patch, motion_suppressed);
    if has_surface_extensions(patch) {
        let presentation = ctx.host_presentation(patch);
        let layers = host_part_layers(ctx, &presentation, children);
        let layout_patch = patch.clone();
        let layout_urls = Arc::clone(&ctx.urls);
        render_surface_with_layers_exact_by(
            Some(&presentation.surface),
            stack,
            move |layout| {
                reapply_surface_owned_style_ops(&layout_patch, layout);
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
                el
            },
        )
    } else {
        let mut el = widget(stack).children(children);
        if !transitions.is_empty() {
            el = el.animate(transitions);
        }
        let el = if let Some(node) = motion_node {
            el.node_ref(node)
        } else {
            el
        };
        el.into_any()
    }
}

/// Reapply a dynamically resolved CSS patch to an existing host stack.
///
/// The template-part wrapper keeps its child subtree stable while its own
/// layout, paint, and vector/frame painter are re-resolved from the current
/// container and interaction state. Layout and standard operations run first;
/// a `-nt-*` surface route is then projected through the same host surface
/// builder used by static parts.
pub(super) fn apply_reactive_style_patch(
    ctx: &KitContext,
    patch: &StylePatch,
    base_layout: &nana_ui_core::LayoutStyle,
    stack: &mut Stack,
) {
    *stack.layout_mut() = base_layout.clone();
    if stack.node_style().layout.position == PositionSpec::Static {
        stack.layout_mut().position = PositionSpec::Relative;
    }
    let presentation = ctx.host_presentation(patch);
    if !has_surface_extensions(patch) {
        restyle_surface(stack, &Surface::default());
    }
    let mut layout = NodeLayout::default();
    patch.apply_to_layout(&mut layout);
    apply_node_layout(stack.layout_mut(), &layout);
    if patch.hidden() {
        stack.layout_mut().display = Some(nana_ui_core::DisplaySpec::None);
    }
    for op in &patch.style_ops {
        op.apply(stack.layout_mut());
    }
    if has_surface_extensions(patch) {
        restyle_surface(stack, &presentation.surface);
    }
    if HostPartPresentation::has_text_material_declaration(patch) {
        stack.layout_mut().paint.text_material = presentation.text_material.clone();
    }
    reapply_surface_owned_style_ops(patch, stack.layout_mut());
    rewrite_layout_asset_urls(stack.layout_mut(), &ctx.urls);
}

pub(crate) fn kit_part_id(
    component: KitComponent,
    part: &str,
    registry: &PartRegistry,
) -> Option<PartId> {
    let tag = match component {
        KitComponent::NanaFrame => "nana-frame",
        KitComponent::NanaPanel => "nana-panel",
        KitComponent::NanaCard => "nana-card",
        KitComponent::NanaBadge => "nana-badge",
        KitComponent::NanaProgress => "nana-progress",
        KitComponent::NanaDivider => "nana-divider",
        KitComponent::NanaAvatar => "nana-avatar",
        KitComponent::NanaHeader => "nana-header",
        KitComponent::NanaListItem => "nana-list-item",
        KitComponent::NanaAlert => "nana-alert",
        KitComponent::NanaStat => "nana-stat",
        KitComponent::NanaCanvas => "nana-canvas",
    };
    let contract = registry.contract_id_by_tag(tag)?;
    registry
        .has_part(contract, part)
        .then(|| PartId::new(contract.clone(), part))
}

#[allow(clippy::too_many_arguments)]
fn wrap_styled_slot(
    ctx: &KitContext,
    component: KitComponent,
    part: &'static str,
    density: KitDensity,
    variant: Option<&str>,
    extra: &[(&'static str, &'static str)],
    view: AnyView,
) -> AnyView {
    let patch = ctx.css_patch(component, part, density, variant, extra);
    let reactive = ctx.part_needs_reactive_style(component, part, density, variant, extra);
    if !reactive && patch.is_empty() {
        return view;
    }
    render_component_part(
        ctx,
        component,
        part,
        density,
        variant,
        extra,
        Stack::row(0.0),
        vec![view],
        reactive,
    )
}

#[allow(clippy::too_many_arguments)]
fn wrap_styled_children(
    ctx: &KitContext,
    component: KitComponent,
    part: &'static str,
    density: KitDensity,
    variant: Option<&str>,
    extra: &[(&'static str, &'static str)],
    stack: Stack,
    children: Vec<AnyView>,
) -> Vec<AnyView> {
    if children.is_empty() {
        return children;
    }
    let patch = ctx.css_patch(component, part, density, variant, extra);
    let reactive = ctx.part_needs_reactive_style(component, part, density, variant, extra);
    if !reactive && patch.is_empty() {
        return children;
    }
    vec![render_component_part(
        ctx, component, part, density, variant, extra, stack, children, reactive,
    )]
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

type KitPropEvalFn = Arc<dyn Fn(&str) -> Option<BindingValue> + Send + Sync>;

/// Per-prop reactive evaluator passed by the scene renderer so Skin Kit
/// components update leaf nodes in place via `.bind(...)` without full
/// subtree teardown.
#[derive(Clone)]
pub struct KitPropReader {
    eval_prop: KitPropEvalFn,
    is_dynamic: Arc<dyn Fn(&str) -> bool + Send + Sync>,
}

impl std::fmt::Debug for KitPropReader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KitPropReader").finish_non_exhaustive()
    }
}

impl KitPropReader {
    pub fn new(
        eval_prop: impl Fn(&str) -> Option<BindingValue> + Send + Sync + 'static,
        is_dynamic: impl Fn(&str) -> bool + Send + Sync + 'static,
    ) -> Self {
        Self {
            eval_prop: Arc::new(eval_prop),
            is_dynamic: Arc::new(is_dynamic),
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

    pub fn has_dynamic(&self, names: &[&str]) -> bool {
        names.iter().any(|n| (self.is_dynamic)(n))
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
    let [left, top, right, bottom] = default_padding;
    let [mut pad_l, mut pad_t, mut pad_r, mut pad_b] = nl
        .padding
        .unwrap_or(nanatype_template::Edges::ltrb(left, top, right, bottom))
        .to_ltrb();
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

fn attach_id_and_children(
    stack: Stack,
    id: Option<&str>,
    children: impl IntoView,
    size_tracker: Option<KitSizeTracker>,
) -> AnyView {
    let mut el = widget(stack);
    if let Some(k) = id {
        el = el.key(k.to_owned());
    }
    track_root_size(el, size_tracker)
        .children(children)
        .into_any()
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
        None,
        frame_url,
        ctx.materials_enabled,
    )
}

fn decor_overlay_views(ctx: &KitContext, spec: &SurfaceSpec, layer: DecorLayer) -> Vec<AnyView> {
    decor_views(ctx, &spec.decor, layer)
}

fn css_decor_views(ctx: &KitContext, decor: &[CssDecor], layer: DecorLayer) -> Vec<AnyView> {
    decor
        .iter()
        .filter(|decor| decor.spec.layer == layer && decor.spec.when != DecorWhen::Speaker)
        .map(|decor| {
            dialogue::decor(
                &ctx.skin,
                &decor.spec,
                None::<fn() -> bool>,
                decor.image_url.clone(),
                ctx.materials_enabled,
            )
        })
        .collect()
}

fn decor_views(
    ctx: &KitContext,
    decor: &[nanatype_template::DecorSpec],
    layer: DecorLayer,
) -> Vec<AnyView> {
    decor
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

pub(super) fn host_part_layers(
    ctx: &KitContext,
    presentation: &HostPartPresentation,
    content: Vec<AnyView>,
) -> SurfaceLayers {
    let surface = &presentation.surface;
    SurfaceLayers {
        below_decor: css_decor_views(ctx, &surface.css_decor, DecorLayer::Below),
        below_shaders: shader_overlay_views(ctx, &surface.shader_effects, surface, false),
        content,
        above_shaders: shader_overlay_views(ctx, &surface.shader_effects, surface, true),
        above_decor: css_decor_views(ctx, &surface.css_decor, DecorLayer::Above),
        extra_overlays: Vec::new(),
    }
}

/// Build the complete layered presentation for a part whose resolved style is
/// reactive. Decor and shader layers are keyed from the same resolved surface
/// as the root, so state, size, or container changes update them in place.
pub(super) fn reactive_host_layers(
    ctx: &KitContext,
    initial_patch: &StylePatch,
    patch_signal: Computed<StylePatch>,
    content: Vec<AnyView>,
) -> (Surface, SurfaceLayers) {
    let host_ctx = ctx.clone();
    let host_surface = computed(move || HostSurfaceKey {
        surface: host_ctx.host_presentation(&patch_signal.get()).surface,
    });
    let initial_surface = ctx.host_presentation(initial_patch).surface;
    let layers = SurfaceLayers {
        below_decor: vec![reactive_host_decor_layer(
            ctx,
            host_surface,
            DecorLayer::Below,
        )],
        below_shaders: vec![reactive_host_shader_layer(ctx, host_surface, false)],
        content,
        above_shaders: vec![reactive_host_shader_layer(ctx, host_surface, true)],
        above_decor: vec![reactive_host_decor_layer(
            ctx,
            host_surface,
            DecorLayer::Above,
        )],
        extra_overlays: Vec::new(),
    };
    (initial_surface, layers)
}

#[derive(Clone, PartialEq)]
struct DecorLayerKey {
    decor: Vec<nanatype_template::DecorSpec>,
}

#[derive(Clone, PartialEq)]
struct ShaderLayerKey {
    surface: Option<SurfaceSpec>,
}

#[derive(Clone, PartialEq)]
struct HostSurfaceKey {
    surface: Surface,
}

#[derive(Clone, PartialEq)]
struct AvatarSurfaceKey {
    surface: SurfaceSpec,
}

fn reactive_decor_layer(
    ctx: &KitContext,
    style: Computed<ComponentPresentation>,
    layer: DecorLayer,
) -> AnyView {
    let key = computed(move || DecorLayerKey {
        decor: style.get().resolved.surface.decor,
    });
    let ctx = ctx.clone();
    dynamic(key, move |key: &DecorLayerKey| {
        decor_views(&ctx, &key.decor, layer)
    })
    .into_any()
}

fn reactive_shader_layer(
    ctx: &KitContext,
    style: Computed<ComponentPresentation>,
    border_layer: bool,
) -> AnyView {
    let key = computed(move || {
        let surface = style.get().resolved.surface;
        ShaderLayerKey {
            surface: (!surface.shader_effects.is_empty()).then_some(surface),
        }
    });
    let ctx = ctx.clone();
    dynamic(key, move |key: &ShaderLayerKey| {
        let Some(spec) = key.surface.as_ref() else {
            return Vec::new();
        };
        let surf = surface_from_spec(&ctx, spec);
        shader_overlay_views(&ctx, &spec.shader_effects, &surf, border_layer)
    })
    .into_any()
}

fn reactive_host_decor_layer(
    ctx: &KitContext,
    style: Computed<HostSurfaceKey>,
    layer: DecorLayer,
) -> AnyView {
    let key = computed(move || DecorLayerKey {
        decor: style
            .get()
            .surface
            .css_decor
            .iter()
            .map(|decor| decor.spec.clone())
            .collect(),
    });
    let ctx = ctx.clone();
    dynamic(key, move |key: &DecorLayerKey| {
        decor_views(&ctx, &key.decor, layer)
    })
    .into_any()
}

fn reactive_host_shader_layer(
    ctx: &KitContext,
    style: Computed<HostSurfaceKey>,
    border_layer: bool,
) -> AnyView {
    let ctx = ctx.clone();
    dynamic(style, move |key: &HostSurfaceKey| {
        shader_overlay_views(
            &ctx,
            &key.surface.shader_effects,
            &key.surface,
            border_layer,
        )
    })
    .into_any()
}

fn reactive_avatar_ring(ctx: &KitContext, style: Computed<ComponentPresentation>) -> AnyView {
    let key = computed(move || AvatarSurfaceKey {
        surface: style.get().resolved.surface,
    });
    let ctx = ctx.clone();
    dynamic(key, move |key: &AvatarSurfaceKey| {
        avatar_ring(&ctx, &key.surface)
            .into_iter()
            .collect::<Vec<_>>()
    })
    .into_any()
}

fn shader_overlay_views(
    ctx: &KitContext,
    effects: &[nanatype_pkg::ShaderEffect],
    surf: &Surface,
    border_layer: bool,
) -> Vec<AnyView> {
    shader_overlay_views_at(ctx, effects, surf, border_layer, 0.0)
}

/// Steps a meter's drawing moves in: finer than a pixel on any meter in use,
/// and coarse enough that a long countdown rebuilds its picture rarely.
const METER_STEPS: f32 = 400.0;

/// The shader layers of a meter's track. A program that reads `progress` is
/// rebuilt as the meter moves; every other one is built once.
fn meter_shader_views(
    ctx: &KitContext,
    effects: &[nanatype_pkg::ShaderEffect],
    surf: &Surface,
    border_layer: bool,
    frac: f32,
    live: Option<Arc<dyn Fn() -> f32 + Send + Sync>>,
) -> Vec<AnyView> {
    let step = |frac: f32| (frac * METER_STEPS).round() as u32;
    let at = |step: u32| step as f32 / METER_STEPS;
    let reads_progress = effects.iter().any(|fx| {
        ctx.skin
            .shader_programs
            .get(&fx.shader)
            .is_some_and(|program| program.inputs() & nanatype_wgsl::INPUT_PROGRESS != 0)
    });
    let Some(live) = live.filter(|_| reads_progress) else {
        return shader_overlay_views_at(ctx, effects, surf, border_layer, at(step(frac)));
    };
    let (ctx, effects, surf) = (ctx.clone(), effects.to_vec(), surf.clone());
    vec![
        dynamic(computed(move || step(live())), move |step: &u32| {
            shader_overlay_views_at(&ctx, &effects, &surf, border_layer, at(*step))
        })
        .into_any(),
    ]
}

fn shader_overlay_views_at(
    ctx: &KitContext,
    effects: &[nanatype_pkg::ShaderEffect],
    surf: &Surface,
    border_layer: bool,
    progress: f32,
) -> Vec<AnyView> {
    let Some(stage) = ctx.stage else {
        return Vec::new();
    };
    effects
        .iter()
        .filter(|fx| {
            // Artwork is laid out for the dialogue canvas (its padding, name
            // plate and portrait); scaled onto any other box it covers content.
            if matches!(fx.target, nanatype_pkg::ShaderTarget::Artwork) {
                return false;
            }
            let is_above = matches!(
                fx.target,
                nanatype_pkg::ShaderTarget::Border
                    | nanatype_pkg::ShaderTarget::Overlay
                    | nanatype_pkg::ShaderTarget::Mask
            );
            is_above == border_layer
        })
        .filter_map(|fx| {
            let shader = fx.shader.clone();
            if !shader_effects::admits_shader(&ctx.skin, &shader, ctx.shader_admission.as_deref()) {
                return None;
            }
            let shader_surface = match fx.target {
                // Overlay/mask programs are composited over the whole public
                // part. A transparent part fill is not a coverage mask: it
                // would make the shader an invisible no-op. Feed an opaque
                // analytical coverage shape while preserving the part's
                // contour/radius/polygon silhouette.
                nanatype_pkg::ShaderTarget::Overlay | nanatype_pkg::ShaderTarget::Mask => {
                    let mut coverage = surf.clone();
                    coverage.fill = Some([1.0; 4]);
                    coverage.gradient = None;
                    coverage.material = None;
                    coverage.border_material = None;
                    coverage.shader_effects.clear();
                    coverage.css_decor.clear();
                    coverage
                }
                // A part that paints nothing leaves its outline to the program,
                // as a decoration does; otherwise the program tints the paint.
                nanatype_pkg::ShaderTarget::Fill => surf.clone().program_coverage(),
                _ => surf.clone(),
            };
            shader_effects::scene_shader_view_with_admission(
                stage,
                ctx.dialogue_source,
                &ctx.skin,
                &shader,
                shader_surface,
                fx.target,
                [None, None],
                &[],
                ctx.shader_admission.as_deref(),
                progress,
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

fn track_root_size<T>(el: El<Stack, T>, tracker: Option<KitSizeTracker>) -> El<Stack, T> {
    let Some(size) = tracker else {
        return el;
    };
    el.on(move |event: &SizeChanged| {
        if event.width.is_finite() && event.height.is_finite() {
            size.set([event.width.max(0.0), event.height.max(0.0)]);
        }
    })
}

#[derive(Clone, PartialEq)]
struct ComponentPresentation {
    resolved: ResolvedKitStyle,
    root_patch: StylePatch,
    surface_patch: StylePatch,
    display_none: bool,
}

fn current_component_style(
    ctx: &KitContext,
    component: KitComponent,
    density: KitDensity,
    static_variant: Option<&str>,
    static_active: bool,
    reader: Option<&KitPropReader>,
) -> ComponentPresentation {
    let variant = reader
        .filter(|reader| reader.has_dynamic(&["variant"]))
        .and_then(|reader| reader.text("variant"))
        .or_else(|| static_variant.map(str::to_owned));
    let active = component == KitComponent::NanaListItem
        && reader
            .filter(|reader| reader.has_dynamic(&["active"]))
            .and_then(|reader| reader.bool("active"))
            .unwrap_or(static_active);
    let extra = if active {
        &[("active", "true"), ("selected", "true")][..]
    } else {
        &[][..]
    };
    let mut resolved = ResolvedKitStyle::unstyled(&ctx.ds);
    let root_patch = ctx.css_patch(component, "root", density, variant.as_deref(), extra);
    let surface_patch = ctx.css_patch(component, "surface", density, variant.as_deref(), extra);
    apply_patch_to_resolved(&ctx.skin, &mut resolved, &root_patch);
    apply_patch_to_resolved(&ctx.skin, &mut resolved, &surface_patch);
    ComponentPresentation {
        resolved,
        display_none: root_patch.hidden() || surface_patch.hidden(),
        root_patch,
        surface_patch,
    }
}

/// The node layout of a component root: the skin's rules over the template's,
/// except for the padding sides the template wrote. Those are measured for the
/// template's own content; the skin's padding is the default for the rest.
fn component_root_node_layout(
    nl: &NodeLayout,
    root_patch: &StylePatch,
    surface_patch: &StylePatch,
) -> NodeLayout {
    let mut out = nl.clone();
    root_patch.apply_to_layout(&mut out);
    surface_patch.apply_to_layout(&mut out);
    out.padding = nl.padding.or(out.padding);
    out
}

fn apply_component_root_layout(
    layout: &mut LayoutStyle,
    nl: &NodeLayout,
    resolved: &ResolvedKitStyle,
) {
    layout.position = PositionSpec::Relative;
    let clearance = decor_clearance(&resolved.surface.decor);
    let base_pad = nl.padding.unwrap_or(resolved.padding).to_ltrb();
    let pad = [
        base_pad[0].max(clearance[0]),
        base_pad[1].max(clearance[1]),
        base_pad[2].max(clearance[2]),
        base_pad[3].max(clearance[3]),
    ];
    apply_kit_layout_safety(
        layout,
        nl,
        pad,
        resolved.min_width,
        resolved.max_width,
        resolved.min_height,
        resolved.max_height,
    );
    // Re-apply merged padding when `nl.padding` has written sides, preserving the
    // box-size clamp above so fixed-size boxes never overflow.
    if !nl.padding.is_unset() {
        clear_decor(layout, clearance);
        if let Some(SizeSpec::Px(w)) = nl.width {
            let w = w.max(0.0);
            if let (Some(LengthSpec::Px(pl)), Some(LengthSpec::Px(pr))) =
                (layout.padding_left, layout.padding_right)
                && pl + pr > w
                && (pl + pr) > 0.0
            {
                let scale = w / (pl + pr);
                layout.padding_left = Some(LengthSpec::Px(pl * scale));
                layout.padding_right = Some(LengthSpec::Px(pr * scale));
            }
        }
        if let Some(SizeSpec::Px(h)) = nl.height {
            let h = h.max(0.0);
            if let (Some(LengthSpec::Px(pt)), Some(LengthSpec::Px(pb))) =
                (layout.padding_top, layout.padding_bottom)
                && pt + pb > h
                && (pt + pb) > 0.0
            {
                let scale = h / (pt + pb);
                layout.padding_top = Some(LengthSpec::Px(pt * scale));
                layout.padding_bottom = Some(LengthSpec::Px(pb * scale));
            }
        }
    }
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
    let state_extra = static_component_states(component, props);
    let decor_slot = wrap_styled_children(
        ctx,
        component,
        "decor",
        props.density,
        props.variant.as_deref(),
        &state_extra,
        Stack::row(0.0),
        decor_slot,
    );
    let dynamic_style = ctx.component_root_needs_reactive_style(component, props)
        || props.reactive.as_ref().is_some_and(|reader| {
            reader.has_dynamic(&["variant"])
                || (component == KitComponent::NanaListItem && reader.has_dynamic(&["active"]))
        });
    let style_computed = dynamic_style.then(|| {
        let ctx = ctx.clone();
        let reader = props.reactive.clone();
        let static_variant = props.variant.clone();
        let density = props.density;
        let static_active = props.active;
        computed(move || {
            current_component_style(
                &ctx,
                component,
                density,
                static_variant.as_deref(),
                static_active,
                reader.as_ref(),
            )
        })
    });
    let surf = surface_from_spec(ctx, &resolved.surface);
    let (below_shaders, above_shaders, below_decor, above_decor) =
        if let Some(style) = style_computed {
            (
                vec![reactive_shader_layer(ctx, style, false)],
                vec![reactive_shader_layer(ctx, style, true)],
                vec![reactive_decor_layer(ctx, style, DecorLayer::Below)],
                vec![reactive_decor_layer(ctx, style, DecorLayer::Above)],
            )
        } else {
            (
                shader_overlay_views(ctx, &resolved.surface.shader_effects, &surf, false),
                shader_overlay_views(ctx, &resolved.surface.shader_effects, &surf, true),
                decor_overlay_views(ctx, &resolved.surface, DecorLayer::Below),
                decor_overlay_views(ctx, &resolved.surface, DecorLayer::Above),
            )
        };

    let nl = props.layout.clone();
    let initial_root_patch = ctx.css_patch(
        component,
        "root",
        props.density,
        props.variant.as_deref(),
        &state_extra,
    );
    let initial_surface_patch = ctx.css_patch(
        component,
        "surface",
        props.density,
        props.variant.as_deref(),
        &state_extra,
    );
    let initial_layout_nl =
        component_root_node_layout(&nl, &initial_root_patch, &initial_surface_patch);
    let initial_display_none = initial_root_patch.hidden() || initial_surface_patch.hidden();
    let layers = SurfaceLayers {
        below_decor,
        below_shaders,
        content,
        above_shaders,
        above_decor,
        extra_overlays: wrap_decor_slot(decor_slot).into_iter().collect(),
    };
    let base_layout = base_stack.node_style().layout.as_ref().clone();
    let layout_nl = nl.clone();
    let size_tracker = ctx.size_tracker;
    let initial_urls = Arc::clone(&ctx.urls);
    let initial_root_ops = initial_root_patch.clone();
    let initial_surface_ops = initial_surface_patch.clone();

    render_surface_with_layers_by(
        Some(&surf),
        base_stack,
        move |l| {
            apply_component_root_layout(l, &initial_layout_nl, resolved);
            if initial_display_none {
                l.display = Some(nana_ui_core::DisplaySpec::None);
            }
            reapply_surface_owned_style_ops(&initial_root_ops, l);
            reapply_surface_owned_style_ops(&initial_surface_ops, l);
            rewrite_layout_asset_urls(l, &initial_urls);
        },
        props.id.clone(),
        layers,
        move |mut el| {
            if let Some(style) = style_computed {
                let ctx = ctx.clone();
                let base_layout = base_layout.clone();
                let nl = layout_nl.clone();
                el = el.bind(move |s: &mut Stack| {
                    let presentation = style.get();
                    let resolved = &presentation.resolved;
                    let mut layout = base_layout.clone();
                    layout.gap = Some(LengthSpec::Px(if component == KitComponent::NanaBadge {
                        resolved.item_gap
                    } else {
                        resolved.gap
                    }));
                    let next_nl = component_root_node_layout(
                        &nl,
                        &presentation.root_patch,
                        &presentation.surface_patch,
                    );
                    apply_component_root_layout(&mut layout, &next_nl, resolved);
                    if presentation.display_none {
                        layout.display = Some(nana_ui_core::DisplaySpec::None);
                    }
                    *s.layout_mut() = layout;
                    let surf = surface_from_spec(&ctx, &resolved.surface);
                    restyle_surface(s, &surf);
                    reapply_surface_owned_style_ops(&presentation.root_patch, s.layout_mut());
                    reapply_surface_owned_style_ops(&presentation.surface_patch, s.layout_mut());
                    rewrite_layout_asset_urls(s.layout_mut(), &ctx.urls);
                });
            }
            track_root_size(el, size_tracker)
        },
    )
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
fn resolve_text_leaf_style(
    ctx: &KitContext,
    component: KitComponent,
    part_name: &str,
    role: KitTextRole,
    density: KitDensity,
    active: bool,
    variant: Option<&str>,
    truncating: bool,
    tabular: bool,
) -> NodeStyle {
    let resolved = ctx.resolve_component(component, density, variant);
    let mut spec = match role {
        KitTextRole::Heading => resolved.heading,
        KitTextRole::Body => resolved.body,
        KitTextRole::Meta => resolved.meta,
    };
    let extra = if component == KitComponent::NanaListItem && active {
        &[("active", "true"), ("selected", "true")][..]
    } else {
        &[][..]
    };
    let patch = ctx.css_patch(component, part_name, density, variant, extra);
    patch.apply_to_text(&mut spec);
    let mut style = ctx.text_style(&spec, None, None);
    apply_node_text_style_with_materials(&ctx.skin, &patch, &mut style, ctx.materials_enabled);
    if truncating {
        Arc::make_mut(&mut style.layout).white_space = WhiteSpaceSpec::Nowrap;
    }
    if tabular {
        tnum(Arc::make_mut(&mut style.layout));
    }
    style
}

#[allow(clippy::too_many_arguments)]
fn reactive_text_leaf(
    ctx: &KitContext,
    component: KitComponent,
    part_name: &'static str,
    role: KitTextRole,
    initial: String,
    truncating: bool,
    tabular: bool,
    props: &KitProps,
    prop_keys: &'static [&'static str],
) -> AnyView {
    let active = component == KitComponent::NanaListItem && props.active;
    let style_extra = if active {
        &[("active", "true"), ("selected", "true")][..]
    } else {
        &[][..]
    };
    let reactive_part = ctx.part_needs_reactive_style(
        component,
        part_name,
        props.density,
        props.variant.as_deref(),
        style_extra,
    );
    let st = resolve_text_leaf_style(
        ctx,
        component,
        part_name,
        role,
        props.density,
        props.active,
        props.variant.as_deref(),
        truncating,
        tabular,
    );
    let Some(reader) = props.reactive.as_ref() else {
        if !reactive_part {
            return single_line_text(initial, st, truncating);
        }
        let mut t = Text::new(initial).style(st);
        if truncating {
            t = t.truncating();
        }
        let ctx_bind = ctx.clone();
        let density = props.density;
        let active = props.active;
        let static_variant = props.variant.clone();
        return widget(t)
            .bind(move |t: &mut Text| {
                let next = resolve_text_leaf_style(
                    &ctx_bind,
                    component,
                    part_name,
                    role,
                    density,
                    active,
                    static_variant.as_deref(),
                    truncating,
                    tabular,
                );
                if t.style != next {
                    t.style = next;
                }
            })
            .into_any();
    };
    let dynamic_text = reader.has_dynamic(prop_keys);
    let dynamic_variant = reader.has_dynamic(&["variant"]);
    if !reactive_part && !dynamic_text && !dynamic_variant {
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
    let static_active = props.active;
    widget(t)
        .bind(move |t: &mut Text| {
            if dynamic_text
                && let Some(next) = reader.first_text(prop_keys)
                && t.value != next
            {
                t.value = next;
            }
            if reactive_part || dynamic_variant {
                let variant = reader
                    .has_dynamic(&["variant"])
                    .then(|| reader.text("variant"))
                    .flatten()
                    .or_else(|| static_variant.clone());
                let active = component == KitComponent::NanaListItem
                    && reader
                        .has_dynamic(&["active"])
                        .then(|| reader.bool("active"))
                        .flatten()
                        .unwrap_or(static_active);
                let next_st = resolve_text_leaf_style(
                    &ctx,
                    component,
                    part_name,
                    role,
                    density,
                    active,
                    variant.as_deref(),
                    truncating,
                    tabular,
                );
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
    let extra = static_component_states(component, props);
    let root_patch = ctx.css_patch(
        component,
        "root",
        props.density,
        props.variant.as_deref(),
        &extra,
    );
    if root_patch.hidden() {
        return widget(Stack::row(0.0)).into_any();
    }
    let motion_node = ctx
        .skin
        .compiled_style()
        .has_runtime_animations()
        .then(|| {
            let surface_patch = ctx.css_patch(
                component,
                "surface",
                props.density,
                props.variant.as_deref(),
                &extra,
            );
            css_motion_node(
                &ctx.skin,
                [&root_patch, &surface_patch],
                kit_motion_suppressed(ctx),
            )
        })
        .flatten();
    let mut effective = props.clone();
    root_patch.apply_to_layout(&mut effective.layout);
    // The template's own padding stands. A surface container without one takes
    // the skin's when it lays itself out, where `surface` outranks the root.
    effective.layout.padding = if matches!(
        component,
        KitComponent::NanaProgress
            | KitComponent::NanaDivider
            | KitComponent::NanaAvatar
            | KitComponent::NanaCanvas
    ) {
        props.layout.padding.or(effective.layout.padding)
    } else {
        props.layout.padding
    };
    // A skin's `min-height` is a meter's or rule's default thickness; the one
    // a template asks for replaces it.
    if props.thickness.is_some()
        && matches!(
            component,
            KitComponent::NanaProgress | KitComponent::NanaDivider
        )
    {
        effective.layout.min_height = props.layout.min_height;
    }
    let rendered = match component {
        KitComponent::NanaFrame => render_nana_frame(ctx, &effective, slots),
        KitComponent::NanaPanel => render_nana_panel(ctx, &effective, slots),
        KitComponent::NanaCard => render_nana_card(ctx, &effective, slots),
        KitComponent::NanaBadge => render_nana_badge(ctx, &effective, slots),
        KitComponent::NanaProgress => render_nana_progress(ctx, &effective, slots),
        KitComponent::NanaDivider => render_nana_divider(ctx, &effective, slots),
        KitComponent::NanaAvatar => render_nana_avatar(ctx, &effective, slots),
        KitComponent::NanaHeader => render_nana_header(ctx, &effective, slots),
        KitComponent::NanaListItem => render_nana_list_item(ctx, &effective, slots),
        KitComponent::NanaAlert => render_nana_alert(ctx, &effective, slots),
        KitComponent::NanaStat => render_nana_stat(ctx, &effective, slots),
        KitComponent::NanaCanvas => render_nana_canvas(ctx, &effective, slots),
    };
    if let Some(node) = motion_node {
        widget(Stack::column(0.0))
            .node_ref(node)
            .children(rendered)
            .into_any()
    } else {
        rendered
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
    let content = wrap_styled_children(
        ctx,
        KitComponent::NanaFrame,
        "content",
        props.density,
        props.variant.as_deref(),
        &[],
        Stack::column(0.0),
        slots.default,
    );
    build_surface_container(
        ctx,
        KitComponent::NanaFrame,
        &resolved,
        stack,
        props,
        slots.decor,
        content,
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
    let title_view = slots.title.or_else(|| {
        props.title.as_ref().map(|title| {
            reactive_text_leaf(
                ctx,
                KitComponent::NanaPanel,
                "title",
                KitTextRole::Heading,
                title.clone(),
                true,
                false,
                props,
                &["title"],
            )
        })
    });
    if let Some(title_view) = title_view {
        children.push(wrap_styled_slot(
            ctx,
            KitComponent::NanaPanel,
            "header",
            props.density,
            props.variant.as_deref(),
            &[],
            title_view,
        ));
    }
    children.extend(wrap_styled_children(
        ctx,
        KitComponent::NanaPanel,
        "body",
        props.density,
        props.variant.as_deref(),
        &[],
        Stack::column(0.0),
        slots.default,
    ));
    if let Some(footer) = slots.footer {
        children.push(wrap_styled_slot(
            ctx,
            KitComponent::NanaPanel,
            "footer",
            props.density,
            props.variant.as_deref(),
            &[],
            footer,
        ));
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
            hdr.push(wrap_styled_slot(
                ctx,
                KitComponent::NanaCard,
                "leading",
                props.density,
                props.variant.as_deref(),
                &[],
                leading,
            ));
        }
        let title_el = slots.title.or_else(|| {
            props.title.as_ref().map(|t| {
                reactive_text_leaf(
                    ctx,
                    KitComponent::NanaCard,
                    "title",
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
            hdr.push(wrap_styled_slot(
                ctx,
                KitComponent::NanaCard,
                "trailing",
                props.density,
                props.variant.as_deref(),
                &[],
                trailing,
            ));
        }
        children.push(render_styled_part(
            ctx,
            KitComponent::NanaCard,
            "header",
            props.density,
            props.variant.as_deref(),
            &[],
            Stack::row(resolved.item_gap)
                .align(AlignSpec::Center)
                .with_layout(|l| {
                    l.width = Some(LengthSpec::Fill);
                    l.min_width = Some(LengthSpec::Px(0.0));
                }),
            hdr,
        ));
    }
    children.extend(wrap_styled_children(
        ctx,
        KitComponent::NanaCard,
        "body",
        props.density,
        props.variant.as_deref(),
        &[],
        Stack::column(0.0),
        slots.default,
    ));
    if let Some(footer) = slots.footer {
        children.push(wrap_styled_slot(
            ctx,
            KitComponent::NanaCard,
            "footer",
            props.density,
            props.variant.as_deref(),
            &[],
            footer,
        ));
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
            "label",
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

fn progress_fill_spec(
    ctx: &KitContext,
    variant: Option<&str>,
    fill_patch: &StylePatch,
) -> SurfaceSpec {
    let mut fill_spec = ctx
        .ds
        .resolve_surface(&SurfaceRole::Fill)
        .cloned()
        .unwrap_or_default();
    if let Some(v) = variant.and_then(KitVariant::parse) {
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
    apply_to_surface(fill_patch, &ctx.skin, &mut fill_spec);
    fill_spec
}

fn progress_fill_color(ctx: &KitContext, variant: Option<&str>, fill_patch: &StylePatch) -> Rgba8 {
    if let Some(color) = fill_patch.flat_fill() {
        return rgba8(color);
    }
    match variant.and_then(KitVariant::parse) {
        Some(KitVariant::Warning | KitVariant::Danger | KitVariant::Muted) => {
            variant_accent_color(ctx, variant)
        }
        _ => ctx
            .ds
            .resolve_surface(&SurfaceRole::Fill)
            .map(|surface| ctx.resolve_color(surface.color))
            .unwrap_or_else(|| variant_accent_color(ctx, variant)),
    }
}

/// 5. `NanaProgress`: linear bar or circular ring progress meter, clamped to caller bounds.
pub fn render_nana_progress(ctx: &KitContext, props: &KitProps, slots: KitSlots) -> AnyView {
    let raw_val = props.progress.unwrap_or(0.0);
    let frac = match props.max {
        Some(m) if m > 0.0 => (raw_val / m).clamp(0.0, 1.0),
        _ => raw_val.clamp(0.0, 1.0),
    };
    let extra = progress_states(props.progress_variant, frac);
    let mut resolved = ctx.resolve_component_with_states(
        KitComponent::NanaProgress,
        props.density,
        props.variant.as_deref(),
        &extra,
    );
    let track_patch = ctx.css_patch(
        KitComponent::NanaProgress,
        "track",
        props.density,
        props.variant.as_deref(),
        &extra,
    );
    apply_patch_to_resolved(&ctx.skin, &mut resolved, &track_patch);
    let fill_patch = ctx.css_patch(
        KitComponent::NanaProgress,
        "fill",
        props.density,
        props.variant.as_deref(),
        &extra,
    );
    let root_reactive = ctx.component_root_needs_reactive_style(KitComponent::NanaProgress, props);
    let thickness = props
        .thickness
        .or(resolved.min_height)
        .unwrap_or(match props.density {
            KitDensity::Compact => 4.0,
            KitDensity::Normal => 6.0,
            KitDensity::Roomy => 8.0,
        })
        // A skin whose meter is a drawing (a row of moons, panes of glass)
        // needs its own height, whatever hairline the template asked for.
        .max(
            track_patch
                .layout
                .min_height
                .and_then(length_px)
                .unwrap_or(0.0),
        )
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

    let live_frac = props
        .reactive
        .clone()
        .filter(|reader| reader.has_dynamic(&["progress", "value", "max", "max_bind", "max-bind"]))
        .map(|reader| -> Arc<dyn Fn() -> f32 + Send + Sync> {
            let static_max = props.max;
            Arc::new(move || compute_frac(&reader, raw_val, static_max))
        });
    let track_shaders = |surf: &Surface, above: bool| {
        meter_shader_views(
            ctx,
            &resolved.surface.shader_effects,
            surf,
            above,
            frac,
            live_frac.clone(),
        )
    };

    match props.progress_variant {
        ProgressVariant::Bar => {
            let track_surf = surface_from_spec(ctx, &resolved.surface);
            let fill_spec = progress_fill_spec(ctx, props.variant.as_deref(), &fill_patch);
            let fill_surf = surface_from_spec(ctx, &fill_spec);
            let mut fill_layers =
                shader_overlay_views(ctx, &fill_spec.shader_effects, &fill_surf, false);
            fill_layers.extend(shader_overlay_views(
                ctx,
                &fill_spec.shader_effects,
                &fill_surf,
                true,
            ));
            let fill_shaded = !fill_layers.is_empty();
            let density = props.density;
            let mut fill_el = widget(fill_surf.stack(Stack::column(0.0)).with_layout(move |l| {
                l.height = Some(LengthSpec::Fill);
                l.width = Some(LengthSpec::Percent(frac * 100.0));
                if fill_shaded {
                    l.position = PositionSpec::Relative;
                }
            }))
            .children(fill_layers);
            let fill_dynamic = ctx.part_needs_reactive_style(
                KitComponent::NanaProgress,
                "fill",
                props.density,
                props.variant.as_deref(),
                &extra,
            ) || props.reactive.as_ref().is_some_and(|reader| {
                reader.has_dynamic(&[
                    "progress", "value", "max", "max_bind", "max-bind", "variant",
                ])
            });
            if fill_dynamic {
                let reader = props.reactive.clone();
                let ctx_fill = ctx.clone();
                let static_val = raw_val;
                let static_max = props.max;
                let static_var = props.variant.clone();
                fill_el = fill_el.bind(move |s: &mut Stack| {
                    let next_frac = reader
                        .as_ref()
                        .map(|reader| compute_frac(reader, static_val, static_max))
                        .unwrap_or(frac);
                    let next_width = LengthSpec::Percent(next_frac * 100.0);
                    let variant = reader
                        .as_ref()
                        .filter(|reader| reader.has_dynamic(&["variant"]))
                        .and_then(|reader| reader.text("variant"))
                        .or_else(|| static_var.clone());
                    let ctx_eval = &ctx_fill;
                    let patch = ctx_eval.css_patch(
                        KitComponent::NanaProgress,
                        "fill",
                        density,
                        variant.as_deref(),
                        &extra,
                    );
                    let spec = progress_fill_spec(ctx_eval, variant.as_deref(), &patch);
                    restyle_surface(s, &surface_from_spec(ctx_eval, &spec));
                    restyle(s, |l| {
                        l.width = Some(next_width);
                    });
                });
            }
            let track_radius = resolved.surface.radius;
            let below_decor = decor_overlay_views(ctx, &resolved.surface, DecorLayer::Below);
            let above_decor = decor_overlay_views(ctx, &resolved.surface, DecorLayer::Above);
            let below_shaders = track_shaders(&track_surf, false);
            let above_shaders = track_shaders(&track_surf, true);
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
            let track_dynamic = root_reactive
                || ctx.part_needs_reactive_style(
                    KitComponent::NanaProgress,
                    "track",
                    props.density,
                    props.variant.as_deref(),
                    &extra,
                )
                || props
                    .reactive
                    .as_ref()
                    .is_some_and(|reader| reader.has_dynamic(&["variant"]));
            if track_dynamic {
                let reader = props.reactive.clone();
                let ctx_track = ctx.clone();
                let density = props.density;
                let static_var = props.variant.clone();
                track_el = track_el.bind(move |s: &mut Stack| {
                    let variant = reader
                        .as_ref()
                        .filter(|reader| reader.has_dynamic(&["variant"]))
                        .and_then(|reader| reader.text("variant"))
                        .or_else(|| static_var.clone());
                    let mut resolved = current_component_style(
                        &ctx_track,
                        KitComponent::NanaProgress,
                        density,
                        variant.as_deref(),
                        false,
                        reader.as_ref(),
                    )
                    .resolved;
                    let patch = ctx_track.css_patch(
                        KitComponent::NanaProgress,
                        "track",
                        density,
                        variant.as_deref(),
                        &extra,
                    );
                    apply_patch_to_resolved(&ctx_track.skin, &mut resolved, &patch);
                    restyle_surface(s, &surface_from_spec(&ctx_track, &resolved.surface));
                });
            }
            if !has_overlay {
                return track_root_size(track_el, ctx.size_tracker)
                    .children(fill_el)
                    .into_any();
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
            track_root_size(track_el, ctx.size_tracker)
                .children(children)
                .into_any()
        }
        ProgressVariant::Ring => {
            let ring_surf = surface_from_spec(ctx, &resolved.surface);
            let resolve_ring_colors = |c_ctx: &KitContext, var: Option<&str>| {
                let mut res = c_ctx.resolve_component_with_states(
                    KitComponent::NanaProgress,
                    props.density,
                    var,
                    &extra,
                );
                let patch = c_ctx.css_patch(
                    KitComponent::NanaProgress,
                    "track",
                    props.density,
                    var,
                    &extra,
                );
                apply_patch_to_resolved(&c_ctx.skin, &mut res, &patch);
                let track_rgba = c_ctx.resolve_color(res.surface.color);
                let fill_rgba = progress_fill_color(c_ctx, var, &fill_patch);
                (c(track_rgba), c(fill_rgba))
            };
            let (track_col, fill_col) = resolve_ring_colors(ctx, props.variant.as_deref());
            let default_side = match props.density {
                KitDensity::Compact => 24.0,
                KitDensity::Normal => 32.0,
                KitDensity::Roomy => 40.0,
            };
            let ring_stack = Stack::column(0.0)
                .width(LengthSpec::Fill)
                .height(LengthSpec::Fill)
                .painter(RingPainter {
                    progress: frac,
                    thickness,
                    track: track_col,
                    fill: fill_col,
                });
            let mut ring = widget(ring_stack);
            let ring_dynamic = root_reactive
                || ctx.part_needs_reactive_style(
                    KitComponent::NanaProgress,
                    "track",
                    props.density,
                    props.variant.as_deref(),
                    &extra,
                )
                || ctx.part_needs_reactive_style(
                    KitComponent::NanaProgress,
                    "fill",
                    props.density,
                    props.variant.as_deref(),
                    &extra,
                )
                || props.reactive.as_ref().is_some_and(|reader| {
                    reader.has_dynamic(&[
                        "progress", "value", "max", "max_bind", "max-bind", "variant",
                    ])
                });
            if ring_dynamic {
                let reader = props.reactive.clone();
                let ctx_ring = ctx.clone();
                let static_val = raw_val;
                let static_max = props.max;
                let static_var = props.variant.clone();
                let density = props.density;
                ring = ring.bind(move |s: &mut Stack| {
                    let next_frac = reader
                        .as_ref()
                        .map(|reader| compute_frac(reader, static_val, static_max))
                        .unwrap_or(frac);
                    let variant = reader
                        .as_ref()
                        .filter(|reader| reader.has_dynamic(&["variant"]))
                        .and_then(|reader| reader.text("variant"))
                        .or_else(|| static_var.clone());
                    let mut res = current_component_style(
                        &ctx_ring,
                        KitComponent::NanaProgress,
                        density,
                        variant.as_deref(),
                        false,
                        reader.as_ref(),
                    )
                    .resolved;
                    let track_patch = ctx_ring.css_patch(
                        KitComponent::NanaProgress,
                        "track",
                        density,
                        variant.as_deref(),
                        &extra,
                    );
                    apply_patch_to_resolved(&ctx_ring.skin, &mut res, &track_patch);
                    let track_rgba = ctx_ring.resolve_color(res.surface.color);
                    let fill_patch = ctx_ring.css_patch(
                        KitComponent::NanaProgress,
                        "fill",
                        density,
                        variant.as_deref(),
                        &extra,
                    );
                    let ctx_eval = &ctx_ring;
                    let fill_rgba = progress_fill_color(ctx_eval, variant.as_deref(), &fill_patch);
                    *s = s.clone().painter(RingPainter {
                        progress: next_frac,
                        thickness,
                        track: c(track_rgba),
                        fill: c(fill_rgba),
                    });
                });
            }
            let below_decor = decor_overlay_views(ctx, &resolved.surface, DecorLayer::Below);
            let above_decor = decor_overlay_views(ctx, &resolved.surface, DecorLayer::Above);
            let below_shaders = track_shaders(&ring_surf, false);
            let above_shaders = track_shaders(&ring_surf, true);
            let mut children = Vec::new();
            children.extend(below_decor);
            children.extend(below_shaders);
            children.push(ring.into_any());
            children.extend(above_shaders);
            children.extend(above_decor);
            if let Some(extra) = wrap_decor_slot(slots.decor) {
                children.push(extra);
            }
            let stack = Stack::column(0.0)
                .width(LengthSpec::Px(default_side))
                .height(LengthSpec::Px(default_side))
                .with_layout(move |l| {
                    l.position = PositionSpec::Relative;
                    l.overflow_x = OverflowSpec::Visible;
                    l.overflow_y = OverflowSpec::Visible;
                    apply_kit_layout_safety(l, &nl, [0.0; 4], None, None, None, None);
                });
            let mut el = widget(stack).children(children);
            if let Some(k) = props.id.as_deref() {
                el = el.key(k.to_owned());
            }
            track_root_size(el, ctx.size_tracker).into_any()
        }
    }
}

/// 6. `NanaDivider`: horizontal or vertical rule. Paints the component
///    surface (colour or gradient, border, shadows) and its decor, so a skin can
///    fade the rule out or hang an ornament on it.
fn orient_divider_surface(vertical: bool, thickness: f32, surface: &mut SurfaceSpec) {
    if !vertical {
        return;
    }
    if let Some(grad) = &mut surface.shape.gradient
        && ((grad.angle - 90.0).abs() < 5.0 || (grad.angle - 270.0).abs() < 5.0)
    {
        grad.angle = 180.0;
    }
    // Horizontal center text strips (like `───`) would poke sideways across
    // a vertical divider; keep only compact marks that stay near the rule.
    surface.decor.retain(|d| {
        let wide_text = !d.text.is_empty()
            && matches!(d.size[0], nanatype_template::Len::Px(w) if w > thickness * 4.0);
        !wide_text
    });
}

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
    orient_divider_surface(vertical, thickness, &mut resolved.surface);
    let surf = surface_from_spec(ctx, &resolved.surface);
    let nl = props.layout.clone();
    let dynamic_style = ctx.component_root_needs_reactive_style(KitComponent::NanaDivider, props)
        || props.reactive.as_ref().is_some_and(|reader| {
            reader.has_dynamic(&["variant"]) || reader.has_dynamic(&["active"])
        });

    let layers = SurfaceLayers {
        below_decor: decor_overlay_views(ctx, &resolved.surface, DecorLayer::Below),
        below_shaders: shader_overlay_views(ctx, &resolved.surface.shader_effects, &surf, false),
        content: Vec::new(),
        above_shaders: shader_overlay_views(ctx, &resolved.surface.shader_effects, &surf, true),
        above_decor: decor_overlay_views(ctx, &resolved.surface, DecorLayer::Above),
        extra_overlays: wrap_decor_slot(slots.decor).into_iter().collect(),
    };
    render_surface_with_layers_by(
        Some(&surf),
        Stack::column(0.0),
        move |l| {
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
        },
        props.id.clone(),
        layers,
        move |mut el| {
            if dynamic_style {
                let ctx = ctx.clone();
                let reader = props.reactive.clone();
                let static_variant = props.variant.clone();
                let density = props.density;
                let static_active = props.active;
                el = el.bind(move |s: &mut Stack| {
                    let mut next = current_component_style(
                        &ctx,
                        KitComponent::NanaDivider,
                        density,
                        static_variant.as_deref(),
                        static_active,
                        reader.as_ref(),
                    )
                    .resolved;
                    orient_divider_surface(vertical, thickness, &mut next.surface);
                    restyle_surface(s, &surface_from_spec(&ctx, &next.surface));
                });
            }
            track_root_size(el, ctx.size_tracker)
        },
    )
}

fn avatar_foreground(ctx: &KitContext, accent_rgba: Rgba8) -> [f32; 4] {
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
    let fg_rgba = avatar_foreground(ctx, accent_rgba);
    let nl = props.layout.clone();
    let has_custom_bounds = nl.width.is_some()
        || nl.height.is_some()
        || nl.position != nanatype_template::PositionMode::Flow
        || !nl.margin.is_unset();

    let avatar_reactive = ctx.component_root_needs_reactive_style(KitComponent::NanaAvatar, props);
    let avatar_style = avatar_reactive.then(|| {
        let ctx = ctx.clone();
        let reader = props.reactive.clone();
        let static_variant = props.variant.clone();
        let density = props.density;
        computed(move || {
            current_component_style(
                &ctx,
                KitComponent::NanaAvatar,
                density,
                static_variant.as_deref(),
                false,
                reader.as_ref(),
            )
        })
    });
    let (below_decor, above_decor, ring) = if let Some(style) = avatar_style {
        (
            vec![reactive_decor_layer(ctx, style, DecorLayer::Below)],
            vec![reactive_decor_layer(ctx, style, DecorLayer::Above)],
            Some(reactive_avatar_ring(ctx, style)),
        )
    } else {
        (
            decor_overlay_views(ctx, &resolved.surface, DecorLayer::Below),
            decor_overlay_views(ctx, &resolved.surface, DecorLayer::Above),
            avatar_ring(ctx, &resolved.surface),
        )
    };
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
        ])
    });
    let inner: Option<AnyView> = if let Some(stage) = ctx.stage {
        if !dynamic_avatar
            && nl.width.is_none()
            && nl.height.is_none()
            && resolved.surface.radius >= 999.0
        {
            let av =
                asset_avatar_with_fg(stage, props.avatar_url.clone(), name, side, accent, fg_rgba);
            if !has_custom_bounds
                && !avatar_reactive
                && props.id.is_none()
                && ring.is_none()
                && !has_decor
                && ctx.size_tracker.is_none()
            {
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
            return attach_id_and_children(stack, props.id.as_deref(), children, ctx.size_tracker);
        }
        Some(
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
                    let url = raw
                        .filter(|s| !s.is_empty())
                        .and_then(|a| resolve_asset_url(stage, &a));
                    let next_layers: Vec<BackgroundImage> = url
                        .map(|u| BackgroundImage::url_with_fit(u, BackgroundImageFit::Cover))
                        .into_iter()
                        .collect();
                    if s.node_style().layout.paint.background_layers != next_layers {
                        s.layout_mut().paint.background_layers = next_layers;
                    }
                })
                .into_any()
            } else {
                reactive_picture(stage, props.avatar_url.clone(), resolved.surface.radius)
            },
        )
    } else {
        None
    };

    let initial: String = name.chars().next().map(String::from).unwrap_or_default();
    let fallback_spec = ctx.style_text_part(
        resolved.heading.clone(),
        KitComponent::NanaAvatar,
        "fallback",
        props.density,
        props.variant.as_deref(),
        &[],
    );
    let mut initial_style =
        ctx.text_style(&fallback_spec, Some((side * 0.48).round().max(10.0)), None);
    Arc::make_mut(&mut initial_style.layout).paint_colors.color =
        Some(nana_ui_core::PaintColor::srgb(fg_rgba));

    let url = props.avatar_url.as_ref().and_then(|raw| {
        ctx.urls
            .get(raw)
            .cloned()
            .or_else(|| (raw.contains("://") || raw.starts_with("data:")).then(|| raw.clone()))
    });
    let initial_url = url.clone();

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
                && let Some(u) = &initial_url
            {
                l.paint.background_layers = vec![BackgroundImage::url_with_fit(
                    u.clone(),
                    BackgroundImageFit::Cover,
                )];
            }
        });
    let mut initial_el = widget(Text::new(initial).decorative().style(initial_style));
    if dynamic_avatar || avatar_reactive {
        let reader = props.reactive.clone();
        let ctx_bind = ctx.clone();
        let static_variant = props.variant.clone();
        let density = props.density;
        let style = avatar_style;
        initial_el = initial_el.bind(move |t: &mut Text| {
            if dynamic_avatar && let Some(reader) = reader.as_ref() {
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
            }
            if let Some(style) = style {
                let presentation = style.get();
                let accent_rgba = ctx_bind.resolve_color(presentation.resolved.surface.color);
                let fg_rgba = avatar_foreground(&ctx_bind, accent_rgba);
                let mut spec = presentation.resolved.heading;
                let patch = ctx_bind.css_patch(
                    KitComponent::NanaAvatar,
                    "fallback",
                    density,
                    static_variant.as_deref(),
                    &[],
                );
                patch.apply_to_text(&mut spec);
                let mut next_style =
                    ctx_bind.text_style(&spec, Some((side * 0.48).round().max(10.0)), None);
                Arc::make_mut(&mut next_style.layout).paint_colors.color =
                    Some(nana_ui_core::PaintColor::srgb(fg_rgba));
                if t.style != next_style {
                    t.style = next_style;
                }
            }
        });
    }
    let mut pic_children = vec![initial_el.into_any()];
    if let Some(inner) = inner {
        pic_children.push(inner);
    }
    let mut pic_el = widget(picture_box);
    if let Some(style) = avatar_style {
        let ctx_bind = ctx.clone();
        let has_stage = ctx.stage.is_some();
        let url = url.clone();
        pic_el = pic_el.bind(move |s: &mut Stack| {
            let presentation = style.get();
            let accent_rgba = ctx_bind.resolve_color(presentation.resolved.surface.color);
            let accent = c(accent_rgba);
            let radius = presentation.resolved.surface.radius;
            restyle(s, |l| {
                l.border_radius = Some(radius);
                l.paint_colors.background = Some(nana_ui_core::PaintColor::srgb(accent));
                if !has_stage {
                    l.paint.background_layers = url
                        .clone()
                        .map(|url| BackgroundImage::url_with_fit(url, BackgroundImageFit::Cover))
                        .into_iter()
                        .collect();
                }
            });
        });
    }
    let pic_el = pic_el.children(pic_children).into_any();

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
    attach_id_and_children(outer, props.id.as_deref(), children, ctx.size_tracker)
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
        row_children.push(wrap_styled_slot(
            ctx,
            KitComponent::NanaHeader,
            "leading",
            props.density,
            props.variant.as_deref(),
            &[],
            leading,
        ));
    }

    let mut title_col = Vec::new();
    if let Some(title_view) = slots.title {
        title_col.push(title_view);
    } else if let Some(title) = &props.title {
        title_col.push(reactive_text_leaf(
            ctx,
            KitComponent::NanaHeader,
            "title",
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
            "subtitle",
            KitTextRole::Meta,
            sub.clone(),
            true,
            false,
            props,
            &["subtitle"],
        ));
    }
    title_col.extend(wrap_styled_children(
        ctx,
        KitComponent::NanaHeader,
        "body",
        props.density,
        props.variant.as_deref(),
        &[],
        Stack::column(0.0),
        slots.default,
    ));

    row_children.push(render_styled_part(
        ctx,
        KitComponent::NanaHeader,
        "titles",
        props.density,
        props.variant.as_deref(),
        &[],
        Stack::column(resolved.item_gap).with_layout(|l| {
            l.flex_grow = Some(1.0);
            l.flex_shrink = Some(1.0);
            l.min_width = Some(LengthSpec::Px(0.0));
            l.overflow_x = OverflowSpec::Hidden;
        }),
        title_col,
    ));

    if let Some(trailing) = slots.trailing {
        row_children.push(wrap_styled_slot(
            ctx,
            KitComponent::NanaHeader,
            "trailing",
            props.density,
            props.variant.as_deref(),
            &[],
            trailing,
        ));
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
    let extra: &[(&'static str, &'static str)] = if props.active {
        &[("active", "true"), ("selected", "true")]
    } else {
        &[]
    };
    let resolved = ctx.resolve_component_with_states(
        KitComponent::NanaListItem,
        props.density,
        props.variant.as_deref(),
        extra,
    );
    let mut row_children = Vec::new();
    if let Some(leading) = slots.leading {
        row_children.push(wrap_styled_slot(
            ctx,
            KitComponent::NanaListItem,
            "leading",
            props.density,
            props.variant.as_deref(),
            extra,
            leading,
        ));
    }

    let mut center_col = Vec::new();
    if let Some(title_view) = slots.title {
        center_col.push(title_view);
    } else if let Some(title) = &props.title {
        center_col.push(reactive_text_leaf(
            ctx,
            KitComponent::NanaListItem,
            "title",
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
            "subtitle",
            KitTextRole::Meta,
            sub.clone(),
            true,
            false,
            props,
            &["subtitle"],
        ));
    }
    center_col.extend(wrap_styled_children(
        ctx,
        KitComponent::NanaListItem,
        "body",
        props.density,
        props.variant.as_deref(),
        extra,
        Stack::column(0.0),
        slots.default,
    ));

    row_children.push(render_styled_part(
        ctx,
        KitComponent::NanaListItem,
        "content",
        props.density,
        props.variant.as_deref(),
        extra,
        Stack::column(resolved.item_gap).with_layout(|l| {
            l.flex_grow = Some(1.0);
            l.flex_shrink = Some(1.0);
            l.min_width = Some(LengthSpec::Px(0.0));
        }),
        center_col,
    ));

    if let Some(trailing) = slots.trailing {
        row_children.push(wrap_styled_slot(
            ctx,
            KitComponent::NanaListItem,
            "trailing",
            props.density,
            props.variant.as_deref(),
            extra,
            trailing,
        ));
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
    let stripe_patch = ctx.css_patch(
        KitComponent::NanaAlert,
        "stripe",
        props.density,
        props.variant.as_deref(),
        &[],
    );
    let stripe_color = stripe_patch.flat_fill().map_or_else(
        || variant_accent_color(ctx, props.variant.as_deref()),
        rgba8,
    );
    let stripe_width = stripe_patch.layout.width.and_then(length_px).unwrap_or(3.0);
    let stripe_radius = stripe_patch
        .radii()
        .map_or_else(|| resolved.surface.radius.min(2.0), |radii| radii[0]);
    let mut stripe_el = widget(Stack::column(0.0).with_layout(move |l| {
        l.width = Some(LengthSpec::Px(stripe_width));
        l.align_self = Some(AlignSpec::Stretch);
        l.min_height = Some(LengthSpec::Px(16.0));
        l.flex_shrink = Some(0.0);
        l.border_radius = Some(stripe_radius);
        l.paint_colors.background = Some(nana_ui_core::PaintColor::srgb(c(stripe_color)));
    }));
    if stripe_patch.flat_fill().is_none()
        && let Some(reader) = props.reactive.as_ref()
        && (reader.has_dynamic(&["variant"]))
    {
        let reader = reader.clone();
        let ctx_stripe = ctx.clone();
        let static_var = props.variant.clone();
        stripe_el = stripe_el.bind(move |s: &mut Stack| {
            let variant = reader.text("variant").or_else(|| static_var.clone());
            let ctx_eval = &ctx_stripe;
            let col = variant_accent_color(ctx_eval, variant.as_deref());
            restyle(s, |l| {
                l.paint_colors.background = Some(nana_ui_core::PaintColor::srgb(c(col)));
            });
        });
    }
    let stripe = stripe_el.into_any();

    let mut row_children = vec![stripe];
    if let Some(leading) = slots.leading {
        row_children.push(wrap_styled_slot(
            ctx,
            KitComponent::NanaAlert,
            "leading",
            props.density,
            props.variant.as_deref(),
            &[],
            leading,
        ));
    }

    let mut body_col = Vec::new();
    if let Some(title_view) = slots.title {
        body_col.push(title_view);
    } else if let Some(title) = &props.title {
        body_col.push(reactive_text_leaf(
            ctx,
            KitComponent::NanaAlert,
            "title",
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
            "body",
            KitTextRole::Body,
            text.clone(),
            false,
            false,
            props,
            &["text"],
        ));
    }
    body_col.extend(slots.default);

    row_children.push(render_styled_part(
        ctx,
        KitComponent::NanaAlert,
        "content",
        props.density,
        props.variant.as_deref(),
        &[],
        Stack::column(resolved.item_gap).with_layout(|l| {
            l.flex_grow = Some(1.0);
            l.flex_shrink = Some(1.0);
            l.min_width = Some(LengthSpec::Px(0.0));
        }),
        body_col,
    ));

    if let Some(trailing) = slots.trailing {
        row_children.push(wrap_styled_slot(
            ctx,
            KitComponent::NanaAlert,
            "trailing",
            props.density,
            props.variant.as_deref(),
            &[],
            trailing,
        ));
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
            "label",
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
            "value",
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
            "delta",
            KitTextRole::Meta,
            delta.clone(),
            true,
            true,
            props,
            &["delta"],
        ));
    }
    if let Some(trailing) = slots.trailing {
        val_row.push(wrap_styled_slot(
            ctx,
            KitComponent::NanaStat,
            "trailing",
            props.density,
            props.variant.as_deref(),
            &[],
            trailing,
        ));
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
    children.extend(wrap_styled_children(
        ctx,
        KitComponent::NanaStat,
        "body",
        props.density,
        props.variant.as_deref(),
        &[],
        Stack::column(0.0),
        slots.default,
    ));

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

static NEXT_CANVAS_PAINTER_REV: AtomicU64 = AtomicU64::new(1);

/// Minimal lock-guarded atomic `Arc` slot for sharing reactive [`CanvasBuffer`]
/// snapshots between the UI binding closure and [`KitCanvasPainter`].
struct ArcSwap<T>(RwLock<Arc<T>>);

impl<T> ArcSwap<T> {
    fn new(val: Arc<T>) -> Self {
        Self(RwLock::new(val))
    }

    fn load(&self) -> Arc<T> {
        Arc::clone(&self.0.read().unwrap_or_else(|e| e.into_inner()))
    }

    fn store(&self, val: Arc<T>) {
        *self.0.write().unwrap_or_else(|e| e.into_inner()) = val;
    }
}

enum CanvasPainterSource {
    Static {
        commands: Vec<DrawCommand>,
        key: u64,
    },
    Reactive {
        slot: Arc<ArcSwap<nanatype_plugins::CanvasBuffer>>,
        key: u64,
    },
}

struct KitCanvasPainter {
    source: CanvasPainterSource,
    padding: [f32; 4],
    radius: f32,
}

/// Slice `commands` starting at the final `DrawCommand::Clear`, so commands
/// emitted before a clear never paint underneath it.
fn effective_draw_commands(commands: &[DrawCommand]) -> &[DrawCommand] {
    match commands
        .iter()
        .rposition(|cmd| matches!(cmd, DrawCommand::Clear { .. }))
    {
        Some(idx) => &commands[idx..],
        None => commands,
    }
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
            source: CanvasPainterSource::Static {
                commands: draw,
                key: hash.finish(),
            },
            padding,
            radius,
        }
    }

    fn from_slot(
        slot: Arc<ArcSwap<nanatype_plugins::CanvasBuffer>>,
        revision: u64,
        padding: [f32; 4],
        radius: f32,
    ) -> Self {
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        padding.map(f32::to_bits).hash(&mut hash);
        radius.to_bits().hash(&mut hash);
        revision.hash(&mut hash);
        Self {
            source: CanvasPainterSource::Reactive {
                slot,
                key: hash.finish(),
            },
            padding,
            radius,
        }
    }

    fn paint_commands(
        cx: &mut PaintContext<'_>,
        commands: &[DrawCommand],
        inner_w: f32,
        inner_h: f32,
        logical_dims: Option<[f32; 2]>,
    ) {
        let (logical_w, logical_h) = match logical_dims {
            Some([w, h]) if w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0 => {
                let sx = inner_w / w;
                let sy = inner_h / h;
                if (sx - 1.0).abs() > 1e-4 || (sy - 1.0).abs() > 1e-4 {
                    cx.scale(sx, sy);
                }
                (w, h)
            }
            _ => (inner_w, inner_h),
        };
        for cmd in effective_draw_commands(commands) {
            match cmd {
                DrawCommand::Clear { color } => {
                    // Commands prior to the final Clear were already skipped;
                    // a transparent Clear leaves the canvas background cleanly
                    // empty without painting an invisible rect.
                    if color[3] > 0 {
                        cx.rounded_rect(
                            LayoutBox {
                                x: 0.0,
                                y: 0.0,
                                width: logical_w,
                                height: logical_h,
                            },
                            0.0,
                            BoxPaint::fill(rgba8_to_f32(*color)),
                        );
                    }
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
                                width: (logical_w - pos[0]).max(1.0),
                                height: (logical_h - pos[1]).max(1.0),
                            },
                            pt,
                        );
                    }
                }
            }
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
        match &self.source {
            CanvasPainterSource::Static { commands, .. } => {
                Self::paint_commands(cx, commands, inner_w, inner_h, None);
            }
            CanvasPainterSource::Reactive { slot, .. } => {
                let buf = slot.load();
                Self::paint_commands(
                    cx,
                    &buf.commands,
                    inner_w,
                    inner_h,
                    Some([buf.width, buf.height]),
                );
            }
        }
        cx.pop_clip();
        cx.restore();
    }

    fn paint_key(&self) -> u64 {
        match &self.source {
            CanvasPainterSource::Static { key, .. } | CanvasPainterSource::Reactive { key, .. } => {
                *key
            }
        }
    }
}

/// 12. `NanaCanvas`: bounded 2D drawing surface clipped to caller dimensions.
pub fn render_nana_canvas(ctx: &KitContext, props: &KitProps, slots: KitSlots) -> AnyView {
    let resolved = ctx.resolve_component(
        KitComponent::NanaCanvas,
        props.density,
        props.variant.as_deref(),
    );
    let canvas_reactive = ctx.component_root_needs_reactive_style(KitComponent::NanaCanvas, props);
    let canvas_style = canvas_reactive.then(|| {
        let ctx = ctx.clone();
        let reader = props.reactive.clone();
        let static_variant = props.variant.clone();
        let density = props.density;
        computed(move || {
            current_component_style(
                &ctx,
                KitComponent::NanaCanvas,
                density,
                static_variant.as_deref(),
                false,
                reader.as_ref(),
            )
        })
    });
    let surf = surface_from_spec(ctx, &resolved.surface);
    let (below_decor, below_shaders, above_shaders, above_decor) = if let Some(style) = canvas_style
    {
        (
            vec![reactive_decor_layer(ctx, style, DecorLayer::Below)],
            vec![reactive_shader_layer(ctx, style, false)],
            vec![reactive_shader_layer(ctx, style, true)],
            vec![reactive_decor_layer(ctx, style, DecorLayer::Above)],
        )
    } else {
        (
            decor_overlay_views(ctx, &resolved.surface, DecorLayer::Below),
            shader_overlay_views(ctx, &resolved.surface.shader_effects, &surf, false),
            shader_overlay_views(ctx, &resolved.surface.shader_effects, &surf, true),
            decor_overlay_views(ctx, &resolved.surface, DecorLayer::Above),
        )
    };
    let layers = SurfaceLayers {
        below_decor,
        below_shaders,
        content: slots.default,
        above_shaders,
        above_decor,
        extra_overlays: wrap_decor_slot(slots.decor).into_iter().collect(),
    };
    let clearance = decor_clearance(&resolved.surface.decor);
    let nl = props.layout.clone();
    let layout_nl = nl.clone();
    let base_pad = nl.padding.unwrap_or(resolved.padding).to_ltrb();
    let pad = [
        base_pad[0].max(clearance[0]),
        base_pad[1].max(clearance[1]),
        base_pad[2].max(clearance[2]),
        base_pad[3].max(clearance[3]),
    ];
    let mut stack = surface_stack(Some(&surf), Stack::column(0.0), move |l| {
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
    let radius = resolved.surface.radius;
    let reactive_canvas = props.canvas_signal.map(|canvas_sig| {
        let initial_buf = canvas_sig.get_untracked();
        let initial_ptr = Arc::as_ptr(&initial_buf) as usize;
        let slot = Arc::new(ArcSwap::new(initial_buf));
        let initial_rev = NEXT_CANVAS_PAINTER_REV.fetch_add(1, Ordering::Relaxed);
        (canvas_sig, initial_ptr, slot, initial_rev)
    });
    if let Some((_, _, ref slot, initial_rev)) = reactive_canvas {
        stack = stack.painter(KitCanvasPainter::from_slot(
            Arc::clone(slot),
            initial_rev,
            pad,
            radius,
        ));
    } else if !props.draw.is_empty() {
        stack = stack.painter(KitCanvasPainter::from_static(
            props.draw.clone(),
            pad,
            radius,
        ));
    }

    let mut el = widget(stack);
    if let Some(k) = &props.id {
        el = el.key(k.clone());
    }
    let style_slot = reactive_canvas
        .as_ref()
        .map(|(_, _, slot, _)| Arc::clone(slot));
    if let Some((canvas_sig, initial_ptr, slot, _)) = reactive_canvas {
        let last_ptr = AtomicUsize::new(initial_ptr);
        let nl = layout_nl.clone();
        el = el.bind(move |s: &mut Stack| {
            let buf = canvas_sig.get();
            let ptr = Arc::as_ptr(&buf) as usize;
            if last_ptr.swap(ptr, Ordering::Relaxed) != ptr {
                slot.store(buf);
                let next_rev = NEXT_CANVAS_PAINTER_REV.fetch_add(1, Ordering::Relaxed);
                let mut next_pad = pad;
                let mut next_radius = radius;
                if let Some(style) = canvas_style {
                    let presentation = style.get();
                    let mut next_nl = nl.clone();
                    presentation.root_patch.apply_to_layout(&mut next_nl);
                    next_nl.padding = nl.padding.or(next_nl.padding);
                    let resolved = &presentation.resolved;
                    let clearance = decor_clearance(&resolved.surface.decor);
                    let base_pad = next_nl.padding.unwrap_or(resolved.padding).to_ltrb();
                    next_pad = [
                        base_pad[0].max(clearance[0]),
                        base_pad[1].max(clearance[1]),
                        base_pad[2].max(clearance[2]),
                        base_pad[3].max(clearance[3]),
                    ];
                    next_radius = resolved.surface.radius;
                }
                *s = s.clone().painter(KitCanvasPainter::from_slot(
                    Arc::clone(&slot),
                    next_rev,
                    next_pad,
                    next_radius,
                ));
            }
        });
    }
    if let Some(style) = canvas_style {
        let ctx = ctx.clone();
        let nl = layout_nl.clone();
        let draw = props.draw.clone();
        el = el.bind(move |s: &mut Stack| {
            let presentation = style.get();
            let resolved = &presentation.resolved;
            let mut next_nl = nl.clone();
            presentation.root_patch.apply_to_layout(&mut next_nl);
            next_nl.padding = nl.padding.or(next_nl.padding);
            let clearance = decor_clearance(&resolved.surface.decor);
            let base_pad = next_nl.padding.unwrap_or(resolved.padding).to_ltrb();
            let pad = [
                base_pad[0].max(clearance[0]),
                base_pad[1].max(clearance[1]),
                base_pad[2].max(clearance[2]),
                base_pad[3].max(clearance[3]),
            ];
            restyle(s, |l| {
                l.position = PositionSpec::Relative;
                l.overflow_x = OverflowSpec::Hidden;
                l.overflow_y = OverflowSpec::Hidden;
                if next_nl.width.is_none() {
                    l.width = Some(LengthSpec::Px(64.0));
                }
                if next_nl.height.is_none() {
                    l.height = Some(LengthSpec::Px(32.0));
                }
                apply_kit_layout_safety(
                    l,
                    &next_nl,
                    pad,
                    resolved.min_width,
                    resolved.max_width,
                    resolved.min_height,
                    resolved.max_height,
                );
            });
            restyle_surface(s, &surface_from_spec(&ctx, &resolved.surface));
            let radius = resolved.surface.radius;
            if let Some(slot) = &style_slot {
                let rev = NEXT_CANVAS_PAINTER_REV.fetch_add(1, Ordering::Relaxed);
                *s = s.clone().painter(KitCanvasPainter::from_slot(
                    Arc::clone(slot),
                    rev,
                    pad,
                    radius,
                ));
            } else if !draw.is_empty() {
                *s = s
                    .clone()
                    .painter(KitCanvasPainter::from_static(draw.clone(), pad, radius));
            }
        });
    }
    track_root_size(el, ctx.size_tracker)
        .children(layers.into_views())
        .into_any()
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
    fn css_nt_material_projects_to_the_text_leaf_style() {
        fn leak(value: &str) -> &'static [u8] {
            Box::leak(value.as_bytes().to_vec().into_boxed_slice())
        }
        let package = leak(
            r#"
format = 1
schema = 6
id = "test.text-material"
version = "1.0.0"
min_app = "1.0.0"
capabilities = ["skin"]
"#,
        );
        let files = Arc::new(nanatype_pkg::MemoryFiles::new(&[
            ("package.toml", package),
            (
                "skin.toml",
                leak(
                    r#"
[materials.green]
source = "green.wgsl"
params = []
textures = []
"#,
                ),
            ),
            (
                "green.wgsl",
                leak(
                    "fn material(i: MaterialInput) -> vec4<f32> { return vec4<f32>(0., 1., 0., 1.); }",
                ),
            ),
            (
                "skin.ntcss",
                leak(
                    r#"
nana-badge {
  background: transparent;
}
nana-badge[part="label"] {
  color: #000000;
  -nt-material: material("green");
}
"#,
                ),
            ),
        ]));
        let loaded = nanatype_skin::load(
            files,
            nanatype_pkg::SkinOrigin::Builtin,
            &(),
            env!("CARGO_PKG_VERSION"),
        )
        .expect("material test skin loads");
        let mut ctx = KitContext::new(loaded.skin);
        ctx.materials_enabled = true;
        let style = resolve_text_leaf_style(
            &ctx,
            KitComponent::NanaBadge,
            "label",
            KitTextRole::Body,
            KitDensity::Normal,
            false,
            None,
            true,
            false,
        );
        let expected = crate::ui::materials::resolve(&ctx.skin, Some("green"))
            .expect("the CSS material resolves through the skin registry");
        assert_eq!(
            style
                .layout
                .paint
                .text_material
                .as_ref()
                .map(|material| material.key()),
            Some(expected.key()),
            "the public text part must project -nt-material into the Text node"
        );
    }

    #[test]
    fn a_template_padding_outranks_the_skin_and_the_skin_fills_in_for_none() {
        use nanatype_template::{Edges, Spacing};

        let mut skin_rule = StylePatch::default();
        skin_rule.layout.padding_left = Some(LengthSpec::Px(16.0));
        skin_rule.layout.padding_top = Some(LengthSpec::Px(12.0));
        skin_rule.layout.padding_right = Some(LengthSpec::Px(16.0));
        skin_rule.layout.padding_bottom = Some(LengthSpec::Px(12.0));
        let padding = |nl: &NodeLayout| {
            component_root_node_layout(nl, &StylePatch::default(), &skin_rule).padding
        };
        assert_eq!(
            padding(&NodeLayout::default()),
            Edges::vh(12.0, 16.0).into()
        );
        let template = |padding| NodeLayout {
            padding,
            ..NodeLayout::default()
        };
        assert_eq!(
            padding(&template(Edges::all(24.0).into())),
            Edges::all(24.0).into()
        );
        assert_eq!(
            padding(&template(Spacing {
                left: Some(24.0),
                ..Spacing::default()
            })),
            Edges::trbl(12.0, 16.0, 12.0, 24.0).into()
        );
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
    fn container_measurement_is_scoped_to_components_the_query_can_reach() {
        fn leak(value: &str) -> &'static [u8] {
            Box::leak(value.as_bytes().to_vec().into_boxed_slice())
        }
        let package = leak(
            r#"
format = 1
schema = 6
id = "test.container-scope"
version = "1.0.0"
min_app = "1.0.0"
capabilities = ["skin"]
"#,
        );
        let css = leak(
            r#"
nana-card {
  container-name: card;
  container-type: inline-size;
}
@container card (min-width: 400px) {
  nana-card[part="surface"] {
    background: #00ff00;
  }
}
"#,
        );
        let files = Arc::new(nanatype_pkg::MemoryFiles::new(&[
            ("package.toml", package),
            ("skin.ntcss", css),
        ]));
        let loaded = nanatype_skin::load(
            files,
            nanatype_pkg::SkinOrigin::Builtin,
            &(),
            env!("CARGO_PKG_VERSION"),
        )
        .expect("query skin loads");
        let ctx = KitContext::new(loaded.skin);

        let card_props = KitProps::default();
        let (card_type, card_names) =
            ctx.root_container_declaration(KitComponent::NanaCard, &card_props);
        let card_source =
            ContainerSource::new(crate::ui::scene::style_runtime::ContainerBoxState {
                measured: None,
                container_type: card_type,
                names: card_names,
            });
        assert_eq!(
            ctx.relevant_container_sources(KitComponent::NanaCard, &card_props, &[card_source],)
                .len(),
            1,
            "the card owns the named container queried by its surface rule"
        );

        let badge_props = KitProps::default();
        let (badge_type, badge_names) =
            ctx.root_container_declaration(KitComponent::NanaBadge, &badge_props);
        let badge_source =
            ContainerSource::new(crate::ui::scene::style_runtime::ContainerBoxState {
                measured: None,
                container_type: badge_type,
                names: badge_names.clone(),
            });
        assert!(
            ctx.relevant_container_sources(KitComponent::NanaBadge, &badge_props, &[badge_source],)
                .is_empty(),
            "an unrelated component must not subscribe to SizeChanged for another component's query"
        );
        assert_eq!(badge_type, ContainerType::Size);
        assert!(badge_names.is_empty());
    }

    #[test]
    fn a_container_band_that_matches_neither_end_is_still_tracked() {
        let files = Arc::new(nanatype_pkg::MemoryFiles::new(&[
            (
                "package.toml",
                br#"
format = 1
schema = 6
id = "test.container-band"
version = "1.0.0"
min_app = "1.0.0"
capabilities = ["skin"]
"#,
            ),
            (
                "skin.ntcss",
                br#"
@container (min-width: 200px) and (max-width: 400px) {
  nana-card[part="surface"] { background: #00ff00; }
  nana-badge[part="label"] { color: #00ff00; }
}
"#,
            ),
        ]));
        let loaded = nanatype_skin::load(
            files,
            nanatype_pkg::SkinOrigin::Builtin,
            &(),
            env!("CARGO_PKG_VERSION"),
        )
        .expect("band skin loads");
        let mut ctx = KitContext::new(loaded.skin);
        let props = KitProps::default();
        let source = ContainerSource::new(Default::default());
        assert_eq!(
            ctx.relevant_container_sources(KitComponent::NanaCard, &props, &[source])
                .len(),
            1
        );
        ctx.reactive_style = Some(ReactiveStyleContext {
            viewport: nana_ui::runtime::view::signal([800.0, 600.0]),
            reduced_motion: nana_ui::runtime::view::signal(false),
            containers: Arc::from(vec![source]),
        });
        assert!(ctx.component_root_needs_reactive_style(KitComponent::NanaCard, &props));
        // The badge's own surface is in no query, only its label is.
        assert!(!ctx.component_root_needs_reactive_style(KitComponent::NanaBadge, &props));
        assert!(ctx.part_needs_reactive_style(
            KitComponent::NanaBadge,
            "label",
            props.density,
            None,
            &[],
        ));
    }

    #[test]
    fn v2_stylesheet_overrides_component_surface_and_part_states_at_runtime() {
        fn leak(value: String) -> &'static [u8] {
            Box::leak(value.into_bytes().into_boxed_slice())
        }
        let package = leak(
            "format = 1\nschema = 6\nid = \"test.style\"\nversion = \"1.0.0\"\ncapabilities = [\"skin\"]\n"
                .into(),
        );
        let skin = leak("[meta]\nschema = 6\nid = \"test.style\"\nversion = \"1.0.0\"\n".into());
        let css = leak(
            r#"
nana-card {
  color: var(--text);
}
nana-card[part="surface"] {
  background: #102030;
  border: 4px solid #0f380f;
  border-radius: 0;
}
nana-card[part="title"] {
  color: #abcdef;
  font-family: var(--font-name);
}
nana-list-item[data-active="true"][part="surface"] {
  border-width: 5px;
}
nana-badge[part="surface"] {
  background: #abcdef;
}
nana-progress[part="track"] {
  background: #111111;
}
nana-progress[part="fill"] {
  background: #ff0000;
}
nana-alert[part="stripe"] {
  background: #00ff00;
}
nana-stat[part="value"] {
  color: #123456;
}
"#
            .into(),
        );
        let files = Arc::new(nanatype_pkg::MemoryFiles::new(&[
            ("package.toml", package),
            ("skin.toml", skin),
            ("skin.ntcss", css),
        ]));
        let loaded = nanatype_skin::load(
            files,
            nanatype_pkg::SkinOrigin::Builtin,
            &(),
            env!("CARGO_PKG_VERSION"),
        )
        .expect("v2 skin loads");
        let ctx = KitContext::new(loaded.skin);

        let card = ctx.resolve_component(KitComponent::NanaCard, KitDensity::Normal, None);
        assert_eq!(
            card.surface.color,
            ThemeColor::Rgba("#102030".parse().unwrap())
        );
        assert_eq!(card.surface.border_width, 4.0);
        assert_eq!(card.surface.radius, 0.0);

        let title = ctx.style_text_part(
            TextStyleSpec::default(),
            KitComponent::NanaCard,
            "title",
            KitDensity::Normal,
            None,
            &[],
        );
        assert_eq!(title.color, ThemeColor::Rgba("#abcdef".parse().unwrap()));
        assert_eq!(title.font, nanatype_template::FontRole::Name);

        let active = ctx.resolve_component_with_states(
            KitComponent::NanaListItem,
            KitDensity::Normal,
            None,
            &[("active", "true")],
        );
        assert_eq!(active.surface.border_width, 5.0);

        let ctx_render = ctx.clone();
        let id = DocumentId::new(2).unwrap();
        let mut doc = RuntimeDocument::new(id);
        doc.context_mut()
            .mount_view_root(id, move || {
                render_kit_component(
                    KitComponent::NanaFrame,
                    &ctx_render,
                    &KitProps {
                        layout: NodeLayout {
                            width: Some(SizeSpec::Px(280.0)),
                            ..NodeLayout::default()
                        },
                        ..Default::default()
                    },
                    KitSlots {
                        default: vec![
                            render_kit_component(
                                KitComponent::NanaCard,
                                &ctx_render,
                                &KitProps {
                                    title: Some("Styled Card".into()),
                                    ..Default::default()
                                },
                                KitSlots {
                                    trailing: Some(render_kit_component(
                                        KitComponent::NanaBadge,
                                        &ctx_render,
                                        &KitProps {
                                            label: Some("LIVE".into()),
                                            ..Default::default()
                                        },
                                        KitSlots::default(),
                                    )),
                                    ..Default::default()
                                },
                            ),
                            render_kit_component(
                                KitComponent::NanaListItem,
                                &ctx_render,
                                &KitProps {
                                    title: Some("Styled Row".into()),
                                    active: true,
                                    ..Default::default()
                                },
                                KitSlots::default(),
                            ),
                            render_kit_component(
                                KitComponent::NanaProgress,
                                &ctx_render,
                                &KitProps {
                                    progress: Some(0.6),
                                    ..Default::default()
                                },
                                KitSlots::default(),
                            ),
                            render_kit_component(
                                KitComponent::NanaAlert,
                                &ctx_render,
                                &KitProps {
                                    title: Some("Styled Alert".into()),
                                    text: Some("Body".into()),
                                    ..Default::default()
                                },
                                KitSlots::default(),
                            ),
                            render_kit_component(
                                KitComponent::NanaStat,
                                &ctx_render,
                                &KitProps {
                                    label: Some("TOTAL".into()),
                                    value: Some("42".into()),
                                    ..Default::default()
                                },
                                KitSlots::default(),
                            ),
                        ],
                        ..Default::default()
                    },
                )
            })
            .unwrap();
        let mut session = RuntimeAgentSession::new(doc, 320, 180).unwrap();
        let pixels = session.screenshot_rgba().unwrap();
        assert!(
            pixels
                .1
                .as_chunks::<4>()
                .0
                .iter()
                .any(|pixel| pixel[3] != 0),
            "styled component rendered an empty surface"
        );
        let dump = session.accessibility_dump();
        let labels: Vec<&str> = dump
            .iter()
            .filter_map(|node| node.label.as_deref())
            .collect();
        for expected in ["Styled Card", "LIVE", "Styled Row", "Styled Alert", "42"] {
            assert!(
                labels.contains(&expected),
                "missing v2-styled label `{expected}` in {labels:?}"
            );
        }
    }

    #[test]
    fn slot_text_takes_the_style_of_the_part_it_replaces() {
        let skin = SkinRegistry::new(None, env!("CARGO_PKG_VERSION"))
            .load("nanatype.crayon")
            .unwrap()
            .skin;
        let ctx = KitContext::new(skin);
        let badge = |variant| ctx.slot_text(KitComponent::NanaBadge, KitDensity::Normal, variant);
        let patch = |variant| {
            ctx.css_patch(
                KitComponent::NanaBadge,
                "label",
                KitDensity::Normal,
                variant,
                &[],
            )
        };
        for variant in [None, Some("accent")] {
            let mut label = TextStyleSpec::default();
            patch(variant).apply_to_text(&mut label);
            assert_eq!(badge(variant).size, label.size);
            assert_eq!(badge(variant).color, label.color);
        }
        assert_ne!(badge(None).color, badge(Some("accent")).color);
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
                                                    KitComponent::NanaProgress,
                                                    &ctx_render,
                                                    &KitProps {
                                                        progress: Some(0.65),
                                                        progress_variant: ProgressVariant::Ring,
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
    fn kit_canvas_painter_respects_clear_and_logical_dimensions() {
        let cmds = vec![
            DrawCommand::Rect {
                rect: [0.0, 0.0, 100.0, 50.0],
                color: [255, 0, 0, 255],
            },
            DrawCommand::Clear {
                color: [0, 0, 0, 0],
            },
            DrawCommand::Rect {
                rect: [10.0, 5.0, 20.0, 10.0],
                color: [0, 255, 0, 255],
            },
        ];
        let sliced = effective_draw_commands(&cmds);
        assert_eq!(sliced.len(), 2);
        assert!(matches!(
            sliced[0],
            DrawCommand::Clear {
                color: [0, 0, 0, 0]
            }
        ));
        assert!(matches!(
            sliced[1],
            DrawCommand::Rect {
                color: [0, 255, 0, 255],
                ..
            }
        ));

        // Verify reactive CanvasBuffer renders with logical dimension scaling and
        // updates paint_key when ArcSwap receives a new buffer.
        let id = DocumentId::new(1).unwrap();
        let mut doc = RuntimeDocument::new(id);
        let initial = Arc::new(nanatype_plugins::CanvasBuffer {
            id: "meter".into(),
            width: 200.0,
            height: 100.0,
            commands: vec![
                DrawCommand::Rect {
                    rect: [0.0, 0.0, 200.0, 100.0],
                    color: [255, 0, 0, 255],
                },
                DrawCommand::Clear {
                    color: [0, 0, 0, 0],
                },
                DrawCommand::Rect {
                    rect: [0.0, 0.0, 200.0, 100.0],
                    color: [20, 200, 80, 255],
                },
            ],
        });
        let sig = nana_ui::runtime::view::signal(initial);
        let ctx = KitContext::new(Arc::new(PreparedSkin::default()));
        doc.context_mut()
            .mount_view_root(id, move || {
                render_kit_component(
                    KitComponent::NanaCanvas,
                    &ctx,
                    &KitProps {
                        id: Some("logical_canvas".into()),
                        layout: NodeLayout {
                            width: Some(SizeSpec::Px(100.0)),
                            height: Some(SizeSpec::Px(50.0)),
                            padding: nanatype_template::Edges::ZERO.into(),
                            ..Default::default()
                        },
                        canvas_signal: Some(sig),
                        ..Default::default()
                    },
                    KitSlots::default(),
                )
            })
            .unwrap();

        let mut session = RuntimeAgentSession::new(doc, 120, 70).unwrap();
        let (size1, pixels1) = session.screenshot_rgba().unwrap();
        // Inside the 100x50 canvas, the green rect (scaled from 200x100 logical coords)
        // must cover pixel (50, 25) cleanly and NOT show the pre-clear red rect.
        let idx = ((25 * size1.width + 50) * 4) as usize;
        assert!(
            pixels1[idx + 1] > 150 && pixels1[idx] < 80,
            "expected green scaled rect at (50, 25), got {:?}",
            &pixels1[idx..idx + 4]
        );

        // Swap in a transparent clear with no subsequent fill; pre-clear green must disappear.
        sig.set(Arc::new(nanatype_plugins::CanvasBuffer {
            id: "meter".into(),
            width: 200.0,
            height: 100.0,
            commands: vec![
                DrawCommand::Rect {
                    rect: [0.0, 0.0, 200.0, 100.0],
                    color: [20, 200, 80, 255],
                },
                DrawCommand::Clear {
                    color: [0, 0, 0, 0],
                },
            ],
        }));
        let (_size2, pixels2) = session.screenshot_rgba().unwrap();
        assert!(
            pixels2[idx + 1] < 120,
            "transparent clear should erase earlier green rect at (50, 25), got {:?}",
            &pixels2[idx..idx + 4]
        );
    }
}
