//! Declarative `<DisplayTrack>` and `<RichTextReveal>` host renderer:
//! box surface, tail, ornaments, nameplate, portrait, reply quote,
//! continue indicator, scroll/overflow text port, and shader layers.
//!
//! Uses [`crate::skin_theme::resolve_dialogue`] (built on `Skin::resolve_dialogue`)
//! so responsive layouts never clone the full `Skin`.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use nana_ui::runtime::view::{
    AnyView, Computed, IntoView, computed, dynamic, watch_effect, widget,
};
use nana_ui::runtime::{NodeStyle, RichTextView, SizeChanged, Stack, Text};
use nana_ui_core::{
    AlignSpec, BackgroundImage, BackgroundImageFit, BackgroundPosition, BackgroundRepeat,
    JustifySpec, LayoutStyle, LengthSpec, OverflowSpec, PaintTransform, PointerEventsSpec,
    PositionSpec, RichSpanStyle, RichText,
};
use nanatype_core::{DisplayExit, DisplayView, Reveal};
use nanatype_model::{Document, Entrance, EntranceKind, Rgba8};
use nanatype_skin::{
    ContinueMotion, Dialogue, NameplateSpec, NameplateTypographySpec, PreparedSkin,
    ResolvedDialogue, Side, Skin, anchor_frac, continue_motion, decor_motion, place, sprite_frame,
    tail_geometry,
};
use nanatype_style::{PartNode, PartTree, StyleResolveEnv};
use nanatype_template::{Anchor, DecorLayer, DecorSpec, DecorWhen, Edge, Edges, ThemeColor};
use unicode_segmentation::UnicodeSegmentation;

use super::super::dialogue::text_node::{Base, Timing, document_on, resolve_entrance, skin_mask};
use super::super::dialogue::track::{
    box_presence, drawn, drawn_for, drawn_untracked_for, fresh_preview_line, line_phase,
};
use super::super::overflow;
use super::super::quote::QuoteCss;
use super::super::shader_effects::{
    RuntimeShaderAdmission, RuntimeShaderDecision, enter_scene_shader_admission,
};
use super::super::surface::{
    self, Surface, SurfaceLayers, affine, calc, len, render_surface_with_layers_by, surface_stack,
};
use super::super::{ChromeStage, DisplayStage, I18N, PreviewStage, SceneStage, Stage, c, restyle};
use super::style_runtime::{
    StylePatch, apply_box_frame_ops, apply_box_surface_ops, apply_content_layout_ops,
    apply_node_text_style_with_materials, apply_style_ops_to_layout,
    apply_style_ops_without_transform, apply_surface_style, apply_surface_style_with,
    css_decor_specs as project_css_decor_specs, css_part_anchor, css_part_declared_width,
    css_part_declares_inset, css_part_transform_2d, css_part_visible, css_transition_implicits,
    host_motion_suppressed, host_part_env, host_part_states, project_text_material,
    reapply_surface_owned_style_ops, resolve_host_part_style, rewrite_layout_asset_urls, rgba8,
};
use crate::windows::OverlayId;

/// What a dialogue box shows.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Source {
    /// The typewriter: the display view with its reveal.
    Display,
    /// The skin picker's sample: a fixed line, nothing animating on the box.
    Preview,
}

/// Everything a box is built from, so the skin picker can draw a skin that
/// is not the active one.
#[derive(Clone)]
pub struct BoxCtx {
    pub skin: Arc<PreparedSkin>,
    /// `skin:<path>` -> URL for the skin's images.
    pub urls: Arc<HashMap<String, String>>,
    pub source: Source,
    /// The speaker a preview shows.
    pub preview_name: String,
}

impl BoxCtx {
    fn active_in(display: DisplayStage, preview: PreviewStage, source: Source) -> Self {
        Self {
            skin: display.skin.get_untracked(),
            urls: display.asset_urls.get_untracked(),
            source,
            preview_name: if source == Source::Preview {
                preview.name.get_untracked()
            } else {
                Default::default()
            },
        }
    }

    fn url(&self, path: &str) -> Option<String> {
        self.urls.get(&format!("skin:{path}")).cloned()
    }

    fn box_patch(&self, ui: Stage) -> StylePatch {
        box_css_patch(ui, &self.skin, self.source)
    }

    /// The box as the stylesheet draws it. An outline takes the tail in, so
    /// that both are one path.
    fn box_surface(
        &self,
        ui: Stage,
        resolved: &ResolvedDialogue,
        materials_enabled: bool,
    ) -> Surface {
        let mut surface = Surface::default();
        let patch = self.box_patch(ui);
        apply_surface_style_with(
            &self.skin,
            materials_enabled,
            &patch,
            &mut surface,
            &self.urls,
            host_motion_suppressed(ui),
        );
        if surface.contour.is_some() && resolved.dialogue.tail.is_some() {
            let shown = css_part_visible(&self.tail_patch(ui, &resolved.dialogue), true);
            surface.tail = resolved.dialogue.tail.clone().filter(|_| shown);
        }
        surface
    }

    fn tail_patch(&self, ui: Stage, dialogue: &Dialogue) -> StylePatch {
        let size = css_canvas_size(ui, &self.skin);
        resolve_host_part_style(
            &self.skin,
            "nana-dialogue",
            "tail",
            tail_states(ui, &self.skin, self.source, size, dialogue),
            size,
            ui.chrome.reduced_motion.get_untracked(),
        )
    }

    /// The box surface at the window's current size.
    pub fn surface(&self, ui: Stage) -> Surface {
        let [width, height] = css_canvas_size(ui, &self.skin);
        self.box_surface(
            ui,
            &self.skin.resolve_dialogue((width, height)),
            super::super::materials::enabled(ui),
        )
    }
}

fn box_css_patch(ui: Stage, skin: &PreparedSkin, source: Source) -> StylePatch {
    let size = css_canvas_size(ui, skin);
    let states = dialogue_states(ui, skin, source, size);
    let reduced = ui.chrome.reduced_motion.get_untracked();
    resolve_host_part_style(skin, "nana-dialogue", "box", states, size, reduced)
}

fn content_css_patch(ui: Stage, skin: &PreparedSkin, source: Source) -> StylePatch {
    let size = css_canvas_size(ui, skin);
    let states = dialogue_states(ui, skin, source, size);
    let reduced = ui.chrome.reduced_motion.get_untracked();
    resolve_host_part_style(skin, "nana-dialogue", "content", states, size, reduced)
}

/// The states that move while a line plays. Each is `None` when no dialogue
/// rule selects on it, so a skin only pays for (and restyles with) the ones it
/// uses.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct LineStates {
    presence: Option<&'static str>,
    phase: Option<&'static str>,
    entrance: Option<&'static str>,
    exit: Option<&'static str>,
    overflowing: Option<&'static str>,
}

impl LineStates {
    fn iter(self) -> impl Iterator<Item = (&'static str, &'static str)> {
        [
            ("presence", self.presence),
            ("phase", self.phase),
            ("entrance", self.entrance),
            ("exit", self.exit),
            ("overflowing", self.overflowing),
        ]
        .into_iter()
        .filter_map(|(name, value)| Some((name, value?)))
    }
}

/// The line's current states, tracked. The preview is a still sample: always
/// shown and settled.
fn line_states(ui: Stage, skin: &PreparedSkin, source: Source) -> LineStates {
    let mut states = LineStates::default();
    let Some(contract) = skin.part_registry.contract_id_by_tag("nana-dialogue") else {
        return states;
    };
    let used = skin.compiled_style().selected_states(contract);
    let live = source == Source::Display;
    let display = ui.display;
    if used.contains("presence") {
        states.presence = Some(if live {
            display.track.presence_state(display.now.get())
        } else {
            "shown"
        });
    }
    if used.contains("phase") {
        states.phase = Some(if live {
            line_phase(display, ui.chrome, display.now.get())
        } else {
            "settled"
        });
    }
    if used.contains("entrance") {
        let reduced = ui.chrome.reduced_motion.get();
        let setting = ui.chrome.settings.with(|s| s.playback.entrance);
        let view = drawn_for(ui, source);
        let entrance = resolve_entrance(&view.doc, setting, view.entrance).0;
        states.entrance = Some(match entrance.kind {
            _ if reduced || entrance.ms == 0 => "none",
            EntranceKind::None => "none",
            EntranceKind::Fade => "fade",
            EntranceKind::Pop => "pop",
            EntranceKind::SlideUp => "slide_up",
        });
    }
    if used.contains("exit") {
        states.exit = Some(match drawn_for(ui, source).exit {
            None => "none",
            Some(DisplayExit::Fade { .. }) => "fade",
            Some(DisplayExit::Presentation { .. }) => "presentation",
        });
    }
    if used.contains("overflowing") {
        states.overflowing = Some(if live && display.text_overflowing.get() {
            "true"
        } else {
            "false"
        });
    }
    states
}

/// The states every dialogue part shares, untracked: callers that restyle
/// with them track [`line_states`] and the window's own signals themselves.
fn dialogue_states(
    ui: Stage,
    skin: &PreparedSkin,
    source: Source,
    size: [f32; 2],
) -> BTreeMap<String, String> {
    let reduced = ui.chrome.reduced_motion.get_untracked();
    let vertical = css_vertical_text(ui, skin);
    let name_side = vertical.then(|| {
        let left = ui.chrome.settings.with_untracked(|settings| {
            ui.display
                .overlay
                .with_untracked(|id| id.name_on_left(settings, skin))
        });
        ("name-side", if left { "left" } else { "right" })
    });
    let line = nana_ui::runtime::view::untrack(|| line_states(ui, skin, source));
    host_part_states(
        size,
        reduced,
        [
            (
                "source",
                match source {
                    Source::Display => "display",
                    Source::Preview => "preview",
                },
            ),
            (
                "single-line",
                if skin.dialogue.overflow.unwrapped() {
                    "true"
                } else {
                    "false"
                },
            ),
            ("writing", if vertical { "vertical" } else { "horizontal" }),
            ("overflow", skin.dialogue.overflow.key()),
        ]
        .into_iter()
        .chain(name_side)
        .chain(line.iter()),
    )
}

/// [`dialogue_states`] for the tail, which also knows the edge it stands on.
fn tail_states(
    ui: Stage,
    skin: &PreparedSkin,
    source: Source,
    size: [f32; 2],
    d: &Dialogue,
) -> BTreeMap<String, String> {
    let mut states = dialogue_states(ui, skin, source, size);
    if let Some(tail) = &d.tail {
        states.insert(
            "edge".into(),
            match tail.side {
                Edge::Top => "top",
                Edge::Right => "right",
                Edge::Bottom => "bottom",
                Edge::Left => "left",
            }
            .into(),
        );
    }
    states
}

/// [`dialogue_states`] for the quoted message and its parts.
fn reply_states(
    ui: Stage,
    skin: &PreparedSkin,
    source: Source,
    size: [f32; 2],
) -> BTreeMap<String, String> {
    let mut states = dialogue_states(ui, skin, source, size);
    let flow = if css_vertical_text(ui, skin) {
        "column"
    } else {
        "row"
    };
    states.insert("flow".into(), flow.into());
    states
}

/// `nameplate` states: where the plate stands. `column` is the side of the
/// text it takes a column on, `true` for the left one.
pub(crate) fn nameplate_states(
    mut states: BTreeMap<String, String>,
    p: &NameplateSpec,
    column: Option<bool>,
) -> BTreeMap<String, String> {
    let placement = match column {
        Some(true) => "column_start",
        Some(false) => "column_end",
        None => "anchored",
    };
    states.insert("placement".into(), placement.into());
    states.insert("anchor".into(), p.anchor.token().into());
    states
}

fn portrait_states(
    mut states: BTreeMap<String, String>,
    p: &nanatype_skin::PortraitSpec,
) -> BTreeMap<String, String> {
    let side = match p.side {
        Side::Left => "left",
        Side::Right => "right",
    };
    states.insert("side".into(), side.into());
    states
}

/// States of `continue` and of the mark in it.
fn continue_states(
    mut states: BTreeMap<String, String>,
    spec: &nanatype_skin::ContinueSpec,
) -> BTreeMap<String, String> {
    let motion = match spec.motion {
        ContinueMotion::None => "none",
        ContinueMotion::Bob => "bob",
        ContinueMotion::Blink => "blink",
        ContinueMotion::Pulse => "pulse",
    };
    states.insert("motion".into(), motion.into());
    states.insert("anchor".into(), spec.anchor.token().into());
    states
}

/// States of the `decor` part that stands on `layer`.
pub(crate) fn decor_states(
    mut states: BTreeMap<String, String>,
    layer: DecorLayer,
) -> BTreeMap<String, String> {
    let layer = match layer {
        DecorLayer::Below => "below",
        DecorLayer::Above => "above",
    };
    states.insert("layer".into(), layer.into());
    states
}

/// [`decor_states`] of the dialogue, whose contract also names a condition
/// and a motion for decor.
pub(crate) fn dialogue_decor_states(
    states: BTreeMap<String, String>,
    layer: DecorLayer,
) -> BTreeMap<String, String> {
    let mut states = decor_states(states, layer);
    states.insert("when".into(), "always".into());
    states.insert("motion".into(), "none".into());
    states
}

/// `nameplate` states for the name itself: whether the speaker's own colour
/// goes to the initial glyph only.
pub(crate) fn nameplate_text_states(
    mut nameplate: BTreeMap<String, String>,
    p: &NameplateSpec,
) -> BTreeMap<String, String> {
    let initial = p
        .typography
        .as_ref()
        .is_some_and(|typography| typography.speaker_color_on_initial);
    nameplate.insert(
        "speaker-color".into(),
        if initial { "true" } else { "false" }.into(),
    );
    nameplate
}

#[derive(Clone, PartialEq)]
struct BoxCssMetrics {
    box_patch: StylePatch,
    content_patch: StylePatch,
    /// Overscan plus the resolved CSS/TOML box margin, `[top, right, bottom,
    /// left]`, already capped to the host safe region.
    outer_padding: [f32; 4],
    /// Resolved content padding in `[top, right, bottom, left]` pixels.
    content_padding: [f32; 4],
    avail_h: f32,
    /// Maximum frame width in pixels for single-line bounds and a CSS width
    /// declaration. A `width: auto`/`fill`/`shrink` declaration resolves to the
    /// available inner width.
    width_cap: f32,
    box_opacity: Option<f32>,
    box_transform: Option<Option<PaintTransform>>,
}

impl BoxCssMetrics {
    fn single_line_bounds(&self, size: [f32; 2], material_padding: bool) -> SingleLineBounds {
        let [cw, ch] = size;
        let [pt, pr, pb, pl] = self.content_padding;
        let right_cap = if material_padding { 0.18 } else { 0.25 };
        let pad = [
            pl.min(cw * 0.25),
            pt.min(ch * 0.20),
            pr.min(cw * right_cap),
            pb.min(ch * 0.20),
        ];
        SingleLineBounds {
            avail_h: self.avail_h,
            max_frame_w: self.width_cap,
            pad,
            port_max_w: (self.width_cap - pad[0] - pad[2]).max(1.0),
            port_max_h: (self.avail_h - pad[1] - pad[3]).max(1.0),
        }
    }
}

fn box_css_metrics(ui: Stage, skin: &PreparedSkin, source: Source, d: &Dialogue) -> BoxCssMetrics {
    let size = css_canvas_size(ui, skin);
    let [cw, ch] = size;
    let box_patch = box_css_patch(ui, skin, source);
    let content_patch = content_css_patch(ui, skin, source);

    let mut margin_layout = LayoutStyle::default();
    let margin = d.box_.margin;
    margin_layout.margin_top = Some(LengthSpec::Px(margin.top));
    margin_layout.margin_right = Some(LengthSpec::Px(margin.right));
    margin_layout.margin_bottom = Some(LengthSpec::Px(margin.bottom));
    margin_layout.margin_left = Some(LengthSpec::Px(margin.left));
    apply_style_ops_to_layout(&box_patch, &mut margin_layout);
    let margin = margin_layout.resolved_margin_against(Some(cw));
    let margin = [margin.top, margin.right, margin.bottom, margin.left];

    let overscan = d.overscan;
    let outer_padding = [
        (overscan + margin[0]).clamp(0.0, ch * 0.20),
        (overscan + margin[1]).clamp(0.0, cw * 0.20),
        (overscan + margin[2]).clamp(0.0, ch * 0.20),
        (overscan + margin[3]).clamp(0.0, cw * 0.20),
    ];
    let avail_w = (cw - outer_padding[3] - outer_padding[1]).max(1.0);
    let avail_h = (ch - outer_padding[0] - outer_padding[2]).max(1.0);

    let width_cap = match css_part_declared_width(&box_patch) {
        Some(
            LengthSpec::Auto
            | LengthSpec::Shrink
            | LengthSpec::Fill
            | LengthSpec::MinContent
            | LengthSpec::MaxContent
            | LengthSpec::FitContent,
        ) => avail_w,
        Some(width) => width
            .resolve_with(Some(avail_w), Some((cw, ch)))
            .filter(|value| value.is_finite() && *value > 0.0)
            .map(|value| value.clamp(1.0, avail_w))
            .unwrap_or(avail_w),
        None => (avail_w * d.box_.width_fraction).clamp(1.0, avail_w),
    };

    let mut content_layout = LayoutStyle::default();
    let padding = d.padding;
    content_layout.padding_top = Some(LengthSpec::Px(padding.top));
    content_layout.padding_right = Some(LengthSpec::Px(padding.right));
    content_layout.padding_bottom = Some(LengthSpec::Px(padding.bottom));
    content_layout.padding_left = Some(LengthSpec::Px(padding.left));
    apply_style_ops_to_layout(&content_patch, &mut content_layout);
    let padding = content_layout.resolved_padding_against(Some(width_cap));
    let mirrored_columns = ui.chrome.settings.with_untracked(|settings| {
        ui.display
            .overlay
            .with_untracked(|id| id.name_on_left(settings, skin))
    });
    let content_padding = if mirrored_columns {
        [padding.top, padding.left, padding.bottom, padding.right]
    } else {
        [padding.top, padding.right, padding.bottom, padding.left]
    };

    BoxCssMetrics {
        box_opacity: box_patch.layout.opacity,
        box_transform: css_part_transform_2d(&box_patch),
        box_patch,
        content_patch,
        outer_padding,
        content_padding,
        avail_h,
        width_cap,
    }
}

fn dialogue_budget_tree(contract: nanatype_style::ContractId, ui: Stage, ctx: &BoxCtx) -> PartTree {
    let skin = &ctx.skin;
    let size = dialogue_budget_size(ui, skin);
    // Tracked here, so the plan follows the states `dialogue_states` reads.
    let _ = line_states(ui, skin, ctx.source);
    let base = dialogue_states(ui, skin, ctx.source, size);
    let resolved = resolve_ctx_dialogue(ui.display, ui.scene, ui.chrome, ctx);
    let view = drawn_for(ui, ctx.source);
    let overlay = ui.display.overlay.with(|id| id.clone());
    let speaker = !view.speaker.name.trim().is_empty();
    let single_line = skin.dialogue.overflow.unwrapped();
    let reduced = ui.chrome.reduced_motion.get_untracked();
    let quote_on_display = ui
        .chrome
        .settings
        .with(|settings| settings.integrations.chat.quote_on_display);
    let has_reply = ctx.source == Source::Display
        && !view.empty
        && view.reply.is_some()
        && !single_line
        && skin.dialogue.reply.visible
        && quote_on_display
        && overlay != OverlayId::Lyrics;
    let (vertical, left) = ui.chrome.settings.with(|settings| {
        ui.display.overlay.with(|id| {
            (
                id.vertical_text(settings, skin),
                id.name_on_left(settings, skin),
            )
        })
    });
    let d = &resolved.dialogue;
    let column = plate_in_column(&d.nameplate, vertical, left).then_some(left);
    let nameplate = nameplate_states(base.clone(), &d.nameplate, column);
    let portrait = portrait_states(base.clone(), &d.portrait);
    let continue_states = continue_states(base.clone(), &d.continue_);

    let node = |name: &str, states: &BTreeMap<String, String>| {
        PartNode::new(contract.part(name)).with_states(states.clone())
    };
    let mut content = node("content", &base);
    if has_reply {
        let states = reply_states(ui, skin, ctx.source, size);
        content.push_child(
            node("reply", &states).with_children(
                ["reply-rule", "reply-avatar", "reply-name", "reply-text"]
                    .map(|name| node(name, &states)),
            ),
        );
    }
    content.push_child(node("body", &base));
    let mut root = node("root", &base).with_children([
        node("backdrop", &base),
        node("box", &base).with_children([content]),
    ]);
    if resolved.dialogue.tail.is_some() {
        let tail_states = tail_states(ui, skin, ctx.source, size, &resolved.dialogue);
        let box_surface = ctx.box_surface(ui, &resolved, super::super::materials::enabled(ui));
        if !box_surface.integrates_tail()
            && css_part_visible(&ctx.tail_patch(ui, &resolved.dialogue), true)
        {
            root.push_child(node("tail", &tail_states));
        }
    }
    let nameplate_patch = resolve_host_part_style(
        skin,
        "nana-dialogue",
        "nameplate",
        nameplate.clone(),
        size,
        reduced,
    );
    if speaker
        && !single_line
        && !skin.speaker_decor_hidden
        && css_part_visible(&nameplate_patch, resolved.dialogue.nameplate.visible)
    {
        let text = nameplate_text_states(nameplate.clone(), &d.nameplate);
        root.push_child(node("nameplate", &nameplate).with_children([
            node("nameplate-surface", &nameplate),
            node("nameplate-text", &text),
        ]));
    }
    let portrait_patch = resolve_host_part_style(
        skin,
        "nana-dialogue",
        "portrait",
        portrait.clone(),
        size,
        reduced,
    );
    let portrait_visible = css_part_visible(&portrait_patch, resolved.dialogue.portrait.visible)
        && ctx.source != Source::Preview
        && !single_line
        && overlay != OverlayId::Lyrics
        && !view.empty;
    if portrait_visible {
        root.push_child(node("portrait", &portrait));
    }
    let continue_spec = &resolved.dialogue.continue_;
    let continue_shown = continue_spec
        .image
        .as_ref()
        .and_then(|path| ctx.url(path))
        .is_some()
        || !continue_spec.glyph.is_empty();
    let continue_patch = resolve_host_part_style(
        skin,
        "nana-dialogue",
        "continue",
        continue_states.clone(),
        size,
        reduced,
    );
    let continue_live = match ctx.source {
        Source::Display => !view.empty && view.continue_indicator,
        Source::Preview => true,
    };
    if continue_shown
        && continue_live
        && css_part_visible(&continue_patch, true)
        && !super::super::shader_effects::owns_continue(ui, ctx.source, skin)
    {
        root.push_child(
            node("continue", &continue_states)
                .with_children([node("continue-mark", &continue_states)]),
        );
    }
    for layer in [DecorLayer::Below, DecorLayer::Above] {
        let visible = css_decor_specs(ui, ctx, layer).into_iter().any(|decor| {
            decor.layer == layer
                && decor_shown(skin, &decor)
                && (decor.when != DecorWhen::Speaker || speaker)
        });
        // Artwork is declared on the decor part above the box, which a skin may
        // use without any ornament of its own.
        let artwork = layer == DecorLayer::Above && has_shader_artwork(ui, skin, ctx.source);
        if visible || artwork {
            root.push_child(node("decor", &dialogue_decor_states(base.clone(), layer)));
        }
    }
    PartTree::new(root)
}

#[derive(Clone, PartialEq)]
struct DialogueBudgetKey {
    tree: PartTree,
    env: StyleResolveEnv,
}

fn dialogue_budget_key(
    ui: Stage,
    ctx: &BoxCtx,
    contract: nanatype_style::ContractId,
) -> DialogueBudgetKey {
    let size = dialogue_budget_size(ui, &ctx.skin);
    let reduced = ui.chrome.reduced_motion.get();
    let tree = dialogue_budget_tree(contract, ui, ctx);
    let (env, _) = host_part_env(ctx.skin.compiled_style(), &tree, size, reduced);
    DialogueBudgetKey { tree, env }
}

fn dialogue_shader_admission(ui: Stage, ctx: &BoxCtx) -> RuntimeShaderAdmission {
    let Some(contract) = ctx.skin.part_registry.contract_id_by_tag("nana-dialogue") else {
        return RuntimeShaderAdmission::Unmanaged;
    };
    let Some(plan) = &ctx.skin.shader_plan else {
        return RuntimeShaderAdmission::Unmanaged;
    };
    if !plan.binds_contract(contract) {
        return RuntimeShaderAdmission::Unmanaged;
    }
    let contract = contract.clone();
    let key = {
        let ctx = ctx.clone();
        computed(move || dialogue_budget_key(ui, &ctx, contract.clone()))
    };
    let (admission, decision) = RuntimeShaderAdmission::dynamic();
    let skin = ctx.skin.clone();
    watch_effect(move || {
        let key = key.get();
        match RuntimeShaderDecision::from_part_tree(&skin, &key.tree, &key.env) {
            Ok(next) => {
                decision.set_if_changed(next);
            }
            Err(errors) => {
                let already_denied =
                    decision.with_untracked(|current| *current == RuntimeShaderDecision::Denied);
                if !already_denied {
                    RuntimeShaderDecision::report_denied(&skin, &errors);
                }
                decision.set_if_changed(RuntimeShaderDecision::Denied);
            }
        }
    });
    admission
}

/// Scoped context passed from `<DisplayTrack>` into descendant `<RichTextReveal>`
/// nodes so declarative templates render the exact scrollport / single-line /
/// vertical-rl / text-light reveal pipeline without duplicating state.
#[derive(Clone)]
pub(crate) struct DisplayRevealScope {
    pub ui: Stage,
    pub source: Source,
    pub single_line: bool,
    pub skin: Arc<PreparedSkin>,
    pub resolved: Computed<Arc<ResolvedDialogue>>,
}

/// Render a `<RichTextReveal>` nested inside `<DisplayTrack>`.
pub(crate) fn render_display_track_reveal(scope: &DisplayRevealScope) -> AnyView {
    text_port(
        scope.ui,
        scope.source,
        scope.single_line,
        &scope.skin,
        scope.resolved,
        line_text(scope.ui, scope.source).into_any(),
    )
}

/// Render a declarative `<DisplayTrack>` node with `render_children` producing
/// its inner content (e.g., `<RichTextReveal>`). When `render_children` returns
/// an empty vec, falls back to the standard reveal port.
pub(crate) fn render_display_track(
    ui: Stage,
    source: Source,
    render_children: impl Fn(&DisplayRevealScope) -> Vec<AnyView> + Send + Sync + 'static,
) -> AnyView {
    dialogue_frame(ui, source, move |scope| {
        let reveal_scope = scope.reveal_scope();
        let mut inner = render_children(&reveal_scope);
        if inner.is_empty() {
            inner.push(render_display_track_reveal(&reveal_scope));
        }
        let mut content_children = Vec::with_capacity(inner.len() + 3);
        content_children.push(dialogue_nameplate(scope, NameplatePlacement::ColumnStart));
        content_children.push(dialogue_reply(scope));
        content_children.extend(inner);
        content_children.push(dialogue_nameplate(scope, NameplatePlacement::ColumnEnd));

        vec![
            dialogue_decor(scope, DecorLayer::Below),
            dialogue_tail(scope, DecorLayer::Below),
            dialogue_shaders(scope, DecorLayer::Below),
            dialogue_surface(scope, content_children),
            dialogue_tail(scope, DecorLayer::Above),
            dialogue_decor(scope, DecorLayer::Above),
            dialogue_portrait(scope),
            dialogue_nameplate(scope, NameplatePlacement::Anchored),
            dialogue_continue(scope),
        ]
    })
}

/// The skin's dialogue box for `source` on its own.
pub fn dialogue_box(ui: Stage, source: Source) -> AnyView {
    render_display_track(ui, source, |scope| vec![render_display_track_reveal(scope)])
}

fn place_decor_layout(
    l: &mut LayoutStyle,
    inset: Option<Edges>,
    placement: nanatype_skin::Placement,
    width: LengthSpec,
    height: LengthSpec,
) {
    overlay(l);
    match inset {
        Some(inset) => {
            l.offset_top = Some(LengthSpec::Px(inset.top));
            l.offset_right = Some(LengthSpec::Px(inset.right));
            l.offset_bottom = Some(LengthSpec::Px(inset.bottom));
            l.offset_left = Some(LengthSpec::Px(inset.left));
        }
        None => {
            l.offset_left = Some(calc(placement.left.percent, placement.left.px));
            l.offset_top = Some(calc(placement.top.percent, placement.top.px));
            l.width = Some(width);
            l.height = Some(height);
        }
    }
}

fn nameplate_label_view(
    skin: Arc<PreparedSkin>,
    typo: Option<NameplateTypographySpec>,
    initial_style: NodeStyle,
    name: impl Fn() -> String + Send + Sync + 'static,
    color: impl Fn() -> Option<Rgba8> + Send + Sync + 'static,
    resolve: impl Fn(&PreparedSkin) -> Option<(NodeStyle, NameplateSpec)> + Send + 'static,
) -> AnyView {
    if let Some(typo) = typo {
        widget(
            RichTextView::new(RichText::default())
                .decorative()
                .style(initial_style),
        )
        .bind(move |v: &mut RichTextView| {
            let Some((st, p)) = resolve(&skin) else {
                return;
            };
            let sc = color();
            let want = tinted(
                &st,
                if typo.speaker_color_on_initial {
                    None
                } else {
                    sc
                },
            );
            if v.style != want {
                v.style = want;
            }
            let rich = build_nameplate_rich(&name(), &typo, &skin, sc, &p);
            if v.value != rich {
                v.value = rich;
            }
        })
        .into_any()
    } else {
        widget(Text::new("").style(initial_style))
            .bind(move |t: &mut Text| {
                if let Some((st, _)) = resolve(&skin) {
                    let want = tinted(&st, color());
                    if t.style != want {
                        t.style = want;
                    }
                }
                let n = name();
                if t.value != n {
                    t.value = n;
                }
            })
            .into_any()
    }
}

/// Whether this display window writes its dialogue top to bottom; the
/// skin's portrait layout follows the window's shape on its own.
pub(crate) fn vertical_text(ui: Stage) -> bool {
    ui.display.vertical_text(ui.chrome)
}

pub(crate) fn canvas_size(ui: Stage, skin: &PreparedSkin) -> [f32; 2] {
    ui.display.canvas_size(ui.scene, ui.chrome, skin)
}

/// Read the canvas size for style resolution without subscribing a persistent
/// node builder to viewport changes. Viewport-dependent CSS is applied by the
/// existing reactive bind/layout closures, not by rebuilding child views.
fn css_canvas_size(ui: Stage, skin: &PreparedSkin) -> [f32; 2] {
    let size = ui.display.size.get_untracked();
    if size[0] > 0.0 && size[1] > 0.0 {
        return size;
    }
    let settings = ui.chrome.settings.get_untracked();
    ui.scene.external_templates.with_untracked(|external| {
        ui.display.overlay.with_untracked(|overlay| {
            let (width, height) =
                crate::canvas::size_of_with_templates(overlay, skin, &settings, Some(&**external));
            [width, height]
        })
    })
}

fn dialogue_budget_size(ui: Stage, skin: &PreparedSkin) -> [f32; 2] {
    let size = ui.display.size.get();
    if size[0] > 0.0 && size[1] > 0.0 {
        return size;
    }
    let settings = ui.chrome.settings.get();
    ui.scene.external_templates.with(|external| {
        ui.display.overlay.with(|overlay| {
            let (width, height) =
                crate::canvas::size_of_with_templates(overlay, skin, &settings, Some(&**external));
            [width, height]
        })
    })
}

fn css_vertical_text(ui: Stage, skin: &PreparedSkin) -> bool {
    ui.chrome.settings.with_untracked(|settings| {
        ui.display
            .overlay
            .with_untracked(|overlay| overlay.vertical_text(settings, skin))
    })
}

fn resolve_ctx_dialogue(
    display: DisplayStage,
    scene: SceneStage,
    chrome: ChromeStage,
    ctx: &BoxCtx,
) -> ResolvedDialogue {
    let [w, h] = display.canvas_size(scene, chrome, &ctx.skin);
    let mut resolved = ctx.skin.resolve_dialogue((w, h));
    let left = chrome
        .settings
        .with(|s| display.overlay.with(|id| id.name_on_left(s, &ctx.skin)));
    if left {
        mirror_plate(&mut resolved.dialogue);
    }
    resolved
}

/// Moves the name plate across to the left of vertical text. A plate the
/// skin pins to the right edge is pinned to the left one instead, and the
/// text gives up its left margin for it in place of the right; any other
/// plate already stands in the columns and only changes ends.
fn mirror_plate(d: &mut Dialogue) {
    let p = &mut d.nameplate;
    let pinned = anchor_frac(p.anchor)[0] >= 1.0;
    p.anchor = match p.anchor {
        Anchor::TopLeft => Anchor::TopRight,
        Anchor::TopRight => Anchor::TopLeft,
        Anchor::Left => Anchor::Right,
        Anchor::Right => Anchor::Left,
        Anchor::BottomLeft => Anchor::BottomRight,
        Anchor::BottomRight => Anchor::BottomLeft,
        a @ (Anchor::Top | Anchor::Center | Anchor::Bottom) => a,
    };
    p.offset[0] = -p.offset[0];
    if pinned {
        std::mem::swap(&mut d.padding.left, &mut d.padding.right);
    }
}

/// What every dialogue part of one frame draws from: the window's stage,
/// the skin the frame was built for, and the box's layout for the window's
/// current size and writing direction.
#[derive(Clone)]
struct DialogueScope {
    ui: Stage,
    display: DisplayStage,
    chrome: ChromeStage,
    scene: SceneStage,
    ctx: BoxCtx,
    resolved: Computed<Arc<ResolvedDialogue>>,
    box_metrics: Computed<BoxCssMetrics>,
    line_states: Computed<LineStates>,
    single_line: bool,
    material_padding: bool,
    shader_admission: Arc<RuntimeShaderAdmission>,
}

impl DialogueScope {
    fn new(ui: Stage, ctx: BoxCtx) -> Self {
        let display = ui.display;
        let chrome = ui.chrome;
        let scene = ui.scene;
        let resolved_ctx = ctx.clone();
        let resolved =
            computed(move || Arc::new(resolve_ctx_dialogue(display, scene, chrome, &resolved_ctx)));
        let line_skin = ctx.skin.clone();
        let metrics_skin = ctx.skin.clone();
        let metrics_source = ctx.source;
        let line_states = computed(move || line_states(ui, &line_skin, metrics_source));
        let box_metrics = computed(move || {
            let _ = ui.chrome.reduced_motion.get();
            let _ = line_states.get();
            let dialogue = resolved.get();
            box_css_metrics(ui, &metrics_skin, metrics_source, &dialogue.dialogue)
        });
        let shader_admission = Arc::new(dialogue_shader_admission(ui, &ctx));
        Self {
            ui,
            display,
            chrome,
            scene,
            single_line: ctx.skin.dialogue.overflow.unwrapped(),
            material_padding: ctx.skin.dialogue.box_.shape.material.is_some(),
            shader_admission,
            ctx,
            resolved,
            box_metrics,
            line_states,
        }
    }

    fn reveal_scope(&self) -> DisplayRevealScope {
        DisplayRevealScope {
            ui: self.ui,
            source: self.ctx.source,
            single_line: self.single_line,
            skin: self.ctx.skin.clone(),
            resolved: self.resolved,
        }
    }
}

/// Where a [`dialogue_nameplate`] stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum NameplatePlacement {
    /// At the skin's anchor on the box, above the box's other layers.
    #[default]
    Anchored,
    /// In the text column before the text: a vertical plate that stands in
    /// the columns heads them.
    ColumnStart,
    /// In the text column after the text: a vertical plate mirrored to the
    /// left closes them.
    ColumnEnd,
}

/// The dialogue box's frame for `source`. `parts` builds what the frame
/// holds from its scope, in stacking order. The whole frame is rebuilt when
/// the skin or a setting the parts bake in changes.
fn dialogue_frame(
    ui: Stage,
    source: Source,
    parts: impl Fn(&DialogueScope) -> Vec<AnyView> + Send + Sync + 'static,
) -> AnyView {
    let display = ui.display;
    let chrome = ui.chrome;
    let preview = ui.preview;
    if source == Source::Display {
        display.track.reset(display.display.get_untracked());
        let mut mounted_initial = true;
        watch_effect(move || {
            let view = display.display.get();
            if mounted_initial {
                mounted_initial = false;
                return;
            }
            display.track.see(view, crate::clock::frame_ms());
        });
    }
    let key = move || {
        let skin = display.skin.get();
        let settings = chrome.settings.get();
        (
            Arc::as_ptr(&skin) as usize,
            (
                settings.playback.entrance,
                settings.skin.advanced_effects,
                display
                    .overlay
                    .with_untracked(|id| id.window_config(&settings).map(|o| o.lock)),
            ),
            chrome.locale.get(),
            display.portraits.with(|p| Arc::as_ptr(p) as usize),
            (source == Source::Preview).then(|| preview.display.with(|v| v.revision)),
            chrome.shader_preview.get(),
        )
    };
    dynamic(key, move |_| {
        let scope = DialogueScope::new(ui, BoxCtx::active_in(display, preview, source));
        let _admission_guard = enter_scene_shader_admission((*scope.shader_admission).clone());
        let held = parts(&scope);
        frame_view(&scope, held).into_any()
    })
    .into_any()
}

/// How long this skin's text takes to leave. Scramble retires itself; an
/// exit material does too. Anything else just clears.
fn text_exit_ms(skin: &PreparedSkin, materials_enabled: bool) -> u16 {
    if !materials_enabled {
        return 0;
    }
    if let Some(scramble) = &skin.dialogue.reveal.scramble {
        return scramble.exit_ms;
    }
    skin.dialogue
        .reveal
        .exit
        .as_ref()
        .filter(|exit| exit.ms > 0)
        .filter(|exit| {
            exit.material
                .as_ref()
                .is_some_and(|name| skin.material_programs.contains_key(name))
        })
        .map(|exit| exit.ms)
        .unwrap_or(0)
}

/// A still box showing `doc` in `ctx.skin`, for the skin picker.
pub fn preview_box(ui: Stage, ctx: BoxCtx, doc: &Document) -> AnyView {
    let display_stage = ui.display;
    let chrome = ui.chrome;
    let preview = ui.preview;
    let skin = ctx.skin.clone();
    display_stage.skin.set(skin.clone());
    preview.name.set(ctx.preview_name.clone());

    let now = crate::clock::now_ms();
    let units = doc.unit_count() as u32;
    let materials_enabled = super::super::materials::enabled(ui);
    let animate_text = chrome.shader_preview.get_untracked()
        && !chrome.reduced_motion.get_untracked()
        && materials_enabled
        && (skin.dialogue.reveal.light.is_some()
            || skin.dialogue.reveal.scramble.is_some()
            || skin.entrance_needs_text_layout());
    let entrance = if animate_text {
        Entrance {
            kind: skin.dialogue.reveal.entrance.kind,
            ms: skin.dialogue.reveal.entrance.ms,
        }
    } else {
        Entrance {
            kind: EntranceKind::None,
            ms: 0,
        }
    };
    let reveal = if animate_text {
        Reveal {
            visible_from: 0,
            shown: 0,
            hidden_from: units,
            segment: Some(nanatype_core::SegmentReveal {
                origin_ms: now,
                start: 0,
                reveal_ms: (0..units).map(|i| i * 65).collect::<Vec<_>>().into(),
            }),
            unit_times: None,
        }
    } else {
        Reveal::full(units)
    };
    let mut display = DisplayView::empty(entrance);
    display.revision = 1;
    display.line = Some(fresh_preview_line());
    display.doc = Arc::new(doc.clone());
    display.speaker.name = ctx.preview_name.clone();
    display.reveal = reveal;
    display.empty = false;
    preview
        .text_exit_ms
        .set(text_exit_ms(&skin, materials_enabled));
    preview.display.set(Arc::new(display));
    dialogue_box(ui, Source::Preview)
}

/// An absolutely placed overlay that never takes the pointer.
fn overlay(l: &mut LayoutStyle) {
    l.position = PositionSpec::Absolute;
    l.pointer_events = Some(PointerEventsSpec::None);
}

/// A layer covering the box that puts its child at `anchor`; the child then
/// moves by a paint transform, so content-sized parts (the name plate, the
/// continue mark) anchor anywhere without knowing their own size.
fn anchor_layer(anchor: Anchor, z: i32) -> Stack {
    const ALIGN: [AlignSpec; 3] = [AlignSpec::Start, AlignSpec::Center, AlignSpec::End];
    const JUSTIFY: [JustifySpec; 3] = [JustifySpec::Start, JustifySpec::Center, JustifySpec::End];
    let [fx, fy] = anchor_frac(anchor).map(|f| (f * 2.0) as usize);
    Stack::overlay_layer()
        .align(ALIGN[fy])
        .justify(JUSTIFY[fx])
        .with_layout(move |l| {
            l.overflow_x = OverflowSpec::Visible;
            l.overflow_y = OverflowSpec::Visible;
            l.z_index = Some(z);
        })
}

struct SingleLineBounds {
    avail_h: f32,
    max_frame_w: f32,
    pad: [f32; 4],
    port_max_w: f32,
    port_max_h: f32,
}

/// The box's fade and entrance rise right now, tracked.
fn presence(display: DisplayStage, chrome: ChromeStage) -> (f32, f32) {
    box_presence(
        display,
        &drawn(display),
        display.now.get(),
        chrome.reduced_motion.get(),
    )
}

/// The frame and what it holds:
///
/// ```text
/// outer (overscan + margin; entrance rise and shake)
///  └ frame (the box's border box; the fade and the authored transform take all of it)
///     └ parts, in stacking order (decor below, tail shadow, shaders below,
///       box <sweep, shaders above, content <plate, reply, reveal, plate>>,
///       tail, decor above, portrait, name plate, continue mark)
/// ```
fn frame_view(scope: &DialogueScope, parts: Vec<AnyView>) -> impl IntoView {
    let display = scope.display;
    let chrome = scope.chrome;
    let scene = scope.scene;
    let ctx = scope.ctx.clone();
    let source = ctx.source;
    let single_line = scope.single_line;
    let material_padding = scope.material_padding;
    let resolved = scope.resolved;
    let box_metrics = scope.box_metrics;

    let outer_layout = move |l: &mut LayoutStyle| {
        let [top, right, bottom, left] =
            box_metrics.with(|metrics| metrics.outer_padding.map(LengthSpec::Px));
        l.min_width = Some(LengthSpec::Px(0.0));
        l.min_height = Some(LengthSpec::Px(0.0));
        l.padding_left = Some(left);
        l.padding_right = Some(right);
        l.padding_top = Some(top);
        l.padding_bottom = Some(bottom);
        l.align_items = AlignSpec::Center;
        if single_line {
            l.justify_content = if !display.vertical_text(chrome) {
                JustifySpec::Center
            } else {
                JustifySpec::Start
            };
        }
    };
    let mut outer =
        widget(Stack::fill_column(0.0).with_layout(outer_layout)).on(move |e: &SizeChanged| {
            display.size.set_if_changed([e.width, e.height]);
        });
    outer = outer.bind(move |s: &mut Stack| restyle(s, outer_layout));

    let drag_window = source == Source::Display
        && chrome.settings.with_untracked(|s| {
            display.overlay.with_untracked(|id| {
                id.window_config(s)
                    .is_some_and(|o| o.lock != nanatype_settings::Lock::Locked)
            })
        });
    let frame_layout = {
        let frame_skin = ctx.skin.clone();
        Arc::new(move |l: &mut LayoutStyle| {
            let fraction = resolved.with(|r| r.dialogue.box_.width_fraction);
            if single_line {
                if !display.vertical_text(chrome) {
                    let bounds = box_metrics.with(|metrics| {
                        metrics.single_line_bounds(
                            display.canvas_size(scene, chrome, &frame_skin),
                            material_padding,
                        )
                    });
                    l.width = Some(LengthSpec::Shrink);
                    l.max_width = Some(LengthSpec::Px(bounds.max_frame_w));
                    l.height = Some(LengthSpec::Shrink);
                    l.max_height = Some(LengthSpec::Px(bounds.avail_h));
                    l.flex_grow = Some(0.0);
                    l.flex_shrink = Some(1.0);
                } else {
                    l.width = Some(LengthSpec::Percent(fraction * 100.0));
                    l.max_width = None;
                    l.height = Some(LengthSpec::Percent(100.0));
                    l.max_height = None;
                    l.flex_grow = Some(1.0);
                    l.flex_shrink = Some(1.0);
                }
            } else {
                l.width = Some(LengthSpec::Percent(fraction * 100.0));
            }
            l.min_width = Some(LengthSpec::Px(0.0));
            l.min_height = Some(LengthSpec::Px(0.0));
            l.position = PositionSpec::Relative;
            l.overflow_x = OverflowSpec::Visible;
            l.overflow_y = OverflowSpec::Visible;
            if drag_window {
                l.pointer_events = Some(PointerEventsSpec::None);
            }
            box_metrics.with(|metrics| apply_box_frame_ops(&metrics.box_patch, l));
        })
    };
    let mut frame = widget(Stack::fill_column(0.0).with_layout(&*frame_layout));
    frame = frame.bind(move |s: &mut Stack| restyle(s, &*frame_layout));
    // The box's authored transform and opacity move and fade the whole frame, so
    // its transform transition plays here too.
    let reduced_motion = nana_ui::runtime::view::untrack(|| host_motion_suppressed(scope.ui));
    frame = frame.animate(
        nana_ui::runtime::view::untrack(|| {
            box_metrics.with(|metrics| css_transition_implicits(&metrics.box_patch, reduced_motion))
        })
        .into_iter()
        .filter(|implicit| implicit.property == nana_ui_core::AnimatableProperty::Transform),
    );
    frame = frame.bind(move |s: &mut Stack| {
        let fade = match source {
            Source::Display => presence(display, chrome).0,
            Source::Preview => 1.0,
        };
        let (css_opacity, css_transform) =
            box_metrics.with(|metrics| (metrics.box_opacity, metrics.box_transform));
        restyle(s, |l| {
            l.opacity = Some(fade * css_opacity.unwrap_or(1.0));
            l.transforms.transform = css_transform.flatten();
        });
    });
    if source == Source::Display {
        // Entrance rise and screen shake, a node further out: they change every
        // frame and must not set off the skin's own transition.
        outer = outer.bind(move |s: &mut Stack| {
            let view = drawn(display);
            let now = display.now.get();
            let (dx, dy) = match view.shake {
                Some(sh) if now < sh.at_ms + u64::from(sh.ms) && !chrome.reduced_motion.get() => {
                    let left = 1.0 - (now - sh.at_ms) as f32 / sh.ms.max(1) as f32;
                    let step = now / 16;
                    (
                        noise(1, step) * sh.amp * left,
                        noise(2, step) * sh.amp * left,
                    )
                }
                _ => (0.0, 0.0),
            };
            let dy = dy + presence(display, chrome).1;
            restyle(s, |l| {
                l.transforms.transform = (dx != 0.0 || dy != 0.0).then(|| affine(dx, dy, 0.0, 1.0));
            });
        });
    }

    let frame = frame.children(parts);
    let placeholder = drag_window.then(|| {
        let placeholder_key = if display
            .overlay
            .with_untracked(|id| *id == OverlayId::Lyrics)
        {
            "lyrics-placeholder"
        } else {
            "display-placeholder"
        };
        empty_placeholder(
            scope.ui,
            "dialogue-empty-placeholder",
            placeholder_key,
            move || presence(display, chrome).0,
        )
    });
    outer.children((placeholder, frame))
}

/// The box itself, assembled through [`render_surface_with_layers_by`] with
/// sweep, shader layers, content, and shader error overlay in authoritative order.
fn dialogue_surface(scope: &DialogueScope, content_children: Vec<AnyView>) -> AnyView {
    let ui = scope.ui;
    let display = scope.display;
    let chrome = scope.chrome;
    let scene = scope.scene;
    let single_line = scope.single_line;
    let material_padding = scope.material_padding;
    let resolved = scope.resolved;
    let box_metrics = scope.box_metrics;
    let line_states = scope.line_states;
    let box_ctx = scope.ctx.clone();
    let layout_ctx = box_ctx.clone();
    let surface_admission = Arc::clone(&scope.shader_admission);

    let resolve_surface_and_bounds = move || {
        let _admission_guard = enter_scene_shader_admission((*surface_admission).clone());
        let materials_enabled = super::super::materials::enabled(ui);
        // The box patch below reads these untracked.
        let _ = line_states.get();
        let (surface, horizontal_single, bounds) = {
            let surface = box_ctx.box_surface(ui, &resolved.get(), materials_enabled);
            let surface = if has_shader_artwork(ui, &box_ctx.skin, box_ctx.source) {
                surface.artwork_shell()
            } else {
                surface
            };
            let horizontal_single = single_line && !display.vertical_text(chrome);
            let bounds = horizontal_single.then(|| {
                box_metrics.with(|metrics| {
                    metrics.single_line_bounds(
                        display.canvas_size(scene, chrome, &box_ctx.skin),
                        material_padding,
                    )
                })
            });
            (surface, horizontal_single, bounds)
        };
        (surface, horizontal_single, bounds)
    };
    let apply_box_layout = move |bounds: Option<SingleLineBounds>| {
        let layout_ctx = layout_ctx.clone();
        let shader_artwork = has_shader_artwork(ui, &layout_ctx.skin, layout_ctx.source);
        move |l: &mut LayoutStyle| {
            if let Some(bounds) = &bounds {
                l.width = Some(LengthSpec::Shrink);
                l.height = Some(LengthSpec::Shrink);
                l.max_width = Some(LengthSpec::Px(bounds.max_frame_w));
                l.max_height = Some(LengthSpec::Px(bounds.avail_h));
                l.flex_grow = Some(0.0);
            } else {
                l.width = Some(LengthSpec::Fill);
                l.height = Some(LengthSpec::Fill);
            }
            l.min_width = Some(LengthSpec::Px(0.0));
            l.min_height = Some(LengthSpec::Px(0.0));
            l.position = PositionSpec::Relative;
            l.padding_left = Some(LengthSpec::Px(0.));
            l.padding_top = Some(LengthSpec::Px(0.));
            l.padding_right = Some(LengthSpec::Px(0.));
            l.padding_bottom = Some(LengthSpec::Px(0.));
            if !shader_artwork {
                let patch = layout_ctx.box_patch(ui);
                apply_box_surface_ops(&patch, l);
                reapply_surface_owned_style_ops(&patch, l);
                rewrite_layout_asset_urls(l, &layout_ctx.urls);
                // The frame around this node already carries them.
                l.transforms.transform = None;
                l.opacity = None;
            }
        }
    };

    let (init_surface, init_horizontal_single, init_bounds) = resolve_surface_and_bounds();
    let base_stack = if init_horizontal_single {
        Stack::column(0.0)
    } else {
        Stack::fill_column(0.0)
    };
    let css_box_shaders = super::super::shader_effects::surface_layers(
        ui,
        scope.ctx.source,
        &scope.ctx.skin,
        &init_surface,
    );
    let layers = SurfaceLayers {
        below_shaders: vec![
            dialogue_sweep(scope),
            dialogue_shaders(scope, DecorLayer::Above),
        ]
        .into_iter()
        .chain(css_box_shaders)
        .collect(),
        content: vec![dialogue_content(scope, content_children)],
        extra_overlays: vec![shader_error_overlay(ui, &scope.ctx)],
        ..SurfaceLayers::default()
    };
    render_surface_with_layers_by(
        Some(&init_surface),
        base_stack,
        apply_box_layout(init_bounds),
        Some("dialogue-box".into()),
        layers,
        move |el| {
            el.bind(move |s: &mut Stack| {
                let (surf, horizontal_single, bounds) = resolve_surface_and_bounds();
                let base = if horizontal_single {
                    Stack::column(0.0)
                } else {
                    Stack::fill_column(0.0)
                };
                *s = surface_stack(Some(&surf), base, apply_box_layout(bounds));
            })
        },
    )
}

/// The text column inside the box's padding, holding `children`.
fn dialogue_content(scope: &DialogueScope, children: Vec<AnyView>) -> AnyView {
    let display = scope.display;
    let chrome = scope.chrome;
    let scene = scope.scene;
    let single_line = scope.single_line;
    let material_padding = scope.material_padding;
    let box_metrics = scope.box_metrics;
    let text_skin = scope.ctx.skin.clone();
    let urls = scope.ctx.urls.clone();
    widget(Stack::fill_column(0.))
        .bind(move |s: &mut Stack| {
            let vertical = chrome
                .settings
                .with(|s| display.overlay.with(|id| id.vertical_text(s, &text_skin)));
            let horizontal_single = single_line && !vertical;
            let size = display.canvas_size(scene, chrome, &text_skin);
            let (padding, bounds, content_patch) = box_metrics.with(|metrics| {
                let [top, right, bottom, left] = metrics.content_padding;
                let bounds =
                    horizontal_single.then(|| metrics.single_line_bounds(size, material_padding));
                (
                    [left, top, right, bottom],
                    bounds,
                    metrics.content_patch.clone(),
                )
            });
            restyle(s, |l| {
                if let Some(bounds) = &bounds {
                    l.width = Some(LengthSpec::Shrink);
                    l.height = Some(LengthSpec::Shrink);
                    l.max_width = Some(LengthSpec::Px(bounds.max_frame_w));
                    l.max_height = Some(LengthSpec::Px(bounds.avail_h));
                    l.flex_grow = Some(0.0);
                } else if single_line {
                    l.width = Some(LengthSpec::Percent(100.0));
                    l.height = Some(LengthSpec::Percent(100.0));
                    l.max_width = None;
                    l.max_height = None;
                    l.flex_grow = Some(1.0);
                }
                l.direction = Some(if vertical {
                    nana_ui_core::FlexDirection::Row
                } else {
                    nana_ui_core::FlexDirection::Column
                });
                l.flex_reverse = vertical;
                let cap = |px, percent| {
                    LengthSpec::min2(
                        nana_ui_core::LengthAtom::Px(px),
                        nana_ui_core::LengthAtom::Percent(percent),
                    )
                };
                l.padding_left = Some(if vertical {
                    LengthSpec::Px(padding[0])
                } else if let Some(bounds) = &bounds {
                    LengthSpec::Px(bounds.pad[0])
                } else {
                    cap(padding[0], 25.0)
                });
                l.padding_top = Some(if vertical {
                    LengthSpec::Px(padding[1])
                } else if let Some(bounds) = &bounds {
                    LengthSpec::Px(bounds.pad[1])
                } else {
                    cap(padding[1], 20.0)
                });
                l.padding_right = Some(if vertical {
                    LengthSpec::Px(padding[2])
                } else if let Some(bounds) = &bounds {
                    LengthSpec::Px(bounds.pad[2])
                } else if material_padding {
                    LengthSpec::min2(
                        nana_ui_core::LengthAtom::Px(padding[2]),
                        nana_ui_core::LengthAtom::Percent(18.),
                    )
                } else {
                    cap(padding[2], 25.0)
                });
                l.padding_bottom = Some(if vertical {
                    LengthSpec::Px(padding[3])
                } else if let Some(bounds) = &bounds {
                    LengthSpec::Px(bounds.pad[3])
                } else {
                    cap(padding[3], 20.0)
                });
                l.min_width = Some(LengthSpec::Px(0.));
                l.min_height = Some(LengthSpec::Px(0.));
                apply_content_layout_ops(&content_patch, l);
                rewrite_layout_asset_urls(l, &urls);
            });
        })
        .children(children)
        .into_any()
}

/// The quoted chat message, on the typewriter only.
fn dialogue_reply(scope: &DialogueScope) -> AnyView {
    (scope.ctx.source == Source::Display)
        .then(|| reply_quote(scope.ui))
        .into_any()
}

/// The name plate at `placement`.
fn dialogue_nameplate(scope: &DialogueScope, placement: NameplatePlacement) -> AnyView {
    match placement {
        NameplatePlacement::Anchored => input_skin_layer(
            scope.ui,
            &scope.ctx,
            scope.resolved,
            Arc::clone(&scope.shader_admission),
            nameplate,
        ),
        placement @ (NameplatePlacement::ColumnStart | NameplatePlacement::ColumnEnd) => {
            let ui = scope.ui;
            let ctx = scope.ctx.clone();
            let resolved = scope.resolved;
            let admission = Arc::clone(&scope.shader_admission);
            let left = placement == NameplatePlacement::ColumnEnd;
            let key_skin = ctx.skin.clone();
            let source = ctx.source;
            dynamic(
                move || layer_key(ui, &key_skin, source),
                move |_| {
                    let _guard = enter_scene_shader_admission((*admission).clone());
                    column_nameplate(ui, &ctx, resolved, left)
                },
            )
            .into_any()
        }
    }
}

fn dialogue_portrait(scope: &DialogueScope) -> AnyView {
    input_skin_layer(
        scope.ui,
        &scope.ctx,
        scope.resolved,
        Arc::clone(&scope.shader_admission),
        |ui, ctx, r| portrait(ui, ctx, &r.dialogue).into_any(),
    )
}

/// The skin's still ornaments on `layer`.
fn dialogue_decor(scope: &DialogueScope, layer: DecorLayer) -> AnyView {
    input_skin_layer(
        scope.ui,
        &scope.ctx,
        scope.resolved,
        Arc::clone(&scope.shader_admission),
        match layer {
            DecorLayer::Below => |ui, ctx, _| decor_views(ui, ctx, DecorLayer::Below).into_any(),
            DecorLayer::Above => |ui, ctx, _| decor_views(ui, ctx, DecorLayer::Above).into_any(),
        },
    )
}

/// The tail: its shadow below the box, itself above.
fn dialogue_tail(scope: &DialogueScope, layer: DecorLayer) -> AnyView {
    fn build(ui: Stage, ctx: &BoxCtx, r: &ResolvedDialogue, layer: DecorLayer) -> AnyView {
        let surface = ctx.box_surface(ui, r, super::super::materials::enabled(ui));
        let patch = ctx.tail_patch(ui, &r.dialogue);
        let (below, above) = tail(&ctx.skin, r, &surface, &patch);
        match layer {
            DecorLayer::Below => below.into_any(),
            DecorLayer::Above => above.into_any(),
        }
    }
    input_skin_layer(
        scope.ui,
        &scope.ctx,
        scope.resolved,
        Arc::clone(&scope.shader_admission),
        match layer {
            DecorLayer::Below => |ui, ctx, r| build(ui, ctx, r, DecorLayer::Below),
            DecorLayer::Above => |ui, ctx, r| build(ui, ctx, r, DecorLayer::Above),
        },
    )
}

/// The skin's GPU programs on `layer`, with the ornaments they paint.
fn dialogue_shaders(scope: &DialogueScope, layer: DecorLayer) -> AnyView {
    responsive_shaders(scope, layer)
}

fn dialogue_continue(scope: &DialogueScope) -> AnyView {
    input_skin_layer(
        scope.ui,
        &scope.ctx,
        scope.resolved,
        Arc::clone(&scope.shader_admission),
        |ui, ctx, r| continue_indicator(ui, ctx, &r.dialogue).into_any(),
    )
}

fn dialogue_sweep(scope: &DialogueScope) -> AnyView {
    input_skin_layer(
        scope.ui,
        &scope.ctx,
        scope.resolved,
        Arc::clone(&scope.shader_admission),
        sweep_layer,
    )
}

/// A dashed outline of the window, shown as its content (`presence`, 0..1)
/// fades out, so an unlocked overlay can be found and moved while empty.
pub(crate) fn empty_placeholder(
    ui: Stage,
    key: &'static str,
    hint: &'static str,
    presence: impl Fn() -> f32 + Send + Sync + 'static,
) -> AnyView {
    let mut st = NodeStyle::default();
    {
        let l = Arc::make_mut(&mut st.layout);
        l.font_size = Some(14.0);
        l.paint_colors.color = Some(nana_ui_core::PaintColor::srgb(c(Rgba8::rgba(
            255, 255, 255, 220,
        ))));
        l.white_space = nana_ui_core::WhiteSpaceSpec::Nowrap;
    }
    widget(Stack::column(0.).with_layout(|l| {
        overlay(l);
        l.paint_colors.background = Some(nana_ui_core::PaintColor::srgb(c(Rgba8::rgba(
            24, 24, 28, 140,
        ))));
    }))
    .css(nana_ui::runtime::view::css! {
        inset: 6px;
        align-items: center;
        justify-content: center;
        border: 1.5px dashed rgba(255, 255, 255, 0.6);
        border-radius: 10px;
    })
    .bind(move |s: &mut Stack| restyle(s, |l| l.opacity = Some(1.0 - presence())))
    .key(key)
    .children(
        widget(Text::new(ui.now_t(hint)).style(st)).bind(move |t: &mut Text| {
            let value = I18N.t_in(ui.chrome.locale.get(), hint);
            if t.value != value {
                t.value = value;
            }
        }),
    )
    .into_any()
}

/// Explicit error overlay rendered inside the dialogue box when its
/// `ShaderTarget::Artwork` program failed or was disabled by GPU policy,
/// instead of silently masking the error with a static image.
fn shader_error_overlay(ui: Stage, ctx: &BoxCtx) -> AnyView {
    let ctx = ctx.clone();
    dynamic(
        move || {
            let err = super::super::shader_effects::artwork_error(ui, ctx.source, &ctx.skin);
            (err, ui.chrome.locale.get())
        },
        move |(err, locale)| {
            let Some(detail) = err.as_deref() else {
                return widget(Stack::column(0.)).into_any();
            };
            let msg = I18N.tr_in(*locale, "skin-shader-failed", &[("detail", detail.into())]);
            let mut st = NodeStyle::default();
            {
                let l = Arc::make_mut(&mut st.layout);
                l.font_size = Some(13.0);
                l.paint_colors.color = Some(nana_ui_core::PaintColor::srgb(c(Rgba8::rgba(
                    255, 240, 240, 255,
                ))));
                l.padding_left = Some(LengthSpec::Px(12.0));
                l.padding_right = Some(LengthSpec::Px(12.0));
            }
            widget(Stack::column(0.).with_layout(|l| {
                overlay(l);
                l.paint_colors.background = Some(nana_ui_core::PaintColor::srgb(c(Rgba8::rgba(
                    48, 12, 16, 228,
                ))));
            }))
            .css(nana_ui::runtime::view::css! {
                inset: 6px;
                align-items: center;
                justify-content: center;
                border: 1.5px solid rgba(255, 110, 110, 0.9);
                border-radius: 10px;
            })
            .key("dialogue-shader-error")
            .children(widget(Text::new(msg).style(st)))
            .into_any()
        },
    )
    .css(nana_ui::runtime::view::css! { position: absolute; inset: 0; pointer-events: none; })
    .into_any()
}

/// Custom GPU paint always precedes the text, even for ornaments whose
/// static artwork is drawn above the box.
fn shader_layers(ui: Stage, ctx: &BoxCtx, layer: DecorLayer) -> Vec<AnyView> {
    let mut layers = Vec::new();
    let materials_enabled = super::super::materials::enabled(ui);
    if layer == DecorLayer::Above {
        let patch = dialogue_decor_patch(ui, &ctx.skin, ctx.source, layer);
        let mut shader_surface = Surface::default();
        let urls = ui.display.asset_urls.get_untracked();
        apply_surface_style(
            &ctx.skin,
            &patch,
            &mut shader_surface,
            &urls,
            host_motion_suppressed(ui),
        );
        // Artwork owns the box canvas and must stay beneath text, even though
        // its contract selector is the dialogue decor layer. Overlay effects
        // remain in `decor_views` above the text.
        shader_surface
            .shader_effects
            .retain(|effect| effect.target == nanatype_pkg::ShaderTarget::Artwork);
        layers.extend(super::super::shader_effects::surface_layers(
            ui,
            ctx.source,
            &ctx.skin,
            &shader_surface,
        ));
    }
    for dec in &css_decor_specs(ui, ctx, layer) {
        if dec.layer != layer || !decor_shown(&ctx.skin, dec) {
            continue;
        }
        let Some(id) = &dec.shader else {
            continue;
        };
        let shape = Surface::decor_image_for(
            &ctx.skin,
            dec,
            dec.image.as_ref().and_then(|p| ctx.url(p)),
            materials_enabled,
        )
        .program_coverage();
        let Some(v) = super::super::shader_effects::view(
            ui,
            ctx.source,
            &ctx.skin,
            id,
            shape,
            nanatype_pkg::ShaderTarget::Background,
        ) else {
            continue;
        };
        let placement = place(dec.anchor, dec.offset, dec.size);
        let [width, height] = dec.size.map(len);
        let dec = dec.clone();
        let source = ctx.source;
        layers.push(
            widget(Stack::row(0.).with_layout(move |l| {
                place_decor_layout(l, dec.inset, placement, width, height);
                l.opacity = Some(dec.opacity);
            }))
            .visible(move || match source {
                Source::Preview => true,
                _ if dec.when != DecorWhen::Speaker => true,
                Source::Display => !drawn(ui.display).speaker.name.trim().is_empty(),
            })
            .children(v)
            .into_any(),
        );
    }
    layers
}

fn responsive_shaders(scope: &DialogueScope, layer: DecorLayer) -> AnyView {
    let ui = scope.ui;
    let ctx = scope.ctx.clone();
    let admission = Arc::clone(&scope.shader_admission);
    dynamic(
        move || ui.display.size.get(),
        move |_| {
            let _admission_guard =
                enter_scene_shader_admission((*admission).clone());
            shader_art(ui, &ctx, layer)
        },
    )
    .css(nana_ui::runtime::view::css! { position: absolute; inset: 0; pointer-events: none; overflow: visible; })
    .into_any()
}

/// The skin's GPU programs on one layer, with the ornaments they paint.
fn shader_art(ui: Stage, ctx: &BoxCtx, layer: DecorLayer) -> AnyView {
    let layers = shader_layers(ui, ctx, layer);
    let decor_items = css_decor_specs(ui, ctx, layer);
    let art: Vec<_> = decor_items
        .iter()
        .filter(|d| d.layer == layer && d.shader.is_some() && decor_shown(&ctx.skin, d))
        .map(|d| decor_view(ui, ctx, d))
        .collect();
    (art, layers).into_any()
}

/// A skin layer rebuilt from the resolved layout when the window's size or
/// writing direction changes.
/// Everything a layer beside the text is built from, tracked: such a layer is
/// rebuilt when any of it changes.
fn layer_key(
    ui: Stage,
    skin: &PreparedSkin,
    source: Source,
) -> ([f32; 2], (bool, bool), bool, LineStates) {
    let sides = ui.chrome.settings.with(|s| {
        ui.display
            .overlay
            .with(|id| (id.vertical_text(s, skin), id.name_on_left(s, skin)))
    });
    (
        ui.display.size.get(),
        sides,
        ui.chrome.reduced_motion.get(),
        line_states(ui, skin, source),
    )
}

fn input_skin_layer(
    ui: Stage,
    ctx: &BoxCtx,
    resolved: Computed<Arc<ResolvedDialogue>>,
    admission: Arc<RuntimeShaderAdmission>,
    build: fn(Stage, &BoxCtx, &ResolvedDialogue) -> AnyView,
) -> AnyView {
    let ctx = ctx.clone();
    let skin = ctx.skin.clone();
    let source = ctx.source;
    dynamic(move || layer_key(ui, &skin, source), move |_| {
        let _admission_guard = enter_scene_shader_admission((*admission).clone());
        build(ui, &ctx, &nana_ui::runtime::view::untrack(|| resolved.get()))
    })
        .css(nana_ui::runtime::view::css! { position: absolute; inset: 0; pointer-events: none; overflow: visible; })
        .into_any()
}

fn sweep_layer(ui: Stage, ctx: &BoxCtx, resolved: &ResolvedDialogue) -> AnyView {
    let source = ctx.source;
    let materials_enabled = super::super::materials::enabled(ui);
    let sweep = super::super::effects::sweep::effective(&resolved.dialogue.sweep).then(|| {
        let surface = ctx.box_surface(ui, resolved, materials_enabled);
        let spec = resolved.dialogue.sweep.clone();
        dynamic(
            move || {
                !ui.chrome.reduced_motion.get()
                    && ui.chrome.settings.with(|s| s.skin.motion)
                    && match source {
                        Source::Display => !drawn(ui.display).empty,
                        Source::Preview => false,
                    }
            },
            move |animated| {
                super::super::effects::sweep::view(surface.clone(), spec.clone(), *animated)
            },
        )
        .css(nana_ui::runtime::view::css! { position: absolute; inset: 0; pointer-events: none; })
        .into_any()
    });
    sweep.into_any()
}

/// A fixed quote above horizontal text or to the right of vertical text.
/// It stays outside the body's scrollport when following long text.
fn reply_quote(ui: Stage) -> AnyView {
    let display = ui.display;
    let chrome = ui.chrome;
    if display
        .overlay
        .with_untracked(|id| *id == OverlayId::Lyrics)
    {
        return widget(Stack::column(0.0)).into_any();
    }
    let quote = dynamic(
        move || {
            let css = display.skin.with(|skin| {
                // Tracks what the states below read; the quote itself is only
                // rebuilt when its look comes out different.
                let _ = layer_key(ui, skin, Source::Display);
                let size = css_canvas_size(ui, skin);
                QuoteCss::resolve(
                    skin,
                    "nana-dialogue",
                    &reply_states(ui, skin, Source::Display, size),
                    size,
                    ui.chrome.reduced_motion.get_untracked(),
                )
            });
            let quote_on_display = chrome
                .settings
                .with(|s| s.integrations.chat.quote_on_display);
            (drawn(display).revision, css, quote_on_display)
        },
        move |(_, css, _)| {
            let skin = display.skin.get_untracked();
            let view = drawn_untracked_for(ui, Source::Display);
            let shown = !view.empty
                && !skin.dialogue.overflow.unwrapped()
                && skin.dialogue.reply.visible
                && chrome
                    .settings
                    .with_untracked(|s| s.integrations.chat.quote_on_display);
            match view.reply.as_ref().filter(|_| shown) {
                Some(reply) => super::super::quote::display_quote_view(
                    ui,
                    &skin,
                    &skin.dialogue.reply,
                    reply,
                    &skin.dialogue.text,
                    super::super::quote::backdrop(
                        skin.dialogue.box_.color,
                        has_dialogue_artwork(ui, &skin, Source::Display),
                    ),
                    css.clone(),
                ),
                None => widget(Stack::column(0.0)).into_any(),
            }
        },
    );
    widget(Stack::column(0.))
        .bind(move |s: &mut Stack| {
            let skin = display.skin.get();
            let view = drawn(display);
            let shown = !view.empty
                && view.reply.is_some()
                && !skin.dialogue.overflow.unwrapped()
                && skin.dialogue.reply.visible
                && chrome
                    .settings
                    .with(|s| s.integrations.chat.quote_on_display);
            let vertical = chrome
                .settings
                .with(|s| display.overlay.with(|id| id.vertical_text(s, &skin)));
            restyle(s, |l| {
                l.display = Some(if shown {
                    nana_ui_core::DisplaySpec::Flex
                } else {
                    nana_ui_core::DisplaySpec::None
                });
                l.width = Some(if vertical {
                    LengthSpec::Px(super::super::quote::column_width(
                        &skin.dialogue.reply,
                        &skin.dialogue.text,
                    ))
                } else {
                    LengthSpec::Fill
                });
                l.height = Some(if vertical {
                    LengthSpec::Fill
                } else {
                    LengthSpec::Shrink
                });
                l.flex_grow = Some(0.);
                l.flex_shrink = Some(0.);
            });
        })
        .children(quote)
        .into_any()
}

/// The text area: clips at the box's padding edge. On the typewriter the
/// text sits in a column the host scrolls up as typing passes the bottom.
fn text_port(
    ui: Stage,
    source: Source,
    single_line: bool,
    skin: &Arc<PreparedSkin>,
    resolved: Computed<Arc<ResolvedDialogue>>,
    content: AnyView,
) -> AnyView {
    let port_skin = skin.clone();
    let material_padding = skin.dialogue.box_.shape.material.is_some();
    let port_stack = move || {
        if single_line && !vertical_text(ui) {
            let bounds = resolved.with(|r| {
                let metrics = box_css_metrics(ui, &port_skin, source, &r.dialogue);
                metrics.single_line_bounds(canvas_size(ui, &port_skin), material_padding)
            });
            Stack::column(0.0).with_layout(move |l| {
                l.position = PositionSpec::Relative;
                l.align_items = AlignSpec::Start;
                l.width = Some(LengthSpec::Shrink);
                l.height = Some(LengthSpec::Shrink);
                l.max_width = Some(LengthSpec::Px(bounds.port_max_w));
                l.max_height = Some(LengthSpec::Px(bounds.port_max_h));
                l.min_width = Some(LengthSpec::Px(0.0));
                l.min_height = Some(LengthSpec::Px(0.0));
                l.flex_grow = Some(0.0);
                l.flex_shrink = Some(1.0);
                l.overflow_y = OverflowSpec::Hidden;
                l.overflow_x = OverflowSpec::Hidden;
            })
        } else {
            Stack::fill_column(0.0).with_layout(|l| {
                l.position = PositionSpec::Relative;
                l.min_width = Some(LengthSpec::Px(0.0));
                l.min_height = Some(LengthSpec::Px(0.0));
                l.overflow_y = OverflowSpec::Hidden;
                l.overflow_x = OverflowSpec::Hidden;
            })
        }
    };
    let mut port = widget(port_stack()).on(move |e: &SizeChanged| {
        ui.display.text_area_height.set_if_changed(e.height);
    });
    if single_line {
        port = port.bind(move |s: &mut Stack| *s = port_stack());
    }
    if source != Source::Display {
        return port.children(content).into_any();
    }
    let scroller_base = if single_line {
        Stack::column(0.0)
            .width(LengthSpec::Shrink)
            .with_layout(|l| {
                l.position = PositionSpec::Relative;
                l.min_width = Some(LengthSpec::Px(0.0));
                l.flex_shrink = Some(0.0);
            })
    } else {
        Stack::column(0.0).width(LengthSpec::Fill).with_layout(|l| {
            l.position = PositionSpec::Relative;
            l.min_width = Some(LengthSpec::Px(0.0));
            l.flex_shrink = Some(0.0);
        })
    };
    let scroller = widget(scroller_base)
        .bind(move |s: &mut Stack| {
            let scroll = ui.display.text_scroll.get();
            let vertical = vertical_text(ui);
            restyle(s, |l| {
                if single_line {
                    l.width = Some(if vertical {
                        LengthSpec::Fill
                    } else {
                        LengthSpec::Shrink
                    });
                }
                l.height = vertical.then_some(LengthSpec::Percent(100.0));
                l.transforms.transform = (scroll != overflow::Scroll::default()).then(|| {
                    // Vertical columns stack right to left and run down.
                    if vertical {
                        affine(scroll.block, -scroll.inline, 0.0, 1.0)
                    } else {
                        affine(-scroll.inline, -scroll.block, 0.0, 1.0)
                    }
                });
            });
        })
        .children(content);
    port.node_ref(ui.display.text_port)
        .children(scroller)
        .into_any()
}

/// The body's own style, tracking the states of the line.
fn body_css_patch(ui: Stage, skin: &PreparedSkin, source: Source) -> StylePatch {
    let _ = line_states(ui, skin, source);
    let size = css_canvas_size(ui, skin);
    let states = dialogue_states(ui, skin, source, size);
    resolve_host_part_style(
        skin,
        "nana-dialogue",
        "body",
        states,
        size,
        ui.chrome.reduced_motion.get_untracked(),
    )
}

/// The typewriter's text, rebuilt when the display view changes, or when a
/// state of the line changes how the body looks. Anything else keeps the text
/// node, and with it the document's identity.
fn line_text(ui: Stage, source: Source) -> impl IntoView {
    dynamic(
        move || {
            let skin = ui.display.skin.get_untracked();
            let sticker_scale = ui
                .chrome
                .settings
                .with(|s| s.assets.sticker_scale.to_bits());
            (
                drawn_for(ui, source).revision,
                body_css_patch(ui, &skin, source),
                sticker_scale,
            )
        },
        move |(_, patch, _)| {
            let skin = ui.display.skin.get_untracked();
            let reduced = ui.chrome.reduced_motion.get_untracked();
            let view = drawn_untracked_for(ui, source);
            if view.empty {
                return widget(Stack::column(0.0)).into_any();
            }
            let mut base = Base::dialogue(&skin, view.entrance, reduced);
            base.apply_css(&skin, patch);
            let materials_enabled = super::super::materials::enabled(ui);
            if let Some(material) = project_text_material(&skin, patch, materials_enabled) {
                base.material = material;
            }
            base.sticker_scale = ui
                .chrome
                .settings
                .with_untracked(|s| s.assets.sticker_scale);
            base.light_preview = source == Source::Preview;
            if let Some((at_ms, ms)) = view.exit.and_then(|e| e.presentation()) {
                base.light_exit = Some((at_ms, ms));
                if base.layout_material.is_none() {
                    base.masks.entrance = None;
                }
                let elapsed = crate::clock::now_ms().saturating_sub(at_ms);
                if super::super::materials::enabled(ui)
                    && let Some(spec) = &skin.dialogue.reveal.exit
                {
                    base.masks.exit = skin_mask(
                        &skin,
                        spec.material.as_deref(),
                        spec.scope,
                        u64::from(ms).saturating_sub(elapsed),
                    );
                }
                base.masks.freeze_reveal = Some(std::time::Duration::ZERO);
            }
            let (doc, reveal) = view.page();
            // Published in every overflow mode: `data-overflowing` measures it
            // even where the text never scrolls.
            let page = overflow::PageKey::of(&view);
            document_on(ui, &doc, &base, Timing::Reveal(reveal), Some(page), source)
        },
    )
}

/// Pseudo-random in -1..1 from an integer, stable across frames.
fn noise(i: u32, step: u64) -> f32 {
    let mut x = (u64::from(i) << 32 ^ step).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    x ^= x >> 29;
    x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 32;
    (x as u32) as f32 / u32::MAX as f32 * 2.0 - 1.0
}

/// The speaker's name for the box's source, tracked.
fn speaker(ui: Stage, ctx: &BoxCtx) -> impl Fn() -> String + Send + 'static {
    let display = ui.display;
    let source = ctx.source;
    let preview = ctx.preview_name.clone();
    move || match source {
        Source::Display => drawn(display).speaker.name.clone(),
        Source::Preview => preview.clone(),
    }
}

/// The speaker's own name colour for the box's source, tracked.
fn speaker_color(ui: Stage, ctx: &BoxCtx) -> impl Fn() -> Option<Rgba8> + Send + 'static {
    let display = ui.display;
    let source = ctx.source;
    move || match source {
        Source::Display => drawn(display).speaker.color,
        Source::Preview => None,
    }
}

/// `st` with the name in `color`, when the speaker has one.
fn tinted(st: &NodeStyle, color: Option<Rgba8>) -> NodeStyle {
    let mut st = st.clone();
    if let Some(color) = color {
        Arc::make_mut(&mut st.layout).paint_colors.color =
            Some(nana_ui_core::PaintColor::srgb(c(color)));
    }
    st
}

/// Whether a speaker is showing (the typewriter hides when empty), tracked.
fn has_speaker(ui: Stage, ctx: &BoxCtx) -> impl Fn() -> bool + Send + 'static {
    let display = ui.display;
    let source = ctx.source;
    let preview = !ctx.preview_name.trim().is_empty();
    move || match source {
        Source::Display => {
            let v = drawn(display);
            !v.empty && !v.speaker.name.trim().is_empty()
        }
        Source::Preview => preview,
    }
}

/// Whether the plate stands in the vertical columns rather than at its
/// anchor: only a plate pinned to the side the name stands on keeps its
/// place (after [`mirror_plate`], the left one when `left`).
fn plate_in_column(p: &NameplateSpec, vertical: bool, left: bool) -> bool {
    let x = anchor_frac(p.anchor)[0];
    vertical && if left { x > 0.0 } else { x < 1.0 }
}

fn plate_label_style(ui: Stage, skin: &PreparedSkin, d: &Dialogue) -> NodeStyle {
    let p = &d.nameplate;
    let mut st = NodeStyle::default();
    let l = Arc::make_mut(&mut st.layout);
    l.paint.text_material = super::super::materials::enabled(ui)
        .then(|| super::super::materials::resolve(skin, d.text.material.as_deref()))
        .flatten();
    l.font_size = Some(p.size);
    l.font_weight = Some(skin.fonts.name.weight);
    l.text_ext.font_family = skin.fonts.name.families.first().cloned();
    l.paint_colors.color = Some(nana_ui_core::PaintColor::srgb(c(p.text_color)));
    l.white_space = nana_ui_core::WhiteSpaceSpec::Nowrap;
    if let Some(stroke) = &p.stroke {
        surface::text_stroke(l, stroke);
    }
    if let Some(s) = &p.text_shadow {
        surface::text_shadow(l, s);
    }
    st
}

/// Build per-grapheme [`RichText`] for a nameplate with [`NameplateTypographySpec`].
fn build_nameplate_rich(
    name: &str,
    typo: &NameplateTypographySpec,
    skin: &Skin,
    speaker_col: Option<Rgba8>,
    p: &NameplateSpec,
) -> RichText {
    let mut b = RichText::builder();
    for (idx, g) in name.graphemes(true).enumerate() {
        let mut span = RichSpanStyle::new();
        if idx == 0 {
            if (typo.initial_scale - 1.0).abs() > f32::EPSILON {
                span = span.size_em(typo.initial_scale);
            }
            let col = if typo.speaker_color_on_initial {
                speaker_col
                    .or_else(|| typo.initial_color.map(|cr| skin.color(cr)))
                    .unwrap_or(p.text_color)
            } else if let Some(cr) = typo.initial_color {
                skin.color(cr)
            } else {
                speaker_col.unwrap_or(p.text_color)
            };
            span = span.color(nana_ui_core::PaintColor::srgb(c(col)));
            if let Some(w) = typo.initial_weight {
                span = span.weight(w);
            }
        } else {
            let scale = if typo.glyph_scales.is_empty() {
                1.0
            } else {
                typo.glyph_scales[(idx - 1) % typo.glyph_scales.len()]
            };
            if (scale - 1.0).abs() > f32::EPSILON {
                span = span.size_em(scale);
            }
            let col = if typo.speaker_color_on_initial {
                p.text_color
            } else {
                speaker_col.unwrap_or(p.text_color)
            };
            span = span.color(nana_ui_core::PaintColor::srgb(c(col)));
        }
        if typo.letter_spacing != 0.0 {
            span = span.letter_spacing(typo.letter_spacing);
        }
        b.push(g, span);
    }
    b.build()
}

/// The name plate as a column of its own beside vertical text: the box
/// holds one at each end, `left` closing the columns, and shows the one on
/// the side the settings choose.
fn column_nameplate(
    ui: Stage,
    ctx: &BoxCtx,
    resolved: Computed<Arc<ResolvedDialogue>>,
    left: bool,
) -> AnyView {
    let ctx = ctx.clone();
    let label_ctx = ctx.clone();
    let named = has_speaker(ui, &ctx);
    let name = speaker(ui, &ctx);
    let color = speaker_color(ui, &ctx);
    let key = if left {
        "dialogue-nameplate-column-left"
    } else {
        "dialogue-nameplate-column"
    };
    let (column_nameplate_patch, column_surface_patch, column_text_patch) = {
        let size = css_canvas_size(ui, &ctx.skin);
        let reduced = ui.chrome.reduced_motion.get_untracked();
        let base_nameplate =
            nana_ui::runtime::view::untrack(|| resolved.get().dialogue.nameplate.clone());
        let states = nameplate_states(
            dialogue_states(ui, &ctx.skin, ctx.source, size),
            &base_nameplate,
            Some(left),
        );
        (
            resolve_host_part_style(
                &ctx.skin,
                "nana-dialogue",
                "nameplate",
                states.clone(),
                size,
                reduced,
            ),
            resolve_host_part_style(
                &ctx.skin,
                "nana-dialogue",
                "nameplate-surface",
                states.clone(),
                size,
                reduced,
            ),
            resolve_host_part_style(
                &ctx.skin,
                "nana-dialogue",
                "nameplate-text",
                nameplate_text_states(states, &base_nameplate),
                size,
                reduced,
            ),
        )
    };
    let column_nameplate_for_spec = Arc::new(column_nameplate_patch);
    let spec = {
        let column_nameplate_patch = Arc::clone(&column_nameplate_for_spec);
        move |skin: &PreparedSkin| {
            let (vertical, on_left) = ui.chrome.settings.with(|s| {
                ui.display
                    .overlay
                    .with(|id| (id.vertical_text(s, skin), id.name_on_left(s, skin)))
            });
            let r = resolved.get();
            let p = &r.dialogue.nameplate;
            let shown = on_left == left
                && plate_in_column(p, vertical, on_left)
                && !r.dialogue.overflow.unwrapped()
                && !skin.speaker_decor_hidden
                && css_part_visible(&column_nameplate_patch, p.visible);
            (r, shown)
        }
    };
    let spec_for_label = spec.clone();
    let label = nameplate_label_view(
        label_ctx.skin.clone(),
        label_ctx.skin.dialogue.nameplate.typography.clone(),
        NodeStyle::default(),
        name,
        color,
        move |col_skin| {
            let (r, shown) = spec_for_label(col_skin);
            let column_text_patch = column_text_patch.clone();
            shown.then(|| {
                let p = r.dialogue.nameplate.clone();
                let mut st = plate_label_style(ui, col_skin, &r.dialogue);
                let l = Arc::make_mut(&mut st.layout);
                l.writing_mode = Some(nana_ui_core::WritingModeSpec::VerticalRl);
                l.text_ext.text_orientation = Some(nana_ui_core::TextOrientationSpec::Mixed);
                l.max_height = Some(LengthSpec::Px(
                    (ui.display.text_area_height.get() - 2.0 * p.padding[0]).max(p.size),
                ));
                l.text_overflow_ellipsis = true;
                apply_node_text_style_with_materials(
                    col_skin,
                    &column_text_patch,
                    &mut st,
                    super::super::materials::enabled(ui),
                );
                (st, p)
            })
        },
    );
    let column_nameplate_layout = Arc::clone(&column_nameplate_for_spec);
    render_surface_with_layers_by(
        None,
        Stack::column(0.0),
        |_| {},
        Some(key.into()),
        SurfaceLayers::with_content(vec![label]),
        move |el| {
            el.bind(move |s: &mut Stack| {
                let (r, shown) = spec(&ctx.skin);
                let shown = shown && named();
                let p = &r.dialogue.nameplate;
                let materials_enabled = super::super::materials::enabled(ui);
                let mut plate = Surface::default();
                apply_surface_style_with(
                    &ctx.skin,
                    materials_enabled,
                    &column_surface_patch,
                    &mut plate,
                    &ctx.urls,
                    host_motion_suppressed(ui),
                );
                let [along, across] = p.padding;
                let gap = (p.size * 0.5).round().max(6.0);
                let rotate = p.rotate;
                let layout_patch = column_surface_patch.clone();
                let nameplate_layout_patch = Arc::clone(&column_nameplate_layout);
                let layout_urls = ctx.urls.clone();
                *s = surface_stack(
                    Some(&plate),
                    Stack::column(0.0).padding_xy(across, along),
                    move |l| {
                        // The plate runs down with its name, so its logical
                        // padding turns with it.
                        l.writing_mode = Some(nana_ui_core::WritingModeSpec::VerticalRl);
                        l.align_self = Some(AlignSpec::Start);
                        l.width = Some(LengthSpec::Shrink);
                        l.height = Some(LengthSpec::Shrink);
                        l.flex_grow = Some(0.0);
                        l.flex_shrink = Some(0.0);
                        l.min_height = Some(LengthSpec::Px(0.0));
                        l.max_height = Some(LengthSpec::Percent(100.0));
                        // The gap faces the text: the columns run on to the left.
                        if left {
                            l.margin_right = Some(LengthSpec::Px(gap));
                        } else {
                            l.margin_left = Some(LengthSpec::Px(gap));
                        }
                        l.pointer_events = Some(PointerEventsSpec::None);
                        l.transforms.transform =
                            (rotate != 0.0).then(|| affine(0.0, 0.0, rotate, 1.0));
                        apply_style_ops_to_layout(&layout_patch, l);
                        apply_style_ops_to_layout(&nameplate_layout_patch, l);
                        rewrite_layout_asset_urls(l, &layout_urls);
                        l.hidden = !shown;
                        l.display = Some(if shown {
                            nana_ui_core::DisplaySpec::Flex
                        } else {
                            nana_ui_core::DisplaySpec::None
                        });
                    },
                );
            })
        },
    )
}

pub(crate) fn nameplate(ui: Stage, ctx: &BoxCtx, resolved: &ResolvedDialogue) -> AnyView {
    let skin = &ctx.skin;
    let d = &resolved.dialogue;
    let p = &d.nameplate;
    let (vertical, left) = ui.chrome.settings.with_untracked(|s| {
        ui.display
            .overlay
            .with(|id| (id.vertical_text(s, skin), id.name_on_left(s, skin)))
    });
    if plate_in_column(p, vertical, left) {
        return None::<AnyView>.into_any();
    }
    let artwork_clearance = if d.responsive.is_some() || has_dialogue_artwork(ui, skin, ctx.source)
    {
        box_css_metrics(ui, skin, ctx.source, d).content_padding[1]
    } else {
        0.
    };
    let decor_items = {
        let mut items = css_decor_specs(ui, ctx, DecorLayer::Below);
        items.extend(css_decor_specs(ui, ctx, DecorLayer::Above));
        items
    };
    let right_clearance = if p.anchor == Anchor::TopLeft {
        decor_items
            .iter()
            .filter(|dec| {
                dec.anchor == Anchor::TopRight && dec.offset[1] <= 24.0 && dec.opacity > 0.0
            })
            .filter_map(|dec| match dec.size[0] {
                nanatype_template::Len::Px(w) => Some((w - dec.offset[0]).max(0.0) + 8.0),
                _ => None,
            })
            .fold(artwork_clearance, f32::max)
    } else {
        0.0
    };
    let (nameplate_patch, surface_patch, text_patch) = {
        let size = css_canvas_size(ui, skin);
        let reduced = ui.chrome.reduced_motion.get_untracked();
        let states = nameplate_states(dialogue_states(ui, skin, ctx.source, size), p, None);
        (
            resolve_host_part_style(
                skin,
                "nana-dialogue",
                "nameplate",
                states.clone(),
                size,
                reduced,
            ),
            resolve_host_part_style(
                skin,
                "nana-dialogue",
                "nameplate-surface",
                states.clone(),
                size,
                reduced,
            ),
            resolve_host_part_style(
                skin,
                "nana-dialogue",
                "nameplate-text",
                nameplate_text_states(states, p),
                size,
                reduced,
            ),
        )
    };
    let materials_enabled = super::super::materials::enabled(ui);
    let mut plate = Surface::default();
    apply_surface_style_with(
        skin,
        materials_enabled,
        &surface_patch,
        &mut plate,
        &ctx.urls,
        host_motion_suppressed(ui),
    );
    let mut st = plate_label_style(ui, skin, d);
    apply_node_text_style_with_materials(skin, &text_patch, &mut st, materials_enabled);
    {
        let l = Arc::make_mut(&mut st.layout);
        l.min_width = Some(LengthSpec::Px(0.0));
        l.max_width = Some(LengthSpec::Percent(100.0));
        l.flex_shrink = Some(1.0);
        l.text_overflow_ellipsis = true;
    }
    let visible = css_part_visible(&nameplate_patch, p.visible);
    let name = speaker(ui, ctx);
    let named = has_speaker(ui, ctx);
    let color = speaker_color(ui, ctx);
    let [ox, oy] = p.offset;
    if vertical {
        let l = Arc::make_mut(&mut st.layout);
        l.writing_mode = Some(nana_ui_core::WritingModeSpec::VerticalRl);
        l.text_ext.text_orientation = Some(nana_ui_core::TextOrientationSpec::Mixed);
        l.white_space = nana_ui_core::WhiteSpaceSpec::Nowrap;
        l.max_height = Some(LengthSpec::Px(
            (ui.display.size.get_untracked()[1] * 0.25).max(p.size),
        ));
        l.text_overflow_ellipsis = true;
    }
    let rotate = p.rotate;
    let anchor = css_part_anchor(&nameplate_patch, p.anchor);
    let pad = p.padding;
    let transform_offset = css_part_transform_2d(&nameplate_patch)
        .and_then(|transform| transform)
        .or_else(|| css_part_transform_2d(&surface_patch).and_then(|transform| transform))
        .map_or([ox, oy], |transform| [transform.e, transform.f]);
    let inward = if anchor_frac(anchor)[0] >= 1.0 {
        -transform_offset[0]
    } else {
        transform_offset[0]
    };
    let label = nameplate_label_view(
        skin.clone(),
        p.typography.clone(),
        st.clone(),
        name,
        color,
        {
            let plate_spec = p.clone();
            move |_| Some((st.clone(), plate_spec.clone()))
        },
    );
    let plate_shaders =
        super::super::shader_effects::surface_layers(ui, ctx.source, &ctx.skin, &plate);
    let surface_layout_patch = surface_patch.clone();
    let nameplate_layout_patch = nameplate_patch;
    let surface_layout_urls = ctx.urls.clone();
    let plate_view = surface::render_surface_with_layers(
        Some(&plate),
        Stack::row(0.0).padding_xy(pad[0], pad[1]),
        move |l| {
            l.transforms.transform = Some(affine(ox, oy, rotate, 1.0));
            l.min_width = Some(LengthSpec::Px(0.0));
            l.max_width = Some(calc(100.0, -inward.max(0.0) - right_clearance));
            apply_style_ops_to_layout(&surface_layout_patch, l);
            apply_style_ops_to_layout(&nameplate_layout_patch, l);
            rewrite_layout_asset_urls(l, &surface_layout_urls);
        },
        Some("dialogue-nameplate".into()),
        SurfaceLayers {
            below_shaders: plate_shaders,
            content: vec![label],
            ..SurfaceLayers::default()
        },
    );
    let single_line_skin = skin.dialogue.overflow.unwrapped();
    let speaker_decor_hidden = skin.speaker_decor_hidden;
    widget(anchor_layer(anchor, 3))
        .visible(move || visible && named() && !single_line_skin && !speaker_decor_hidden)
        .children(plate_view)
        .into_any()
}

fn portrait(ui: Stage, ctx: &BoxCtx, d: &Dialogue) -> impl IntoView + use<> {
    let p = d.portrait.clone();
    let skin = ctx.skin.clone();
    let source = ctx.source;
    let [w, h] = p.size;
    let size = css_canvas_size(ui, &skin);
    let reduced = ui.chrome.reduced_motion.get_untracked();
    let patch = {
        let states = portrait_states(dialogue_states(ui, &skin, source, size), &p);
        resolve_host_part_style(&skin, "nana-dialogue", "portrait", states, size, reduced)
    };
    let visible = css_part_visible(&patch, p.visible);
    let stands_on_side = !css_part_declares_inset(&patch);
    let single_line = skin.dialogue.overflow.unwrapped();
    let mut surface = Surface::default();
    apply_surface_style(
        &skin,
        &patch,
        &mut surface,
        &ctx.urls,
        host_motion_suppressed(ui),
    );
    let shaders = super::super::shader_effects::surface_layers(ui, source, &skin, &surface);
    let layout_patch = patch.clone();
    let layout_urls = ctx.urls.clone();
    let layout_fn = move |l: &mut LayoutStyle| {
        overlay(l);
        l.width = Some(LengthSpec::Px(w));
        l.height = Some(LengthSpec::Px(h));
        l.border_radius = Some(p.radius);
        if stands_on_side {
            l.offset_bottom = Some(LengthSpec::Px(0.0));
            match p.side {
                Side::Left => {
                    l.offset_left = Some(LengthSpec::Px(-w * 0.5));
                }
                Side::Right => {
                    l.offset_right = Some(LengthSpec::Px(-w * 0.5));
                }
            }
        }
        apply_style_ops_to_layout(&layout_patch, l);
        rewrite_layout_asset_urls(l, &layout_urls);
    };
    let mut base_layout = patch.layout.clone();
    rewrite_layout_asset_urls(&mut base_layout, &ctx.urls);
    let base_layers = base_layout.paint.background_layers.clone();
    let bind = move |s: &mut Stack| {
        let variant = ui.display.display.with(|v| v.portrait.clone());
        let url = ui.display.portraits.with(|map| {
            variant
                .as_ref()
                .and_then(|v| map.get(v))
                .or_else(|| map.get("default"))
                .cloned()
        });
        let avatar = match source {
            Source::Display => drawn(ui.display).speaker.avatar.clone(),
            Source::Preview => None,
        };
        let url = url.or_else(|| {
            avatar.and_then(|a| ui.display.asset_urls.with(|urls| urls.get(&a).cloned()))
        });
        let mut layers = base_layers.clone();
        if let Some(url) = url {
            layers.push(BackgroundImage::url_with_fit(
                url,
                BackgroundImageFit::Contain,
            ));
        }
        restyle(s, |l| l.paint.background_layers = layers.clone());
    };
    let visible_gate = move || {
        visible
            && source != Source::Preview
            && !single_line
            && ui.display.overlay.with(|id| *id != OverlayId::Lyrics)
            && !(source == Source::Display && drawn(ui.display).empty)
    };
    render_surface_with_layers_by(
        Some(&surface),
        Stack::row(0.0),
        layout_fn,
        Some("dialogue-portrait".into()),
        SurfaceLayers {
            below_shaders: shaders,
            ..SurfaceLayers::default()
        },
        move |el| el.visible(visible_gate).bind(bind),
    )
    .into_any()
}

fn decor_view(ui: Stage, ctx: &BoxCtx, dec: &DecorSpec) -> AnyView {
    let ctx = ctx.clone();
    let dec = dec.clone();
    let source = ctx.source;
    let speaker_only = dec.when == DecorWhen::Speaker;
    let motion_enabled = dec.opacity > 0.0 && dec.motion.is_some_and(|m| m.amplitude > 0.0);
    dynamic(
        move || {
            let view = ui.display.display.get();
            let live = match source {
                Source::Display => !view.empty,
                Source::Preview => ui.chrome.shader_preview.get(),
            };
            motion_enabled
                && live
                && ui.chrome.settings.with(|s| s.skin.advanced_effects)
                && !ui.chrome.reduced_motion.get()
                && (!speaker_only || !view.speaker.name.trim().is_empty())
        },
        move |animate| {
            let speaker = speaker_only.then(|| has_speaker(ui, &ctx));
            decor_on(
                &ctx.skin,
                &dec,
                speaker,
                dec.image.as_ref().and_then(|path| ctx.url(path)),
                *animate,
                super::super::materials::enabled(ui),
            )
        },
    )
    .css(nana_ui::runtime::view::css! { position: absolute; inset: 0; pointer-events: none; overflow: visible; })
    .into_any()
}

/// Whether a decor belongs on a box of `source` at all.
pub(crate) fn decor_shown(skin: &PreparedSkin, dec: &DecorSpec) -> bool {
    match dec.when {
        DecorWhen::Always | DecorWhen::Display => true,
        DecorWhen::Speaker => !skin.speaker_decor_hidden,
    }
}

/// The program that owns the dialogue box canvas, once the cascade is applied.
pub fn artwork_shader(ui: Stage, skin: &PreparedSkin, source: Source) -> Option<String> {
    let patch = dialogue_decor_patch(ui, skin, source, DecorLayer::Above);
    let shader = patch.nana_ops.iter().rev().find_map(|op| match op {
        nanatype_style::NanaStyleOp::Shader(shader)
            if matches!(shader.source, nanatype_style::StyleSource::None)
                || shader.target == nanatype_style::ShaderTarget::Artwork =>
        {
            Some(shader)
        }
        _ => None,
    })?;
    skin.shader_id(&shader.source)
}

/// Whether an artwork program owns the dialogue box canvas.
fn has_shader_artwork(ui: Stage, skin: &PreparedSkin, source: Source) -> bool {
    artwork_shader(ui, skin, source).is_some()
}

/// Whether authored artwork stands behind the line: an artwork program, or a
/// plate whose frame does not inset the text.
fn has_dialogue_artwork(ui: Stage, skin: &PreparedSkin, source: Source) -> bool {
    has_shader_artwork(ui, skin, source)
        || box_css_patch(ui, skin, source)
            .nana_ops
            .iter()
            .rev()
            .find_map(|op| match op {
                nanatype_style::NanaStyleOp::Frame(frame) => {
                    Some(frame.resource.is_some() && !frame.layout_inset)
                }
                _ => None,
            })
            .unwrap_or(false)
}

fn dialogue_decor_patch(
    ui: Stage,
    skin: &PreparedSkin,
    source: Source,
    layer: DecorLayer,
) -> StylePatch {
    let size = css_canvas_size(ui, skin);
    let reduced = ui.chrome.reduced_motion.get_untracked();
    let states = dialogue_decor_states(dialogue_states(ui, skin, source, size), layer);
    resolve_host_part_style(skin, "nana-dialogue", "decor", states, size, reduced)
}

fn css_decor_specs(ui: Stage, ctx: &BoxCtx, layer: DecorLayer) -> Vec<DecorSpec> {
    let patch = dialogue_decor_patch(ui, &ctx.skin, ctx.source, layer);
    let mut specs = project_css_decor_specs(&patch, layer);
    let [width, height] = css_canvas_size(ui, &ctx.skin);
    nanatype_skin::resolve_decor_list(
        &mut specs,
        (width, height),
        ctx.skin.decor_scale,
        ctx.skin.dialogue.overflow.unwrapped(),
    );
    specs
}

/// One decoration, absolutely placed on its parent; `visible` hides it.
pub(crate) fn decor<F>(
    skin: &PreparedSkin,
    dec: &DecorSpec,
    visible: Option<F>,
    image_url: Option<String>,
    materials_enabled: bool,
) -> AnyView
where
    F: Fn() -> bool + Send + 'static,
{
    decor_on(skin, dec, visible, image_url, false, materials_enabled)
}

fn decor_on<F>(
    skin: &PreparedSkin,
    dec: &DecorSpec,
    visible: Option<F>,
    image_url: Option<String>,
    animate: bool,
    materials_enabled: bool,
) -> AnyView
where
    F: Fn() -> bool + Send + 'static,
{
    let is_image = image_url.is_some();
    let mut shape = Surface::decor_image_for(skin, dec, image_url, materials_enabled);
    let placement = place(dec.anchor, dec.offset, dec.size);
    let [width, height] = dec.size.map(len);
    let inset = dec.inset;
    // An image layer drawn as a box background does not take its own node's
    // opacity, so a faded image is drawn inside a wrapper that carries it.
    let group_opacity = is_image.then(|| shape.opacity.take()).flatten();
    let group_image = group_opacity.map(|_| {
        widget(shape.stack(Stack::row(0.0)).with_layout(|l| {
            l.width = Some(LengthSpec::Fill);
            l.height = Some(LengthSpec::Fill);
        }))
        .into_any()
    });
    let outer = match group_opacity {
        Some(_) => Surface::default(),
        None => shape,
    };
    let mut el = widget(
        outer
            .stack(
                Stack::row(0.0)
                    .align(AlignSpec::Center)
                    .justify(JustifySpec::Center),
            )
            .with_layout(move |l| {
                place_decor_layout(l, inset, placement, width, height);
                if group_opacity.is_some() {
                    l.opacity = group_opacity;
                }
            }),
    );
    if let Some(visible) = visible {
        el = el.visible(visible);
    }
    if animate && let Some(motion) = dec.motion {
        let node = nana_ui::runtime::view::node_ref();
        let rotate = dec.rotate;
        let opacity = dec.opacity;
        super::super::motion::periodic(node, motion.period_s.max(0.5), move |t| {
            let (dy, alpha) = decor_motion(&motion, t, false);
            (affine(0.0, dy, rotate, 1.0), opacity * alpha)
        });
        el = el.node_ref(node);
    }
    if let Some(image) = group_image {
        return el.children(image).into_any();
    }
    if dec.text.is_empty() {
        return el.into_any();
    }
    let font = skin.fonts.role(dec.font);
    let mut st = NodeStyle::default();
    {
        let l = Arc::make_mut(&mut st.layout);
        l.font_size = Some(dec.text_size);
        l.font_weight = Some(font.weight);
        l.text_ext.font_family = font.families.first().cloned();
        l.paint_colors.color = Some(nana_ui_core::PaintColor::srgb(
            c(skin.color(dec.text_color)),
        ));
        l.white_space = nana_ui_core::WhiteSpaceSpec::Nowrap;
        l.line_height = Some(nana_ui_core::LineHeightSpec::Absolute(dec.text_size * 1.2));
    }
    el.children(widget(Text::new(dec.text.clone()).decorative().style(st)))
        .into_any()
}

/// Non-shader decorations for `layer`. Shader-bearing decor items (both above
/// and below) are rendered exclusively by [`shader_art`].
fn decor_views(ui: Stage, ctx: &BoxCtx, layer: DecorLayer) -> Vec<AnyView> {
    let mut views = Vec::new();
    let decor_patch = dialogue_decor_patch(ui, &ctx.skin, ctx.source, layer);
    for decor in project_css_decor_specs(&decor_patch, layer) {
        if decor.layer != layer || !decor_shown(&ctx.skin, &decor) {
            continue;
        }
        if decor.shader.is_none() {
            views.push(decor_view(ui, ctx, &decor));
        }
    }
    if layer == DecorLayer::Above
        && decor_patch
            .nana_ops
            .iter()
            .any(|op| matches!(op, nanatype_style::NanaStyleOp::Shader(_)))
    {
        let mut shader_surface = Surface::default();
        let urls = ui.display.asset_urls.get_untracked();
        apply_surface_style(
            &ctx.skin,
            &decor_patch,
            &mut shader_surface,
            &urls,
            host_motion_suppressed(ui),
        );
        shader_surface
            .shader_effects
            .retain(|effect| effect.target != nanatype_pkg::ShaderTarget::Artwork);
        if !shader_surface.shader_effects.is_empty() {
            views.extend(super::super::shader_effects::surface_layers(
                ui,
                ctx.source,
                &ctx.skin,
                &shader_surface,
            ));
        }
    }
    views
}

/// The tail's shadow triangles (drawn under the box) and its border and
/// fill triangles (drawn over the box border, so the tail opens into it).
fn tail(
    skin: &Skin,
    resolved: &ResolvedDialogue,
    surface: &Surface,
    patch: &StylePatch,
) -> (Vec<AnyView>, Vec<AnyView>) {
    let d = &resolved.dialogue;
    let Some(t) = &d.tail else {
        return (Vec::new(), Vec::new());
    };
    let b = &d.box_;
    if surface.integrates_tail() {
        return (Vec::new(), Vec::new());
    }
    let edge = t.side;
    if patch.hidden() {
        return (Vec::new(), Vec::new());
    }
    let border = patch
        .border_widths(b.border_widths())
        .unwrap_or_else(|| b.border_widths())[edge.index()];
    let g = tail_geometry(t, border);
    let fill = patch
        .flat_fill()
        .map_or_else(|| skin.color(t.color.unwrap_or(ThemeColor::Surface)), rgba8);
    let border_color = patch.border_color().map_or(b.border_color, rgba8);
    let opacity = patch.layout.opacity;
    let along = t.at * 100.0;
    let [x, y, w, h] = g.rect;
    let node = move |dx: f32, dy: f32, shape: Surface| -> AnyView {
        let mut shape = shape;
        if let Some(opacity) = opacity {
            shape.opacity = Some(opacity);
        }
        widget(
            shape
                .stack(
                    Stack::row(0.0)
                        .width(LengthSpec::Px(w))
                        .height(LengthSpec::Px(h)),
                )
                .with_layout(move |l| {
                    overlay(l);
                    let (left, top) = match edge {
                        Edge::Bottom => (calc(along, x + dx), calc(100.0, y + dy)),
                        Edge::Top => (calc(along, x + dx), LengthSpec::Px(y + dy)),
                        Edge::Right => (calc(100.0, x + dx), calc(along, y + dy)),
                        Edge::Left => (LengthSpec::Px(x + dx), calc(along, y + dy)),
                    };
                    l.offset_left = Some(left);
                    l.offset_top = Some(top);
                }),
        )
        .into_any()
    };
    let mut below = Vec::new();
    if t.shadow {
        for s in &b.shape.shadows {
            if s.blur == 0.0 && s.spread == 0.0 && !s.inset {
                let color = c(skin.color(s.color));
                below.push(node(s.dx, s.dy, Surface::tail_part(color, &g.outer)));
            }
        }
    }
    let mut above = Vec::new();
    if border > 0.0 {
        above.push(node(
            0.0,
            0.0,
            Surface::tail_part(c(border_color), &g.outer),
        ));
    }
    above.push(node(0.0, 0.0, Surface::tail_part(c(fill), &g.inner)));
    (below, above)
}

fn continue_indicator(ui: Stage, ctx: &BoxCtx, d: &Dialogue) -> impl IntoView + use<> {
    let ctx = ctx.clone();
    let d = d.clone();
    let source = ctx.source;
    let shown = d.continue_.image.is_some() || !d.continue_.glyph.is_empty();
    dynamic(
        move || {
            let view = ui.display.display.get();
            shown
                && source == Source::Display
                && !view.empty
                && view.continue_indicator
                && !ui.chrome.reduced_motion.get()
        },
        move |animate| continue_indicator_on(ui, &ctx, &d, *animate).into_any(),
    )
    .css(nana_ui::runtime::view::css! { position: absolute; inset: 0; pointer-events: none; overflow: visible; })
}

fn continue_indicator_on(
    ui: Stage,
    ctx: &BoxCtx,
    d: &Dialogue,
    animate: bool,
) -> impl IntoView + use<> {
    let source = ctx.source;
    let cs = d.continue_.clone();
    let image = cs.image.as_ref().and_then(|i| ctx.url(i));
    let hidden = image.is_none() && cs.glyph.is_empty();
    let skin = ctx.skin.clone();
    let materials_enabled = super::super::materials::enabled(ui);
    let frames = cs.frames.max(1);
    let fps = cs.fps;
    let (continue_patch, mark_patch) = {
        let size = css_canvas_size(ui, &skin);
        let reduced = ui.chrome.reduced_motion.get_untracked();
        let states = continue_states(dialogue_states(ui, &skin, source, size), &cs);
        (
            resolve_host_part_style(
                &skin,
                "nana-dialogue",
                "continue",
                states.clone(),
                size,
                reduced,
            ),
            resolve_host_part_style(
                &skin,
                "nana-dialogue",
                "continue-mark",
                states,
                size,
                reduced,
            ),
        )
    };
    let visible = css_part_visible(&continue_patch, true);
    let anchor = css_part_anchor(&continue_patch, cs.anchor);
    let child: AnyView = match image {
        Some(u) => {
            let [iw, ih] = cs.image_size.unwrap_or([cs.size * 1.4; 2]);
            let sheet: Vec<BackgroundImage> = (0..frames).map(|i| sprite(&u, frames, i)).collect();
            let first = sheet[0].clone();
            let mut el = widget(
                Stack::row(0.0)
                    .width(LengthSpec::Px(iw))
                    .height(LengthSpec::Px(ih))
                    .with_layout(move |l| l.paint.background_layers = vec![first]),
            );
            if frames > 1 && animate {
                let shown = AtomicU32::new(0);
                el = el.bind(move |s: &mut Stack| {
                    let f = sprite_frame(frames, fps, ui.display.now.get() as f32 / 1000.0);
                    if shown.swap(f, Ordering::Relaxed) != f {
                        let image = sheet[f as usize].clone();
                        restyle(s, |l| l.paint.background_layers = vec![image]);
                    }
                });
            }
            el.key("dialogue-continue-image").into_any()
        }
        None => {
            let mut st = NodeStyle::default();
            {
                let l = Arc::make_mut(&mut st.layout);
                l.font_size = Some(cs.size);
                l.paint_colors.color = Some(nana_ui_core::PaintColor::srgb(c(cs.color)));
                l.white_space = nana_ui_core::WhiteSpaceSpec::Nowrap;
            }
            apply_node_text_style_with_materials(&skin, &mark_patch, &mut st, materials_enabled);
            widget(Text::new(cs.glyph.clone()).decorative().style(st))
                .key("dialogue-continue-glyph")
                .into_any()
        }
    };
    let base_transform = match css_part_transform_2d(&continue_patch) {
        Some(Some(transform)) => transform,
        Some(None) => affine(0.0, 0.0, 0.0, 1.0),
        None => affine(cs.offset[0], cs.offset[1], 0.0, 1.0),
    };
    let (mut motion, mut bob, mut period) = (cs.motion, cs.bob_px, cs.period_s);
    let mut css_motion = false;
    for op in continue_patch.nana_ops.iter().chain(&mark_patch.nana_ops) {
        let nanatype_style::NanaStyleOp::Motion(motion_style) = op else {
            continue;
        };
        if let Some(preset) = motion_style.preset.as_deref() {
            css_motion = true;
            motion = match preset {
                "none" => ContinueMotion::None,
                "bob" | "float" => ContinueMotion::Bob,
                "blink" => ContinueMotion::Blink,
                "pulse" | "breathe" => ContinueMotion::Pulse,
                _ => motion,
            };
        }
        if let Some(duration_ms) = motion_style.duration_ms {
            period = (duration_ms / 1000.0).max(0.1);
        }
    }
    if css_motion && motion == ContinueMotion::Bob && bob <= 0.0 {
        bob = 4.0;
    }
    let mut mark =
        widget(Stack::row(0.0).with_layout(move |l| l.transforms.transform = Some(base_transform)));
    if animate && motion != ContinueMotion::None {
        let node = nana_ui::runtime::view::node_ref();
        super::super::motion::periodic(node, period, move |t| {
            let (dy, opacity, scale) = continue_motion(motion, bob, period, t as f32);
            (base_transform.then(affine(0.0, dy, 0.0, scale)), opacity)
        });
        mark = mark.node_ref(node);
    }
    let mark_content = if continue_patch.is_empty() {
        mark.children(child).into_any()
    } else {
        let mut surface = Surface::default();
        apply_surface_style_with(
            &skin,
            materials_enabled,
            &continue_patch,
            &mut surface,
            &ctx.urls,
            host_motion_suppressed(ui),
        );
        let layout_patch = continue_patch.clone();
        let layout_urls = ctx.urls.clone();
        let shaders = super::super::shader_effects::surface_layers(ui, ctx.source, &skin, &surface);
        surface::render_surface_with_layers(
            Some(&surface),
            Stack::row(0.0),
            move |l| {
                apply_style_ops_without_transform(&layout_patch, l);
                rewrite_layout_asset_urls(l, &layout_urls);
            },
            None,
            SurfaceLayers {
                below_shaders: shaders,
                content: vec![mark.children(child).into_any()],
                ..SurfaceLayers::default()
            },
        )
    };
    widget(anchor_layer(anchor, 3))
        .key("dialogue-continue")
        .visible(move || {
            visible
                && !hidden
                && match source {
                    Source::Display => {
                        let v = drawn(ui.display);
                        v.continue_indicator && !v.empty
                    }
                    Source::Preview => true,
                }
                && !super::super::shader_effects::owns_continue(ui, source, &skin)
        })
        .children(mark_content)
}

/// Frame `i` of a horizontal sprite sheet of `frames` frames.
fn sprite(url: &str, frames: u32, i: u32) -> BackgroundImage {
    if frames <= 1 {
        return BackgroundImage::url_with_fit(url.to_owned(), BackgroundImageFit::Contain);
    }
    BackgroundImage::Url {
        url: url.to_owned(),
        fit: BackgroundImageFit::Length,
        size_width: Some(LengthSpec::Percent(frames as f32 * 100.0)),
        size_height: Some(LengthSpec::Percent(100.0)),
        position: BackgroundPosition {
            x: LengthSpec::Percent(i as f32 / (frames - 1) as f32 * 100.0),
            y: LengthSpec::Percent(0.0),
        },
        repeat: BackgroundRepeat::NoRepeat,
        sampling: nana_ui_core::ImageSampling::Resample,
    }
}

#[cfg(test)]
mod state_tests {
    use super::*;

    #[test]
    fn parts_carry_the_states_of_the_layout_they_stand_in() {
        let registry = nanatype_skin::SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
        let mut skin = (*registry.load("nanatype.halo").unwrap().skin).clone();
        skin.dialogue.overflow = nanatype_model::Overflow::Scroll;
        skin.dialogue.tail = Some(nanatype_skin::TailSpec {
            side: Edge::Left,
            ..Default::default()
        });
        skin.dialogue.nameplate.typography = Some(NameplateTypographySpec {
            speaker_color_on_initial: true,
            ..Default::default()
        });
        let skin = Arc::new(skin);
        let ui = Stage::new(
            Arc::new(nanatype_settings::Settings::default()),
            skin.clone(),
            crate::i18n::Locale::ZhCn,
        );
        let size = [600.0, 200.0];
        let state = |states: &BTreeMap<String, String>, name: &str| states.get(name).cloned();
        let tail = tail_states(ui, &skin, Source::Display, size, &skin.dialogue);
        assert_eq!(state(&tail, "edge").as_deref(), Some("left"));
        assert_eq!(state(&tail, "name-side"), None);
        let name = nameplate_text_states(BTreeMap::new(), &skin.dialogue.nameplate);
        assert_eq!(state(&name, "speaker-color").as_deref(), Some("true"));
        for (vertical, flow, side) in [(false, "row", None), (true, "column", Some("right"))] {
            ui.chrome
                .settings
                .update(|s| Arc::make_mut(s).overlays.display.vertical_text = vertical);
            let reply = reply_states(ui, &skin, Source::Display, size);
            assert_eq!(state(&reply, "flow").as_deref(), Some(flow));
            assert_eq!(state(&reply, "name-side").as_deref(), side);
        }
        // No rule of this skin looks at the line, so nothing tracks it.
        assert_eq!(
            line_states(ui, &skin, Source::Display),
            LineStates::default()
        );
    }

    #[test]
    fn the_budget_counts_in_the_container_the_root_declares() {
        let skin = Arc::new(crate::ui::test_skin::skin(
            "",
            "nana-dialogue[part=\"root\"] { container: stage / size; }",
            &[],
        ));
        let ui = Stage::new(
            Arc::new(nanatype_settings::Settings::default()),
            skin.clone(),
            crate::i18n::Locale::ZhCn,
        );
        ui.display.size.set([500.0, 200.0]);
        let ctx = BoxCtx {
            skin: skin.clone(),
            urls: Arc::default(),
            source: Source::Display,
            preview_name: String::new(),
        };
        let contract = skin
            .part_registry
            .contract_id_by_tag("nana-dialogue")
            .unwrap();
        let key = dialogue_budget_key(ui, &ctx, contract.clone());
        let container = key.env.container.expect("the root is a container");
        assert_eq!(container.name.as_deref(), Some("stage"));
        assert_eq!([container.width, container.height], [500.0, 200.0]);
        let checked = skin.part_registry.validate_tree(&key.tree);
        assert!(checked.is_ok(), "{checked:?}");
    }

    #[test]
    fn name_scale_grows_the_stylesheet_plate() {
        let registry = nanatype_skin::SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
        let base = registry.load("nanatype.sakura").unwrap().skin;
        let (large, _) = nanatype_skin::lower_skin(
            &base,
            &nanatype_skin::SkinLoweringOptions {
                name_scale: Some(1.5),
                ..Default::default()
            },
            env!("CARGO_PKG_VERSION"),
        );
        let size = |skin: &PreparedSkin| {
            let states = host_part_states([900.0, 220.0], false, [("single-line", "false")]);
            let patch = resolve_host_part_style(
                skin,
                "nana-dialogue",
                "nameplate-text",
                states,
                [900.0, 220.0],
                false,
            );
            patch.layout.font_size.expect("sakura sizes its name")
        };
        assert!((size(&large) - size(&base) * 1.5).abs() < 0.01);
    }
}
