//! Declarative `<DisplayTrack>` and `<RichTextReveal>` host renderer:
//! box surface, tail, ornaments, nameplate, portrait, reply quote,
//! continue indicator, scroll/overflow text port, and shader layers.
//!
//! Uses [`crate::skin_theme::resolve_dialogue`] (built on `Skin::resolve_dialogue`)
//! so responsive layouts never clone the full `Skin`.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use nana_ui::runtime::view::{
    AnyView, Computed, IntoView, computed, dynamic, watch_effect, widget,
};
use nana_ui::runtime::{NodeStyle, RichTextView, SizeChanged, Stack, Text};
use nana_ui_core::{
    AlignSpec, BackgroundImage, BackgroundImageFit, BackgroundPosition, BackgroundRepeat,
    JustifySpec, LayoutStyle, LengthSpec, OverflowSpec, PointerEventsSpec, PositionSpec,
    RichSpanStyle, RichText,
};
use nanatype_core::{DisplayView, Reveal};
use nanatype_model::{Document, Entrance, EntranceKind, Overflow, Rgba8};
use nanatype_skin::{
    ContinueMotion, Dialogue, NameplateSpec, NameplateTypographySpec, PreparedSkin,
    ResolvedDialogue, Side, Skin, anchor_frac, continue_motion, decor_motion, place, sprite_frame,
    tail_geometry,
};
use nanatype_template::{Anchor, DecorLayer, DecorSpec, DecorWhen, Edge, Edges, ThemeColor};
use unicode_segmentation::UnicodeSegmentation;

use super::super::dialogue::text_node::{Base, Timing, document_on, skin_mask};
use super::super::dialogue::track::{
    box_presence, drawn, drawn_for, drawn_untracked_for, fresh_preview_line,
};
use super::super::overflow;
use super::super::surface::{
    self, Surface, SurfaceLayers, affine, calc, len, render_surface_with_layers_by, surface_stack,
};
use super::super::{ChromeStage, DisplayStage, I18N, PreviewStage, SceneStage, Stage, c, restyle};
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

    fn box_surface_for(&self, resolved: &ResolvedDialogue, materials_enabled: bool) -> Surface {
        let frame = resolved.dialogue.box_.frame.as_ref();
        Surface::dialogue_box_for(
            &self.skin,
            &resolved.dialogue,
            frame.and_then(|f| self.url(&f.image)),
            materials_enabled,
        )
    }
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

fn resolve_ctx_dialogue(
    display: DisplayStage,
    scene: SceneStage,
    chrome: ChromeStage,
    ctx: &BoxCtx,
) -> ResolvedDialogue {
    let [w, h] = display.canvas_size(scene, chrome, &ctx.skin);
    let (mut resolved, left) = chrome.settings.with(|s| {
        (
            crate::skin_theme::resolve_dialogue(
                &ctx.skin,
                (w, h),
                &crate::skin_theme::overrides_for(s, &ctx.skin.meta.id),
            ),
            display.overlay.with(|id| id.name_on_left(s, &ctx.skin)),
        )
    });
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
    single_line: bool,
    overscan: f32,
    material_padding: bool,
}

impl DialogueScope {
    fn new(ui: Stage, ctx: BoxCtx) -> Self {
        let display = ui.display;
        let chrome = ui.chrome;
        let scene = ui.scene;
        let resolved_ctx = ctx.clone();
        let resolved =
            computed(move || Arc::new(resolve_ctx_dialogue(display, scene, chrome, &resolved_ctx)));
        Self {
            ui,
            display,
            chrome,
            scene,
            single_line: ctx.skin.dialogue.overflow.unwrapped(),
            overscan: ctx.skin.dialogue.overscan,
            material_padding: ctx.skin.dialogue.box_.shape.material.is_some(),
            ctx,
            resolved,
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

fn single_line_bounds(
    [cw, ch]: [f32; 2],
    overscan: f32,
    d: &Dialogue,
    material_padding: bool,
) -> SingleLineBounds {
    let [mt, mr, mb, ml] = d.box_.margin.to_trbl();
    let outer_pad_t = (overscan + mt).min(ch * 0.20);
    let outer_pad_r = (overscan + mr).min(cw * 0.20);
    let outer_pad_b = (overscan + mb).min(ch * 0.20);
    let outer_pad_l = (overscan + ml).min(cw * 0.20);
    let avail_w = (cw - outer_pad_l - outer_pad_r).max(1.0);
    let avail_h = (ch - outer_pad_t - outer_pad_b).max(1.0);
    let max_frame_w = (avail_w * d.box_.width_fraction).max(1.0);
    let right_cap = if material_padding { 0.18 } else { 0.25 };
    let pad = [
        d.padding.left.min(cw * 0.25),
        d.padding.top.min(ch * 0.20),
        d.padding.right.min(cw * right_cap),
        d.padding.bottom.min(ch * 0.20),
    ];
    SingleLineBounds {
        avail_h,
        max_frame_w,
        pad,
        port_max_w: (max_frame_w - pad[0] - pad[2]).max(1.0),
        port_max_h: (avail_h - pad[1] - pad[3]).max(1.0),
    }
}

/// The frame and what it holds:
///
/// ```text
/// outer (overscan + margin)
///  └ frame (the box's border box; fade and shake move all of it)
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
    let overscan = scope.overscan;
    let material_padding = scope.material_padding;
    let resolved = scope.resolved;

    let outer_layout = move |l: &mut LayoutStyle| {
        let margin = resolved.with(|r| r.dialogue.box_.margin.to_trbl());
        let [top, right, bottom, left] = margin.map(|m| LengthSpec::Px(overscan + m));
        l.min_width = Some(LengthSpec::Px(0.0));
        l.min_height = Some(LengthSpec::Px(0.0));
        let cap = |v| match v {
            LengthSpec::Px(px) => LengthSpec::min2(
                nana_ui_core::LengthAtom::Px(px),
                nana_ui_core::LengthAtom::Percent(20.0),
            ),
            v => v,
        };
        l.padding_left = Some(cap(left));
        l.padding_right = Some(cap(right));
        l.padding_top = Some(cap(top));
        l.padding_bottom = Some(cap(bottom));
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
                    let bounds = resolved.with(|r| {
                        single_line_bounds(
                            display.canvas_size(scene, chrome, &frame_skin),
                            overscan,
                            &r.dialogue,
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
        })
    };
    let mut frame = widget(Stack::fill_column(0.0).with_layout(&*frame_layout));
    frame = frame.bind(move |s: &mut Stack| restyle(s, &*frame_layout));
    if source == Source::Display {
        frame = frame.bind(move |s: &mut Stack| {
            // Entrance and exit, whole-box fade and screen shake.
            let view = drawn(display);
            let now = display.now.get();
            let reduced = chrome.reduced_motion.get();
            let (opacity, rise) = box_presence(display, &view, now, reduced);
            let (dx, dy) = match view.shake {
                Some(sh) if now < sh.at_ms + u64::from(sh.ms) && !reduced => {
                    let left = 1.0 - (now - sh.at_ms) as f32 / sh.ms.max(1) as f32;
                    let step = now / 16;
                    (
                        noise(1, step) * sh.amp * left,
                        noise(2, step) * sh.amp * left,
                    )
                }
                _ => (0.0, 0.0),
            };
            let dy = dy + rise;
            restyle(s, |l| {
                l.opacity = Some(opacity);
                l.transforms.transform =
                    (dx != 0.0 || dy != 0.0).then_some(affine(dx, dy, 0.0, 1.0));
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
            move || {
                let view = drawn(display);
                box_presence(
                    display,
                    &view,
                    display.now.get(),
                    chrome.reduced_motion.get(),
                )
                .0
            },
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
    let overscan = scope.overscan;
    let material_padding = scope.material_padding;
    let resolved = scope.resolved;
    let box_ctx = scope.ctx.clone();

    let resolve_surface_and_bounds = move || {
        let materials_enabled = super::super::materials::enabled(ui);
        let surface = {
            let r = resolved.get();
            let surface = box_ctx.box_surface_for(&r, materials_enabled);
            if r.has_shader_artwork() {
                surface.artwork_shell()
            } else {
                surface
            }
        };
        let horizontal_single = single_line && !display.vertical_text(chrome);
        let bounds = horizontal_single.then(|| {
            resolved.with(|r| {
                single_line_bounds(
                    display.canvas_size(scene, chrome, &box_ctx.skin),
                    overscan,
                    &r.dialogue,
                    material_padding,
                )
            })
        });
        (surface, horizontal_single, bounds)
    };
    let apply_box_layout = |bounds: Option<SingleLineBounds>| {
        move |l: &mut LayoutStyle| {
            if let Some(bounds) = &bounds {
                l.width = Some(LengthSpec::Shrink);
                l.height = Some(LengthSpec::Shrink);
                l.max_width = Some(LengthSpec::Px(bounds.max_frame_w));
                l.max_height = Some(LengthSpec::Px(bounds.avail_h));
                l.flex_grow = Some(0.0);
            }
            l.min_width = Some(LengthSpec::Px(0.0));
            l.min_height = Some(LengthSpec::Px(0.0));
            l.position = PositionSpec::Relative;
            l.padding_left = Some(LengthSpec::Px(0.));
            l.padding_top = Some(LengthSpec::Px(0.));
            l.padding_right = Some(LengthSpec::Px(0.));
            l.padding_bottom = Some(LengthSpec::Px(0.));
        }
    };

    let (init_surface, init_horizontal_single, init_bounds) = resolve_surface_and_bounds();
    let base_stack = if init_horizontal_single {
        Stack::column(0.0)
    } else {
        Stack::fill_column(0.0)
    };
    let layers = SurfaceLayers {
        below_shaders: vec![
            dialogue_sweep(scope),
            dialogue_shaders(scope, DecorLayer::Above),
        ],
        content: vec![dialogue_content(scope, content_children)],
        extra_overlays: vec![shader_error_overlay(ui, &scope.ctx, resolved)],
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
    let overscan = scope.overscan;
    let material_padding = scope.material_padding;
    let resolved = scope.resolved;
    let text_skin = scope.ctx.skin.clone();
    widget(Stack::fill_column(0.))
        .bind(move |s: &mut Stack| {
            let vertical = chrome
                .settings
                .with(|s| display.overlay.with(|id| id.vertical_text(s, &text_skin)));
            let horizontal_single = single_line && !vertical;
            let (padding, bounds) = resolved.with(|r| {
                (
                    r.dialogue.padding.to_ltrb(),
                    horizontal_single.then(|| {
                        single_line_bounds(
                            display.canvas_size(scene, chrome, &text_skin),
                            overscan,
                            &r.dialogue,
                            material_padding,
                        )
                    }),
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
        NameplatePlacement::Anchored => {
            input_skin_layer(scope.ui, &scope.ctx, scope.resolved, nameplate)
        }
        NameplatePlacement::ColumnStart => {
            column_nameplate(scope.ui, &scope.ctx, scope.resolved, false)
        }
        NameplatePlacement::ColumnEnd => {
            column_nameplate(scope.ui, &scope.ctx, scope.resolved, true)
        }
    }
}

fn dialogue_portrait(scope: &DialogueScope) -> AnyView {
    input_skin_layer(scope.ui, &scope.ctx, scope.resolved, |ui, ctx, r| {
        portrait(ui, ctx, &r.dialogue).into_any()
    })
}

/// The skin's still ornaments on `layer`.
fn dialogue_decor(scope: &DialogueScope, layer: DecorLayer) -> AnyView {
    input_skin_layer(
        scope.ui,
        &scope.ctx,
        scope.resolved,
        match layer {
            DecorLayer::Below => |ui, ctx, r| decor_views(ui, ctx, r, DecorLayer::Below).into_any(),
            DecorLayer::Above => |ui, ctx, r| decor_views(ui, ctx, r, DecorLayer::Above).into_any(),
        },
    )
}

/// The tail: its shadow below the box, itself above.
fn dialogue_tail(scope: &DialogueScope, layer: DecorLayer) -> AnyView {
    fn build(ui: Stage, ctx: &BoxCtx, r: &ResolvedDialogue, layer: DecorLayer) -> AnyView {
        let surface = ctx.box_surface_for(r, super::super::materials::enabled(ui));
        let (below, above) = tail(&ctx.skin, r, &surface);
        match layer {
            DecorLayer::Below => below.into_any(),
            DecorLayer::Above => above.into_any(),
        }
    }
    input_skin_layer(
        scope.ui,
        &scope.ctx,
        scope.resolved,
        match layer {
            DecorLayer::Below => |ui, ctx, r| build(ui, ctx, r, DecorLayer::Below),
            DecorLayer::Above => |ui, ctx, r| build(ui, ctx, r, DecorLayer::Above),
        },
    )
}

/// The skin's GPU programs on `layer`, with the ornaments they paint.
fn dialogue_shaders(scope: &DialogueScope, layer: DecorLayer) -> AnyView {
    responsive_shaders(scope.ui, &scope.ctx, scope.resolved, layer)
}

fn dialogue_continue(scope: &DialogueScope) -> AnyView {
    input_skin_layer(scope.ui, &scope.ctx, scope.resolved, |ui, ctx, r| {
        continue_indicator(ui, ctx, &r.dialogue).into_any()
    })
}

fn dialogue_sweep(scope: &DialogueScope) -> AnyView {
    input_skin_layer(scope.ui, &scope.ctx, scope.resolved, sweep_layer)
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
fn shader_error_overlay(
    ui: Stage,
    ctx: &BoxCtx,
    resolved: Computed<Arc<ResolvedDialogue>>,
) -> AnyView {
    let ctx = ctx.clone();
    dynamic(
        move || {
            let err = {
                let r = resolved.get();
                super::super::shader_effects::artwork_error(ui, &ctx.skin, &r)
            };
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
fn shader_layers(
    ui: Stage,
    ctx: &BoxCtx,
    resolved: &ResolvedDialogue,
    surface: &Surface,
    layer: DecorLayer,
) -> Vec<AnyView> {
    let mut layers = Vec::new();
    let d = &resolved.dialogue;
    let materials_enabled = super::super::materials::enabled(ui);
    for effect in d
        .shader_effects
        .iter()
        .filter(|_| layer == DecorLayer::Above)
    {
        if let Some(v) = super::super::shader_effects::view(
            ui,
            ctx.source,
            &ctx.skin,
            &effect.shader,
            surface.clone(),
            effect.target,
        ) {
            layers.push(v);
        }
    }
    for dec in &d.decor {
        if dec.layer != layer {
            continue;
        }
        let Some(id) = &dec.shader else {
            continue;
        };
        if !decor_shown(&ctx.skin, dec) {
            continue;
        }
        let shape = Surface::decor_image_for(
            &ctx.skin,
            dec,
            dec.image.as_ref().and_then(|p| ctx.url(p)),
            materials_enabled,
        );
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

fn responsive_shaders(
    ui: Stage,
    ctx: &BoxCtx,
    resolved: Computed<Arc<ResolvedDialogue>>,
    layer: DecorLayer,
) -> AnyView {
    let ctx = ctx.clone();
    dynamic(
        move || ui.display.size.get(),
        move |_| shader_art(ui, &ctx, &nana_ui::runtime::view::untrack(|| resolved.get()), layer),
    )
    .css(nana_ui::runtime::view::css! { position: absolute; inset: 0; pointer-events: none; overflow: visible; })
    .into_any()
}

/// The skin's GPU programs on one layer, with the ornaments they paint.
fn shader_art(ui: Stage, ctx: &BoxCtx, resolved: &ResolvedDialogue, layer: DecorLayer) -> AnyView {
    let materials_enabled = super::super::materials::enabled(ui);
    let surface = ctx.box_surface_for(resolved, materials_enabled);
    let layers = shader_layers(ui, ctx, resolved, &surface, layer);
    let art: Vec<_> = resolved
        .dialogue
        .decor
        .iter()
        .filter(|d| d.layer == layer && d.shader.is_some() && decor_shown(&ctx.skin, d))
        .map(|d| decor_view(ui, ctx, d))
        .collect();
    (art, layers).into_any()
}

/// A skin layer rebuilt from the resolved layout when the window's size or
/// writing direction changes.
fn input_skin_layer(
    ui: Stage,
    ctx: &BoxCtx,
    resolved: Computed<Arc<ResolvedDialogue>>,
    build: fn(Stage, &BoxCtx, &ResolvedDialogue) -> AnyView,
) -> AnyView {
    let ctx = ctx.clone();
    let skin = ctx.skin.clone();
    let key = move || {
        let sides = ui.chrome.settings.with(|s| {
            ui.display
                .overlay
                .with(|id| (id.vertical_text(s, &skin), id.name_on_left(s, &skin)))
        });
        (ui.display.size.get(), sides)
    };
    dynamic(key, move |_| build(ui, &ctx, &nana_ui::runtime::view::untrack(|| resolved.get())))
        .css(nana_ui::runtime::view::css! { position: absolute; inset: 0; pointer-events: none; overflow: visible; })
        .into_any()
}

fn sweep_layer(ui: Stage, ctx: &BoxCtx, resolved: &ResolvedDialogue) -> AnyView {
    let source = ctx.source;
    let materials_enabled = super::super::materials::enabled(ui);
    let sweep = super::super::effects::sweep::effective(&resolved.dialogue.sweep).then(|| {
        let surface = ctx.box_surface_for(resolved, materials_enabled);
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
        move || drawn(display).revision,
        move |_| {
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
                        skin.has_dialogue_artwork(),
                    ),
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
    let overscan = skin.dialogue.overscan;
    let material_padding = skin.dialogue.box_.shape.material.is_some();
    let port_stack = move || {
        if single_line && !vertical_text(ui) {
            let bounds = resolved.with(|r| {
                single_line_bounds(
                    canvas_size(ui, &port_skin),
                    overscan,
                    &r.dialogue,
                    material_padding,
                )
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

/// The typewriter's text, rebuilt when the display view changes.
fn line_text(ui: Stage, source: Source) -> impl IntoView {
    dynamic(
        move || drawn_for(ui, source).revision,
        move |_| {
            let skin = ui.display.skin.get_untracked();
            let reduced = ui.chrome.reduced_motion.get_untracked();
            let view = drawn_untracked_for(ui, source);
            if view.empty {
                return widget(Stack::column(0.0)).into_any();
            }
            let mut base = Base::dialogue(&skin, view.entrance, reduced);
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
            let follow =
                (skin.dialogue.overflow != Overflow::Clip).then(|| overflow::PageKey::of(&view));
            document_on(ui, &doc, &base, Timing::Reveal(reveal), follow, source)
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
    let spec = move |skin: &PreparedSkin| {
        let (vertical, on_left) = ui.chrome.settings.with(|s| {
            ui.display
                .overlay
                .with(|id| (id.vertical_text(s, skin), id.name_on_left(s, skin)))
        });
        let r = resolved.get();
        let p = &r.dialogue.nameplate;
        let shown = on_left == left && plate_in_column(p, vertical, on_left) && p.visible;
        (r, shown)
    };
    let key = if left {
        "dialogue-nameplate-column-left"
    } else {
        "dialogue-nameplate-column"
    };
    let label = nameplate_label_view(
        label_ctx.skin.clone(),
        label_ctx.skin.dialogue.nameplate.typography.clone(),
        NodeStyle::default(),
        name,
        color,
        move |col_skin| {
            let (r, shown) = spec(col_skin);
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
                (st, p)
            })
        },
    );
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
                let plate = Surface::nameplate_for(
                    &ctx.skin,
                    p,
                    p.frame.as_ref().and_then(|f| ctx.url(&f.image)),
                    materials_enabled,
                );
                let [along, across] = p.padding;
                let gap = (p.size * 0.5).round().max(6.0);
                let rotate = p.rotate;
                *s = surface_stack(
                    Some(&plate),
                    Stack::column(0.0).padding_xy(across, along),
                    move |l| {
                        l.display = Some(if shown {
                            nana_ui_core::DisplaySpec::Flex
                        } else {
                            nana_ui_core::DisplaySpec::None
                        });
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
    let artwork_clearance = if resolved.has_dialogue_artwork() || d.responsive.is_some() {
        d.padding.right
    } else {
        0.
    };
    let right_clearance = if p.anchor == Anchor::TopLeft {
        d.decor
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
    let materials_enabled = super::super::materials::enabled(ui);
    let plate = Surface::nameplate_for(
        skin,
        p,
        p.frame.as_ref().and_then(|f| ctx.url(&f.image)),
        materials_enabled,
    );
    let mut st = plate_label_style(ui, skin, d);
    {
        let l = Arc::make_mut(&mut st.layout);
        l.min_width = Some(LengthSpec::Px(0.0));
        l.max_width = Some(LengthSpec::Percent(100.0));
        l.flex_shrink = Some(1.0);
        l.text_overflow_ellipsis = true;
    }
    let visible = p.visible;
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
    let anchor = p.anchor;
    let pad = p.padding;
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
    let plate_view = surface::render_surface_with_layers(
        Some(&plate),
        Stack::row(0.0).padding_xy(pad[0], pad[1]),
        move |l| {
            l.transforms.transform = Some(affine(ox, oy, rotate, 1.0));
            let inward = if anchor_frac(anchor)[0] >= 1.0 {
                -ox
            } else {
                ox
            };
            l.min_width = Some(LengthSpec::Px(0.0));
            l.max_width = Some(calc(100.0, -inward.max(0.0) - right_clearance));
        },
        Some("dialogue-nameplate".into()),
        SurfaceLayers::with_content(vec![label]),
    );
    widget(anchor_layer(anchor, 3))
        .visible(move || visible && named())
        .children(plate_view)
        .into_any()
}

fn portrait(ui: Stage, ctx: &BoxCtx, d: &Dialogue) -> impl IntoView + use<> {
    let p = d.portrait.clone();
    let p_visible = p.visible;
    let source = ctx.source;
    let [w, h] = p.size;
    widget(
        Stack::row(0.0)
            .width(LengthSpec::Px(w))
            .height(LengthSpec::Px(h))
            .with_layout(move |l| {
                overlay(l);
                l.offset_bottom = Some(LengthSpec::Px(p.offset[1]));
                match p.side {
                    Side::Left => l.offset_left = Some(LengthSpec::Px(-w * 0.5 + p.offset[0])),
                    Side::Right => l.offset_right = Some(LengthSpec::Px(-w * 0.5 - p.offset[0])),
                }
                l.border_radius = Some(p.radius);
            }),
    )
    .key("dialogue-portrait")
    .visible(move || {
        p_visible
            && source != Source::Preview
            && ui.display.overlay.with(|id| *id != OverlayId::Lyrics)
            && ui
                .display
                .skin
                .with(|s| !s.dialogue.overflow.unwrapped() && s.dialogue.portrait.visible)
            && !(source == Source::Display && drawn(ui.display).empty)
    })
    .bind(move |s: &mut Stack| {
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
        restyle(s, |l| {
            l.paint.background_layers = url
                .map(|u| BackgroundImage::url_with_fit(u, BackgroundImageFit::Contain))
                .into_iter()
                .collect();
        });
    })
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
fn decor_shown(skin: &PreparedSkin, dec: &DecorSpec) -> bool {
    match dec.when {
        DecorWhen::Always | DecorWhen::Display => true,
        DecorWhen::Speaker => !skin.speaker_decor_hidden,
    }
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
fn decor_views(
    ui: Stage,
    ctx: &BoxCtx,
    resolved: &ResolvedDialogue,
    layer: DecorLayer,
) -> Vec<AnyView> {
    resolved
        .dialogue
        .decor
        .iter()
        .filter(|d| d.layer == layer && d.shader.is_none() && decor_shown(&ctx.skin, d))
        .map(|d| decor_view(ui, ctx, d))
        .collect()
}

/// The tail's shadow triangles (drawn under the box) and its border and
/// fill triangles (drawn over the box border, so the tail opens into it).
fn tail(
    skin: &Skin,
    resolved: &ResolvedDialogue,
    surface: &Surface,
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
    let border = if resolved.has_dialogue_artwork() {
        b.shape.border_widths(b.border_width)[edge.index()]
    } else {
        b.border_widths()[edge.index()]
    };
    let g = tail_geometry(t, border);
    let fill = c(skin.color(t.color.unwrap_or(ThemeColor::Surface)));
    let along = t.at * 100.0;
    let [x, y, w, h] = g.rect;
    let node = move |dx: f32, dy: f32, shape: Surface| -> AnyView {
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
            Surface::tail_part(c(b.border_color), &g.outer),
        ));
    }
    above.push(node(0.0, 0.0, Surface::tail_part(fill, &g.inner)));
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
    let frames = cs.frames.max(1);
    let fps = cs.fps;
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
            widget(Text::new(cs.glyph.clone()).decorative().style(st))
                .key("dialogue-continue-glyph")
                .into_any()
        }
    };
    let [ox, oy] = cs.offset;
    let (motion, bob, period) = (cs.motion, cs.bob_px, cs.period_s);
    let mut mark = widget(
        Stack::row(0.0)
            .with_layout(move |l| l.transforms.transform = Some(affine(ox, oy, 0.0, 1.0))),
    );
    if animate && motion != ContinueMotion::None {
        let node = nana_ui::runtime::view::node_ref();
        super::super::motion::periodic(node, period, move |t| {
            let (dy, opacity, scale) = continue_motion(motion, bob, period, t as f32);
            (affine(ox, oy + dy, 0.0, scale), opacity)
        });
        mark = mark.node_ref(node);
    }
    widget(anchor_layer(cs.anchor, 3))
        .key("dialogue-continue")
        .visible(move || {
            !hidden
                && match source {
                    Source::Display => {
                        let v = drawn(ui.display);
                        v.continue_indicator && !v.empty
                    }
                    Source::Preview => true,
                }
                && !super::super::shader_effects::owns_continue(ui, source, &skin)
        })
        .children(mark.children(child))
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
