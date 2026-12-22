//! Host-side adaptation from the compiled NanaUI style model to the scene
//! renderer's drawing primitives.
//!
//! CSS parsing, variables, cascade, and standard property lowering all happen
//! in `nanatype-style`/`nana-ui-css`. This module only projects the resulting
//! typed operations into the renderer's [`SurfaceSpec`] and layout nodes.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use crate::ui::surface::Surface;
use nana_ui::runtime::view::{Signal, signal};
use nana_ui::runtime::{NodeStyle, TextHorizontalAlignment};
use nana_ui_core::{
    AlignSpec, BackgroundImage, ContainerType, DisplaySpec, LayoutStyle, LengthSpec, MaterialRef,
    MediaEnv, PaintColor, PaintTransform, StyleOp, VisibilitySpec,
};
use nanatype_skin::PreparedSkin;
use nanatype_style::{
    CompiledAnimation, CompiledSkinStyle, ContainerContext, DecorAnchor, NanaStyleOp, PartId,
    PartNode, PartTree, ShaderTarget, StyleResolveEnv, StyleSource,
};
use nanatype_template::{
    Anchor, BorderStyleSpec, DecorLayer, DecorMotionKind, DecorMotionSpec, DecorSpec, Len,
    SurfaceSpec, TextAlign,
};

pub(crate) use nanatype_skin::part_style::{
    StylePatch, container_declaration, contour_preset, gradient_spec, host_part_env,
    host_part_states, length_px, nine_slice, qualify_patch_resources, resolve_host_part_style,
    resolve_part_with_scratch, rgba8, shadow_spec, theme_color,
};

/// Write what `patch` declares over the surface `out`.
pub(crate) fn apply_to_surface(patch: &StylePatch, skin: &PreparedSkin, out: &mut SurfaceSpec) {
    if let Some(gradient) = patch.gradient() {
        out.shape.gradient = Some(gradient_spec(gradient));
    } else if patch.fill().is_some() {
        out.shape.gradient = None;
    }
    if let Some(color) = patch.fill() {
        out.color = theme_color(color);
    }
    if let Some(color) = patch.border_color() {
        out.border_color = theme_color(color);
    }
    if let Some(widths) = patch.border_widths(out.shape.border_widths(out.border_width)) {
        out.border_width = widths.into_iter().fold(0.0_f32, f32::max);
        out.shape.border_widths = Some(widths);
    }
    if let Some(style) = patch.border_style() {
        out.shape.border_style = style;
    }
    if let Some(radii) = patch.radii() {
        out.radius = radii[0];
        out.shape.radii = Some(radii);
    }
    let shadows = &patch.layout.paint.box_shadows;
    if !shadows.is_empty() {
        out.shape.shadows = shadows.iter().map(shadow_spec).collect();
    }
    for op in &patch.nana_ops {
        apply_nana_op_to_surface(skin, out, op);
    }
}

/// Host-owned projection of one compiled public part.
///
/// The compiled style model is intentionally independent from the scene
/// renderer. This is the only place that turns a resolved part into the
/// renderer's surface, decoration, shader, and text-material channels.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct HostPartPresentation {
    /// Surface paint and its ordered decoration/shader attachments.
    pub(crate) surface: Surface,
    /// `-nt-material` when this part owns a text channel.
    pub(crate) text_material: Option<MaterialRef>,
}

impl HostPartPresentation {
    pub(crate) fn from_patch(
        skin: &Arc<PreparedSkin>,
        patch: &StylePatch,
        urls: &HashMap<String, String>,
        materials_enabled: bool,
    ) -> Self {
        let mut surface = Surface::default();
        // Motion is attached by the surrounding host wrapper (which owns the
        // reduced-motion gate); this presentation is the paint/channel model.
        apply_surface_style_with(skin, materials_enabled, patch, &mut surface, urls, true);
        Self {
            surface,
            text_material: project_text_material(skin, patch, materials_enabled).flatten(),
        }
    }

    pub(crate) fn has_text_material_declaration(patch: &StylePatch) -> bool {
        patch
            .nana_ops
            .iter()
            .any(|op| matches!(op, NanaStyleOp::Material(_)))
    }
}

/// Resolve one `-nt-material` source through the skin's prepared registry.
fn resolve_material_source(
    skin: &PreparedSkin,
    source: &StyleSource,
    materials_enabled: bool,
) -> Option<MaterialRef> {
    if !materials_enabled {
        return None;
    }
    let name = match source {
        StyleSource::None => return None,
        StyleSource::Named(name) => Some(name.as_ref()),
        StyleSource::Resource(resource) => skin.materials.iter().find_map(|(name, spec)| {
            (spec.source == resource.path.as_ref()
                || resource
                    .path
                    .ends_with(spec.source.trim_start_matches("pkg:")))
            .then_some(name.as_str())
        }),
    };
    crate::ui::materials::resolve(skin, name)
}

/// `None` means no material declaration was authored. `Some(None)` is an
/// explicit `-nt-material: none` (or a disabled host material policy).
pub(crate) fn project_text_material(
    skin: &PreparedSkin,
    patch: &StylePatch,
    materials_enabled: bool,
) -> Option<Option<MaterialRef>> {
    let mut projected = None;
    for op in &patch.nana_ops {
        let NanaStyleOp::Material(material) = op else {
            continue;
        };
        projected = Some(if matches!(material.source, StyleSource::None) {
            None
        } else {
            resolve_material_source(skin, &material.source, materials_enabled)
        });
    }
    projected
}

/// Re-apply the standard CSS leaves that `Surface::apply` owns at the host
/// boundary. Standard paint fields are already represented by `SurfaceSpec`;
/// transform/opacity/clip-path and multi-layer backgrounds must survive the
/// surface write so compiled CSS is never silently replaced by host defaults.
pub(crate) fn reapply_surface_owned_style_ops(patch: &StylePatch, layout: &mut LayoutStyle) {
    for op in &patch.style_ops {
        if matches!(
            op,
            StyleOp::BackgroundLayers(_)
                | StyleOp::Transform(_)
                | StyleOp::Transform3d(_)
                | StyleOp::Opacity(_)
                | StyleOp::ClipPath(_)
        ) {
            op.apply(layout);
        }
    }
}

/// Project resolved `-nt-decor` operations into the renderer's typed
/// decoration list. The operation order is significant: `ClearDecor` clears
/// the preceding list before subsequent items are appended.
pub(crate) fn css_decor_specs(patch: &StylePatch, layer: DecorLayer) -> Vec<DecorSpec> {
    let css_motion = css_decor_motion(patch);
    let mut specs = Vec::new();
    for op in &patch.nana_ops {
        match op {
            NanaStyleOp::ClearDecor => specs.clear(),
            NanaStyleOp::Decor(decor) => {
                let side = decor
                    .size
                    .and_then(length_px)
                    .filter(|value| value.is_finite() && *value >= 0.0)
                    .unwrap_or(16.0);
                specs.push(DecorSpec {
                    image: Some(decor.resource.path.to_string()),
                    layer,
                    anchor: decor_anchor(decor.anchor.unwrap_or(DecorAnchor::Center)),
                    motion: css_motion,
                    size: [Len::Px(side); 2],
                    opacity: decor.opacity.unwrap_or(1.0).clamp(0.0, 1.0),
                    ..DecorSpec::default()
                });
            }
            NanaStyleOp::DecorSpec(decor) => {
                let mut spec = super::style_runtime_decor::decor_spec(decor);
                if spec.motion.is_none() {
                    spec.motion = css_motion;
                }
                specs.push(spec);
            }
            _ => {}
        }
    }
    specs.retain(|spec| spec.layer == layer);
    specs
}

/// Which rules for host contract `tag` apply at `size` in `states`.
pub(crate) fn host_style_revision(
    skin: &PreparedSkin,
    tag: &str,
    states: &BTreeMap<String, String>,
    size: [f32; 2],
    reduced_motion: bool,
) -> Option<nanatype_style::StyleRevision> {
    let style = skin.compiled_style();
    let contract = skin.part_registry.contract_id_by_tag(tag)?;
    let root = PartNode::new(PartId::new(contract.clone(), "root")).with_states(states.clone());
    let (env, _) = host_part_env(style, &PartTree::new(root), size, reduced_motion);
    Some(style.revision(contract, &env, states))
}

/// The measured box and authored container properties of one host node.
///
/// `None` means the node has not been laid out yet. Container queries stay
/// unmatched until NanaUI reports the real border box through `SizeChanged`;
/// a viewport guess is never substituted for a component or template part.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ContainerBoxState {
    pub measured: Option<[f32; 2]>,
    pub container_type: ContainerType,
    pub names: Vec<Arc<str>>,
}

impl Default for ContainerBoxState {
    fn default() -> Self {
        Self {
            measured: None,
            container_type: ContainerType::Size,
            names: Vec::new(),
        }
    }
}

/// Reactive box metrics for one component/part that descendants can query.
#[derive(Clone, Copy)]
pub(crate) struct ContainerSource {
    state: Signal<ContainerBoxState>,
}

impl ContainerSource {
    pub(crate) fn new(mut state: ContainerBoxState) -> Self {
        sanitize_measured(&mut state);
        Self {
            state: signal(state),
        }
    }

    pub(crate) fn state(self) -> ContainerBoxState {
        self.state.get()
    }

    pub(crate) fn set_state(self, mut state: ContainerBoxState) {
        sanitize_measured(&mut state);
        self.state.set_if_changed(state);
    }
}

fn sanitize_measured(state: &mut ContainerBoxState) {
    if state.measured.is_some_and(|size| {
        !size[0].is_finite() || !size[1].is_finite() || size[0] < 0.0 || size[1] < 0.0
    }) {
        state.measured = None;
    }
}

/// Populate a resolver environment from outer-to-inner container sources.
/// The resolver receives the nearest container first, followed by additional
/// named/ancestor contexts in nearest-first order.
pub(crate) fn set_container_sources(env: &mut StyleResolveEnv, sources: &[ContainerSource]) {
    let mut contexts = Vec::new();
    for source in sources.iter().rev() {
        let state = source.state();
        let Some([width, height]) = state.measured else {
            continue;
        };
        if state.container_type == ContainerType::Normal {
            continue;
        }
        if state.names.is_empty() {
            contexts.push(ContainerContext {
                name: None,
                container_type: state.container_type,
                width,
                height,
            });
        } else {
            for name in &state.names {
                contexts.push(ContainerContext {
                    name: Some(Arc::clone(name)),
                    container_type: state.container_type,
                    width,
                    height,
                });
            }
        }
    }
    let mut contexts = contexts.into_iter();
    env.container = contexts.next();
    env.container_ancestors = contexts.collect();
}

pub(crate) fn style_env_with_containers(
    media: MediaEnv,
    sources: &[ContainerSource],
) -> StyleResolveEnv {
    let mut env = StyleResolveEnv {
        media,
        ..Default::default()
    };
    set_container_sources(&mut env, sources);
    env
}

/// Final host gate for CSS keyframes, transitions, and WGSL presets. Both
/// the OS reduced-motion preference and the app's Skin motion switch stop
/// runtime motion; static base styles remain in effect.
pub(crate) fn host_motion_suppressed(ui: crate::ui::Stage) -> bool {
    ui.chrome.reduced_motion.get() || !ui.chrome.settings.with(|settings| settings.skin.motion)
}

/// Translate the CSS `-nt-motion` preset vocabulary into a decoration motion
/// descriptor. `None` omits animation and lets the host reduced-motion gate
/// keep the ornament at its rest transform.
pub(crate) fn css_decor_motion(patch: &StylePatch) -> Option<DecorMotionSpec> {
    let motion = patch.nana_ops.iter().find_map(|op| match op {
        NanaStyleOp::Motion(motion) if motion.preset.is_some() => Some(motion),
        _ => None,
    })?;
    let preset = motion.preset.as_deref()?;
    let (kind, amplitude, default_period) = match preset {
        "none" => return None,
        "bob" => (DecorMotionKind::Float, 4.0, 3.2),
        "float" => (DecorMotionKind::Float, 6.0, 6.0),
        "blink" => (DecorMotionKind::Breathe, 0.65, 1.0),
        "pulse" | "breathe" => (DecorMotionKind::Breathe, 0.32, 1.0),
        _ => return None,
    };
    Some(DecorMotionSpec {
        kind,
        period_s: motion
            .duration_ms
            .map(|ms| (ms / 1000.0).max(0.1))
            .unwrap_or(default_period),
        amplitude,
        phase: 0.0,
    })
}

/// Register CSS keyframe animations on a node once it mounts. The animation
/// definitions were lowered with the stylesheet; runtime work only builds
/// NanaUI motion tracks and never tokenizes CSS. Transitions still require a
/// reactive before/after property transition and are handled by their host
/// state change path rather than this entrance scheduler.
pub(crate) fn css_motion_node<'a>(
    skin: &PreparedSkin,
    patches: impl IntoIterator<Item = &'a StylePatch>,
    reduced_motion: bool,
) -> Option<nana_ui::runtime::view::NodeRef> {
    if reduced_motion {
        return None;
    }
    let animations: Vec<_> = patches
        .into_iter()
        .flat_map(|patch| patch.nana_ops.iter())
        .flat_map(|op| match op {
            NanaStyleOp::Motion(motion) => motion.animations.clone(),
            _ => Vec::new(),
        })
        .filter(|animation| !animation.name.is_empty())
        .collect();
    if animations.is_empty() {
        return None;
    }
    css_animation_node(Arc::clone(&skin.style.compiled), animations)
}

pub(crate) fn css_animation_node(
    style: Arc<CompiledSkinStyle>,
    animations: Vec<CompiledAnimation>,
) -> Option<nana_ui::runtime::view::NodeRef> {
    if animations.is_empty() {
        return None;
    }
    let node = nana_ui::runtime::view::node_ref();
    let mounted = node;
    nana_ui::runtime::view::on_mount(move |cx| {
        let Some(target) = mounted.get_untracked() else {
            return;
        };
        let mut tracks = Vec::new();
        let mut next_id = 1u64;
        for animation in &animations {
            let Some(properties) = style.compiled_keyframes().get(&animation.name) else {
                continue;
            };
            for track in properties {
                if track.stops.len() < 2 {
                    continue;
                }
                let Some(track_id) = nana_ui::runtime::MotionTrackId::new(next_id) else {
                    continue;
                };
                let Some(target_id) = nana_ui::runtime::MotionTargetId::new(1) else {
                    continue;
                };
                next_id += 1;
                let from = track.stops[0].value;
                let frames = track.stops[1..]
                    .iter()
                    .map(|stop| nana_ui::runtime::Keyframe {
                        offset: stop.offset,
                        value: stop.value,
                        easing: stop.easing,
                    })
                    .collect();
                let mut playback = nana_ui::runtime::AnimationPlayback::running(
                    animation.iterations,
                    animation.direction,
                    animation.fill_mode,
                );
                playback.play_state = animation.play_state;
                tracks.push(nana_ui::runtime::MotionGraph::track(
                    nana_ui::runtime::MotionTrack {
                        id: track_id,
                        target: target_id,
                        property: track.property,
                        from,
                        to: nana_ui::runtime::MotionTo::Keyframes(frames),
                        timing: nana_ui::runtime::MotionTiming::new(
                            std::time::Duration::ZERO,
                            duration_ms(animation.duration_ms),
                            std::time::Duration::from_millis(16),
                        )
                        .with_delay(duration_ms(animation.delay_ms)),
                        curve: animation.curve,
                        playback,
                        velocity: from.zero_velocity(),
                    },
                ));
            }
        }
        if tracks.is_empty() {
            return;
        }
        let now = cx.animation_now();
        let mut queue = nana_ui::runtime::MutationQueue::new();
        queue
            .node(target, now)
            .timeline(nana_ui::runtime::MotionGraph::parallel(tracks))
            .start();
        let _ = cx.commit_mutations(queue);
    });
    Some(node)
}

fn duration_ms(milliseconds: f32) -> std::time::Duration {
    std::time::Duration::from_nanos((f64::from(milliseconds.max(0.0)) * 1_000_000.0).round() as u64)
}

pub(crate) fn css_transition_implicits(
    patch: &StylePatch,
    reduced_motion: bool,
) -> Vec<nana_ui::runtime::view::Implicit> {
    if reduced_motion {
        return Vec::new();
    }
    let mut out = Vec::new();
    for op in &patch.nana_ops {
        let NanaStyleOp::Motion(motion) = op else {
            continue;
        };
        for transition in &motion.transitions {
            let properties: Vec<_> = if transition.property.eq_ignore_ascii_case("all") {
                nana_ui_core::AnimatableProperty::STYLESHEET_TRACKS.to_vec()
            } else {
                nana_ui_core::AnimatableProperty::from_css_name(&transition.property)
                    .into_iter()
                    .collect()
            };
            let easing = match transition.curve {
                nana_ui_core::MotionCurve::Easing(easing) => easing,
                _ => nana_ui_core::Easing::Linear,
            };
            for property in properties {
                if property.stylesheet_track_value().is_none() {
                    continue;
                }
                out.push(
                    nana_ui::runtime::view::Implicit::new(
                        property,
                        duration_ms(transition.duration_ms),
                    )
                    .delay(duration_ms(transition.delay_ms))
                    .ease(easing),
                );
            }
        }
    }
    out
}

pub(crate) fn apply_surface_style(
    skin: &Arc<PreparedSkin>,
    patch: &StylePatch,
    surface: &mut crate::ui::surface::Surface,
    urls: &HashMap<String, String>,
    reduced_motion: bool,
) {
    apply_surface_style_with(skin, true, patch, surface, urls, reduced_motion);
}

/// The context-aware form used by Skin Kit and template parts. All host
/// callers eventually route through this projection instead of copying
/// material/decor/shader fields by hand.
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_surface_style_with(
    skin: &Arc<PreparedSkin>,
    materials_enabled: bool,
    patch: &StylePatch,
    surface: &mut Surface,
    urls: &HashMap<String, String>,
    reduced_motion: bool,
) {
    if let Some(fill) = patch.fill() {
        surface.fill = Some(fill.to_srgb());
        surface.gradient = None;
    }
    if let Some(gradient) = patch.gradient() {
        surface.gradient = Some(BackgroundImage::Gradient(gradient.clone()));
    }
    let base = surface.border.take();
    let base_widths = base.as_ref().map_or([0.0; 4], |border| border.widths);
    let (color, widths) = (patch.border_color(), patch.border_widths(base_widths));
    surface.border = if color.is_some() || widths.is_some() {
        Some(crate::ui::surface::Border {
            widths: widths.unwrap_or(base_widths),
            color: color.map_or_else(
                || base.as_ref().map_or([0.0; 4], |border| border.color),
                PaintColor::to_srgb,
            ),
            style: patch
                .border_style()
                .or(base.as_ref().map(|border| border.style))
                .unwrap_or(BorderStyleSpec::Solid),
        })
    } else {
        base
    };
    if let Some(radii) = patch.radii() {
        surface.radii = radii;
    }
    if let Some(opacity) = patch.layout.opacity {
        surface.opacity = Some(opacity.clamp(0.0, 1.0));
    }
    if !patch.layout.paint.box_shadows.is_empty() {
        surface.shadows = patch.layout.paint.box_shadows.clone();
    }
    for op in &patch.nana_ops {
        match op {
            NanaStyleOp::Frame(frame) => {
                let Some(resource) = &frame.resource else {
                    surface.frame = None;
                    continue;
                };
                let path = resource.path.to_string();
                let Some(url) = urls.get(&format!("skin:{path}")) else {
                    continue;
                };
                let slice = frame
                    .slice
                    .map(|values| {
                        values.map(|value| match value {
                            LengthSpec::Px(value) => value.max(0.0).round() as u32,
                            _ => 0,
                        })
                    })
                    .unwrap_or([0; 4]);
                let frame = nanatype_template::NineSlice {
                    image: path,
                    slice,
                    fill: frame.fill,
                    // `scale` remains effective for the layout inset through
                    // `nine_slice`, but pinned NanaUI `BorderImageSpec` has no
                    // separate border-image-width or repeat fields. Drawn slice
                    // scaling and tiling are therefore not representable here;
                    // changing `slice` to fake them would also crop the source.
                    scale: frame.scale,
                    repeat: frame.repeat,
                    layout_inset: frame.layout_inset,
                };
                surface.frame = Some(crate::ui::surface::nine_slice(&frame, url.clone()));
            }
            NanaStyleOp::Material(material) => {
                surface.material = if matches!(material.source, StyleSource::None) {
                    None
                } else {
                    resolve_material_source(skin, &material.source, materials_enabled)
                };
            }
            NanaStyleOp::Shader(shader) => {
                if matches!(shader.source, StyleSource::None) {
                    surface.shader_effects.clear();
                    continue;
                }
                let name = skin.shader_id(&shader.source);
                if let (Some(shader), Some(target)) = (name, shader_target(shader.target)) {
                    surface
                        .shader_effects
                        .push(nanatype_pkg::ShaderEffect { shader, target });
                }
            }
            NanaStyleOp::Contour(contour) => {
                surface.contour = Some(contour_preset(contour.kind));
            }
            NanaStyleOp::Motif(motif) => {
                surface.motif = Some(motif_preset(motif.kind));
            }
            NanaStyleOp::Decor(decor) => {
                let path = decor.resource.path.to_string();
                let image_url = urls.get(&format!("skin:{path}")).cloned();
                let anchor = decor_anchor(decor.anchor.unwrap_or(DecorAnchor::Center));
                let size = decor
                    .size
                    .and_then(length_px)
                    .filter(|value| value.is_finite() && *value >= 0.0)
                    .unwrap_or(16.0);
                surface.css_decor.push(crate::ui::surface::CssDecor {
                    skin: Arc::clone(skin),
                    spec: DecorSpec {
                        image: Some(path),
                        anchor,
                        size: [Len::Px(size); 2],
                        opacity: decor.opacity.unwrap_or(1.0).clamp(0.0, 1.0),
                        layer: DecorLayer::Above,
                        ..DecorSpec::default()
                    },
                    image_url,
                });
            }
            NanaStyleOp::DecorSpec(decor) => {
                let spec = super::style_runtime_decor::decor_spec(decor);
                let image_url = spec
                    .image
                    .as_ref()
                    .and_then(|path| urls.get(&format!("skin:{path}")).cloned());
                surface.css_decor.push(crate::ui::surface::CssDecor {
                    skin: Arc::clone(skin),
                    spec,
                    image_url,
                });
            }
            NanaStyleOp::ClearDecor => surface.css_decor.clear(),
            NanaStyleOp::Motion(_) => {}
        }
    }
    let animations: Vec<_> = patch
        .nana_ops
        .iter()
        .flat_map(|op| match op {
            NanaStyleOp::Motion(motion) => motion.animations.clone(),
            _ => Vec::new(),
        })
        .filter(|animation| !animation.name.is_empty())
        .collect();
    let transitions = css_transition_implicits(patch, reduced_motion);
    if !reduced_motion && (!animations.is_empty() || !transitions.is_empty()) {
        surface.motion = Some(crate::ui::surface::SurfaceMotion {
            style: Arc::clone(&skin.style.compiled),
            animations,
            transitions,
        });
    }
}

pub(crate) fn apply_node_text_style(
    skin: &PreparedSkin,
    patch: &StylePatch,
    style: &mut NodeStyle,
) {
    apply_node_text_style_with_materials(skin, patch, style, true);
}

pub(crate) fn apply_node_text_style_with_materials(
    skin: &PreparedSkin,
    patch: &StylePatch,
    style: &mut NodeStyle,
    materials_enabled: bool,
) {
    apply_text_patch_to_layout_with_materials(
        skin,
        patch,
        Arc::make_mut(&mut style.layout),
        materials_enabled,
    );
    if let Some(align) = patch.text_align() {
        style.text_horizontal_alignment = match align {
            TextAlign::Start => TextHorizontalAlignment::Start,
            TextAlign::Center => TextHorizontalAlignment::Center,
            TextAlign::End => TextHorizontalAlignment::End,
        };
    }
}

pub(crate) fn apply_text_patch_to_layout_with_materials(
    skin: &PreparedSkin,
    patch: &StylePatch,
    layout: &mut LayoutStyle,
    materials_enabled: bool,
) {
    apply_style_ops_to_layout(patch, layout);
    if let Some(family) = patch.font_family(skin) {
        layout.text_ext.font_family = Some(family);
    }
    if let Some(material) = project_text_material(skin, patch, materials_enabled) {
        layout.paint.text_material = material;
    }
}

/// Apply NanaUI's already-compiled standard declarations to an existing node
/// layout. The leaf writes are applied in compiled cascade order, so host
/// defaults remain underneath and authored standard CSS wins without a second
/// parser or property table.
pub(crate) fn apply_style_ops_to_layout(patch: &StylePatch, layout: &mut LayoutStyle) {
    for op in &patch.style_ops {
        op.apply(layout);
    }
}

fn is_padding_field(path: &str) -> bool {
    path == "padding" || path.starts_with("padding_") || path.starts_with("logical_edges.padding.")
}

fn is_margin_field(path: &str) -> bool {
    path == "margin" || path.starts_with("margin_") || path.starts_with("logical_edges.margin.")
}

fn is_paint_field(path: &str) -> bool {
    path.starts_with("paint.")
        || path.starts_with("paint_colors.")
        || path.starts_with("border_")
        || path.starts_with("outline")
}

fn apply_layout_ops_where(
    patch: &StylePatch,
    layout: &mut LayoutStyle,
    mut keep: impl FnMut(&StyleOp) -> bool,
) {
    for op in &patch.style_ops {
        if keep(op) {
            op.apply(layout);
        }
    }
}

/// Apply the geometry declarations of a `box` part to the host frame.
///
/// Margins are consumed by the host outer safe-area wrapper, padding belongs
/// to the surface child that paints the box, and paint leaves are projected by
/// `Surface`. Everything else (width/height, sizing limits, flex, position,
/// transforms, opacity, stacking) is an ordinary NanaUI layout operation.
pub(crate) fn apply_box_frame_ops(patch: &StylePatch, layout: &mut LayoutStyle) {
    apply_layout_ops_where(patch, layout, |op| {
        let path = op.field_path();
        !is_margin_field(path)
            && !is_padding_field(path)
            && !is_paint_field(path)
            && !path.starts_with("overflow")
    });
}

/// Apply the box surface's own paint and padding leaves to the inner surface
/// node, leaving frame sizing and margins to [`apply_box_frame_ops`].
pub(crate) fn apply_box_surface_ops(patch: &StylePatch, layout: &mut LayoutStyle) {
    apply_layout_ops_where(patch, layout, |op| {
        let path = op.field_path();
        is_padding_field(path) || is_paint_field(path)
    });
}

/// Apply content-part layout declarations after the host's safe padding base.
/// Padding itself is resolved from the same compiled part in `display_track`
/// so the host can keep its viewport safety clamps.
pub(crate) fn apply_content_layout_ops(patch: &StylePatch, layout: &mut LayoutStyle) {
    apply_layout_ops_where(patch, layout, |op| !is_padding_field(op.field_path()));
}

/// Apply every standard operation except transforms. Used by parts whose host
/// owns a motion transform and already consumed the authored transform.
pub(crate) fn apply_style_ops_without_transform(patch: &StylePatch, layout: &mut LayoutStyle) {
    apply_layout_ops_where(patch, layout, |op| {
        !matches!(op, StyleOp::Transform(_) | StyleOp::Transform3d(_))
    });
}

/// Final CSS display/visibility state for an optional part, with the authored
/// host fallback when the stylesheet is silent. Protected parts still pass
/// through the compile-time contract safety checks independently.
pub(crate) fn css_part_visible(patch: &StylePatch, fallback: bool) -> bool {
    let mut display: Option<bool> = None;
    let mut visibility: Option<bool> = None;
    for op in &patch.style_ops {
        match op {
            StyleOp::Hidden(hidden) => display = Some(!*hidden),
            StyleOp::Display(Some(DisplaySpec::None)) => display = Some(false),
            StyleOp::Display(_) => display = Some(true),
            StyleOp::Visibility(Some(VisibilitySpec::Hidden)) => visibility = Some(false),
            StyleOp::Visibility(Some(VisibilitySpec::Visible)) => visibility = Some(true),
            StyleOp::Visibility(None) => visibility = None,
            _ => {}
        }
    }
    display.unwrap_or(fallback) && visibility.unwrap_or(true)
}

/// Resolve the nine-point anchor from standard self-alignment:
/// `align-self` selects top/center/bottom, `justify-self` left/center/right.
/// Unspecified axes keep the supplied host fallback.
pub(crate) fn css_part_anchor(patch: &StylePatch, fallback: Anchor) -> Anchor {
    let mut align_self = None;
    let mut justify_self = None;
    for op in &patch.style_ops {
        match op {
            StyleOp::AlignSelf(value) => align_self = *value,
            StyleOp::JustifySelf(value) => justify_self = *value,
            _ => {}
        }
    }
    let (mut x, mut y) = match fallback {
        Anchor::TopLeft => (0, 0),
        Anchor::Top => (1, 0),
        Anchor::TopRight => (2, 0),
        Anchor::Left => (0, 1),
        Anchor::Center => (1, 1),
        Anchor::Right => (2, 1),
        Anchor::BottomLeft => (0, 2),
        Anchor::Bottom => (1, 2),
        Anchor::BottomRight => (2, 2),
    };
    if let Some(align) = align_self {
        y = match align {
            AlignSpec::Start => 0,
            AlignSpec::Center => 1,
            AlignSpec::End => 2,
            _ => y,
        };
    }
    if let Some(justify) = justify_self {
        x = match justify {
            AlignSpec::Start => 0,
            AlignSpec::Center => 1,
            AlignSpec::End => 2,
            _ => x,
        };
    }
    match (x, y) {
        (0, 0) => Anchor::TopLeft,
        (1, 0) => Anchor::Top,
        (2, 0) => Anchor::TopRight,
        (0, 1) => Anchor::Left,
        (1, 1) => Anchor::Center,
        (2, 1) => Anchor::Right,
        (0, 2) => Anchor::BottomLeft,
        (1, 2) => Anchor::Bottom,
        _ => Anchor::BottomRight,
    }
}

/// Explicit 2D `transform` value from a compiled part, preserving the
/// distinction between "not declared" (`None`) and an explicit reset
/// (`Some(None)` for `transform: none`).
pub(crate) fn css_part_transform_2d(patch: &StylePatch) -> Option<Option<PaintTransform>> {
    let declared = patch
        .style_ops
        .iter()
        .any(|op| matches!(op, StyleOp::Transform(_)));
    if !declared {
        return None;
    }
    let mut layout = LayoutStyle::default();
    apply_style_ops_to_layout(patch, &mut layout);
    Some(layout.transforms.transform)
}

/// Whether any physical/logical inset was authored on the part.
pub(crate) fn css_part_declares_inset(patch: &StylePatch) -> bool {
    patch.style_ops.iter().any(|op| {
        let path = op.field_path();
        path.starts_with("offset_") || path.starts_with("logical_edges.inset.")
    })
}

/// Explicit CSS `width` declaration, if any. The returned `LengthSpec::Auto`
/// represents `width: auto` or an equivalent reset.
pub(crate) fn css_part_declared_width(patch: &StylePatch) -> Option<LengthSpec> {
    let mut declared = false;
    let mut value = None;
    for op in &patch.style_ops {
        if let StyleOp::Width(width) = op {
            declared = true;
            value = *width;
        }
    }
    declared.then(|| value.unwrap_or(LengthSpec::Auto))
}

/// Resolve package-relative stylesheet images against the same immutable
/// `skin:` asset map every host surface uses.
pub(crate) fn rewrite_layout_asset_urls(layout: &mut LayoutStyle, urls: &HashMap<String, String>) {
    let rewrite = |url: &mut String| {
        if let Some(resolved) = urls.get(&format!("skin:{url}")) {
            *url = resolved.clone();
        }
    };
    for image in &mut layout.paint.background_layers {
        if let BackgroundImage::Url { url, .. } = image {
            rewrite(url);
        }
    }
    if let Some(BackgroundImage::Url { url, .. }) = &mut layout.paint.content_image {
        rewrite(url);
    }
    if let Some(border) = &mut layout.paint.border_image
        && let BackgroundImage::Url { url, .. } = &mut border.source
    {
        rewrite(url);
    }
    if let Some(nana_ui_core::MaskImage::Url(url)) = &mut layout.paint.mask {
        rewrite(url);
    }
}

fn apply_nana_op_to_surface(skin: &PreparedSkin, out: &mut SurfaceSpec, op: &NanaStyleOp) {
    match op {
        NanaStyleOp::Frame(frame) => out.frame = nine_slice(frame),
        NanaStyleOp::Decor(decor) => {
            let anchor = decor.anchor.unwrap_or(DecorAnchor::Center);
            let size = decor.size.and_then(length_px).unwrap_or(16.0).max(0.0);
            out.decor.push(DecorSpec {
                image: Some(decor.resource.path.to_string()),
                anchor: decor_anchor(anchor),
                size: [Len::Px(size), Len::Px(size)],
                opacity: decor.opacity.unwrap_or(1.0).clamp(0.0, 1.0),
                layer: DecorLayer::Above,
                ..DecorSpec::default()
            });
        }
        NanaStyleOp::DecorSpec(decor) => {
            out.decor
                .push(super::style_runtime_decor::decor_spec(decor));
        }
        NanaStyleOp::ClearDecor => out.decor.clear(),
        NanaStyleOp::Material(material) => {
            out.shape.material = super::style_runtime_decor::style_source(&material.source);
        }
        NanaStyleOp::Shader(shader) => {
            if matches!(shader.source, StyleSource::None) {
                out.shader_effects.clear();
            } else if let (Some(name), Some(target)) =
                (skin.shader_id(&shader.source), shader_target(shader.target))
            {
                out.shader_effects.push(nanatype_pkg::ShaderEffect {
                    shader: name,
                    target,
                });
            }
        }
        NanaStyleOp::Contour(contour) => {
            out.shape.contour = Some(contour_preset(contour.kind));
        }
        NanaStyleOp::Motif(motif) => {
            out.decor.push(DecorSpec {
                motif: Some(motif_preset(motif.kind)),
                ..DecorSpec::default()
            });
        }
        NanaStyleOp::Motion(_) => {}
    }
}

fn shader_target(target: ShaderTarget) -> Option<nanatype_pkg::ShaderTarget> {
    match target {
        ShaderTarget::Fill => Some(nanatype_pkg::ShaderTarget::Fill),
        ShaderTarget::Border => Some(nanatype_pkg::ShaderTarget::Border),
        ShaderTarget::Overlay => Some(nanatype_pkg::ShaderTarget::Overlay),
        ShaderTarget::Mask => Some(nanatype_pkg::ShaderTarget::Mask),
        ShaderTarget::Artwork => Some(nanatype_pkg::ShaderTarget::Artwork),
    }
}

fn motif_preset(kind: nanatype_style::MotifKind) -> nanatype_template::MotifPreset {
    use nanatype_style::MotifKind as K;
    use nanatype_template::MotifPreset as P;
    match kind {
        K::Rose => P::Rose,
        K::Moon => P::Moon,
        K::Leaf => P::Leaf,
        K::Jellyfish => P::Jellyfish,
        K::Lantern => P::Lantern,
        K::CitrusSlice => P::CitrusSlice,
        K::Orbit => P::Orbit,
        K::Sparkle => P::Sparkle,
        K::Blossom => P::Blossom,
        K::Petal => P::Petal,
        K::Flourish => P::Flourish,
        K::Rays => P::Rays,
        K::Halftone => P::Halftone,
        K::Fold => P::Fold,
        K::Circuit => P::Circuit,
        K::Paper => P::Paper,
    }
}

pub(super) fn decor_anchor(anchor: DecorAnchor) -> Anchor {
    match anchor {
        DecorAnchor::TopLeft => Anchor::TopLeft,
        DecorAnchor::Top => Anchor::Top,
        DecorAnchor::TopRight => Anchor::TopRight,
        DecorAnchor::Left => Anchor::Left,
        DecorAnchor::Center => Anchor::Center,
        DecorAnchor::Right => Anchor::Right,
        DecorAnchor::BottomLeft => Anchor::BottomLeft,
        DecorAnchor::Bottom => Anchor::Bottom,
        DecorAnchor::BottomRight => Anchor::BottomRight,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nana_ui_core::LineHeightSpec;
    use nanatype_template::{Edges, TextStyleSpec};

    /// What `declarations` on the dialogue box resolve to.
    fn declared(declarations: &str) -> (Arc<PreparedSkin>, StylePatch) {
        let skin = Arc::new(crate::ui::test_skin::skin(
            "",
            &format!("nana-dialogue[part=\"box\"] {{ {declarations} }}"),
            &[],
        ));
        let patch = resolve_host_part_style(
            &skin,
            "nana-dialogue",
            "box",
            BTreeMap::new(),
            [920.0, 220.0],
            false,
        );
        (skin, patch)
    }

    #[test]
    fn background_color_survives_an_overlaid_css_gradient() {
        let (skin, patch) = declared(
            "background-color: #ff0000; \
             background-image: linear-gradient(180deg, #0000ff80, #0000ff80);",
        );
        let mut surface = Surface::default();
        apply_surface_style(&skin, &patch, &mut surface, &HashMap::new(), false);
        assert_eq!(surface.fill, Some([1.0, 0.0, 0.0, 1.0]));
        assert!(
            surface.gradient.is_some(),
            "background-image must remain above the retained background-color"
        );
    }

    #[test]
    fn absolute_line_height_is_not_rewritten_as_a_multiplier() {
        let skin = PreparedSkin::default();
        let patch = StylePatch::new(
            vec![StyleOp::LineHeight(Some(LineHeightSpec::Absolute(24.0)))],
            Vec::new(),
        );
        let mut style = NodeStyle::default();
        apply_node_text_style(&skin, &patch, &mut style);
        assert_eq!(
            style.layout.line_height,
            Some(nana_ui_core::LineHeightSpec::Absolute(24.0))
        );
    }

    #[test]
    fn initial_values_are_not_declarations() {
        let (_, plain) = declared("color: #ffffff;");
        assert_eq!(plain.align_items(), None);
        assert_eq!(plain.justify_content(), None);
        assert_eq!(plain.text_align(), None);
        let mut text = TextStyleSpec {
            align: Some(TextAlign::Center),
            ..Default::default()
        };
        plain.apply_to_text(&mut text);
        assert_eq!(text.align, Some(TextAlign::Center), "the host's own stays");
        let (_, start) = declared("align-items: flex-start; text-align: start;");
        assert_eq!(start.align_items(), Some(AlignSpec::Start));
        start.apply_to_text(&mut text);
        assert_eq!(text.align, Some(TextAlign::Start));
    }

    #[test]
    fn one_border_side_leaves_the_others_to_the_host() {
        let (skin, patch) = declared("border-left: 3px solid #ff0000;");
        assert_eq!(patch.border_widths([0.0; 4]), Some([0.0, 0.0, 0.0, 3.0]));
        let mut surface = Surface::default();
        apply_surface_style(&skin, &patch, &mut surface, &HashMap::new(), false);
        let border = surface.border.expect("a left rule");
        assert_eq!(border.widths, [0.0, 0.0, 0.0, 3.0]);
        assert_eq!(border.color, [1.0, 0.0, 0.0, 1.0]);
    }

    #[test]
    fn scaling_and_merging_keep_the_resolved_layout_in_step() {
        let (_, mut patch) = declared("padding: 10px; border: 2px solid #ffffff; width: 50%;");
        patch.scale_lengths(2.0);
        assert_eq!(patch.padding(), Some(Edges::all(20.0)));
        assert_eq!(patch.border_widths([0.0; 4]), Some([4.0; 4]));
        assert_eq!(patch.layout.width, Some(LengthSpec::Percent(50.0)));
        let (_, over) = declared("padding-left: 1px;");
        patch.merge_from(&over);
        assert_eq!(
            patch.padding().map(|p| (p.left, p.right)),
            Some((1.0, 20.0))
        );
    }

    #[test]
    fn host_surfaces_consume_contour_motif_and_shader_ops() {
        let skin = Arc::new(PreparedSkin::default());
        let mut patch = StylePatch::default();
        patch.nana_ops.extend([
            NanaStyleOp::Contour(nanatype_style::ContourStyle {
                kind: nanatype_style::ContourKind::Cloud,
            }),
            NanaStyleOp::Motif(nanatype_style::MotifStyle {
                kind: nanatype_style::MotifKind::Lantern,
            }),
            NanaStyleOp::Shader(nanatype_style::ShaderStyle {
                source: StyleSource::Named(Arc::from("glow")),
                target: ShaderTarget::Overlay,
            }),
            NanaStyleOp::Decor(nanatype_style::DecorStyle {
                resource: nanatype_style::StyleResourceRef::new(
                    "test/skin.ntcss",
                    nanatype_style::StyleResourceKind::Image,
                    nanatype_style::StyleResourceRole::Decor,
                    "dot.png",
                    "-nt-decor",
                    nanatype_style::Span::EMPTY,
                )
                .unwrap(),
                anchor: Some(DecorAnchor::TopRight),
                size: Some(LengthSpec::Px(24.0)),
                opacity: Some(0.8),
            }),
        ]);
        let mut surface = crate::ui::surface::Surface::default();
        let urls = HashMap::from([("skin:dot.png".to_owned(), "file:///dot.png".to_owned())]);
        apply_surface_style(&skin, &patch, &mut surface, &urls, false);
        assert_eq!(
            surface.contour,
            Some(nanatype_template::ContourPreset::Cloud)
        );
        assert_eq!(surface.motif, Some(nanatype_template::MotifPreset::Lantern));
        assert_eq!(
            surface.shader_effects,
            vec![nanatype_pkg::ShaderEffect {
                shader: "glow".into(),
                target: nanatype_pkg::ShaderTarget::Overlay,
            }]
        );
        assert_eq!(surface.css_decor.len(), 1);
        assert_eq!(surface.css_decor[0].spec.anchor, Anchor::TopRight);
        assert_eq!(surface.css_decor[0].spec.size, [Len::Px(24.0); 2]);
        assert_eq!(
            surface.css_decor[0].image_url.as_deref(),
            Some("file:///dot.png")
        );
    }

    #[test]
    fn css_transitions_lower_to_implicit_runtime_tracks() {
        let mut patch = StylePatch::default();
        patch
            .nana_ops
            .push(NanaStyleOp::Motion(nanatype_style::MotionStyle {
                transitions: vec![nanatype_style::CompiledTransition {
                    property: "opacity".into(),
                    duration_ms: 240.0,
                    delay_ms: 30.0,
                    curve: nana_ui_core::MotionCurve::Easing(nana_ui_core::Easing::Linear),
                }],
                ..Default::default()
            }));
        let implicit = css_transition_implicits(&patch, false);
        assert_eq!(implicit.len(), 1);
        assert_eq!(
            implicit[0].property,
            nana_ui_core::AnimatableProperty::Opacity
        );
        assert_eq!(implicit[0].duration, std::time::Duration::from_millis(240));
        assert_eq!(implicit[0].delay, std::time::Duration::from_millis(30));
        assert!(css_transition_implicits(&patch, true).is_empty());
    }
}
