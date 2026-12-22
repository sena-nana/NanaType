//! The parts of a [`Skin`] the stylesheet decides, read back out of it.
//!
//! Layout that runs before a part is drawn (window fitting, contrast, quotes,
//! the settings previews, the derived design system) needs the skin's colours
//! and sizes as plain values. They have one author, `skin.ntcss`: the fields
//! written here are `#[serde(skip)]` in the manifest, and hold their default
//! where the stylesheet says nothing.

use std::collections::BTreeMap;

use nana_ui_core::{LayoutStyle, LengthSpec};
use nanatype_model::{EventKind, Rgba8};
use nanatype_style::NanaStyleOp;
use nanatype_template::{Edges, ShapeSpec, TextShadowSpec, TextStrokeSpec, ThemeColor};

use crate::manifest::*;
use crate::part_style::{
    StylePatch, contour_preset, font_role, gradient_spec, host_part_states, length_px, nine_slice,
    resolve_host_part_style, rgba8, shadow_spec,
};
use crate::prepared::{PreparedSkin, declared_name};

/// The parts of one host tree in one set of states.
struct Parts<'a> {
    skin: &'a PreparedSkin,
    tag: &'static str,
    size: [f32; 2],
    states: BTreeMap<String, String>,
}

impl<'a> Parts<'a> {
    fn new<'s>(
        skin: &'a PreparedSkin,
        tag: &'static str,
        size: [f32; 2],
        states: impl IntoIterator<Item = (&'static str, &'s str)>,
    ) -> Self {
        Self {
            skin,
            tag,
            size,
            states: host_part_states(size, false, states),
        }
    }

    fn part(&self, part: &str) -> StylePatch {
        self.part_in(part, &[])
    }

    fn part_in(&self, part: &str, extra: &[(&str, &str)]) -> StylePatch {
        let mut states = self.states.clone();
        states.extend(
            extra
                .iter()
                .map(|(name, value)| ((*name).to_owned(), (*value).to_owned())),
        );
        resolve_host_part_style(self.skin, self.tag, part, states, self.size, false)
    }

    fn material(&self, patch: &StylePatch) -> Option<String> {
        patch.nana_ops.iter().rev().find_map(|op| match op {
            NanaStyleOp::Material(material) => Some(declared_name(
                self.skin,
                &self.skin.materials,
                |m| &m.source,
                &material.source,
            )),
            _ => None,
        })?
    }

    fn plate(&self, patch: &StylePatch) -> Plate {
        let widths = patch.border_widths([0.0; 4]).unwrap_or_default();
        let radii = patch.radii().unwrap_or_default();
        let even = |sides: [f32; 4]| sides.iter().all(|side| *side == sides[0]);
        let mut plate = Plate {
            color: patch.fill().map(rgba8),
            border_color: patch.border_color().map(rgba8),
            border_width: widths.into_iter().fold(0.0, f32::max),
            radius: radii[0],
            frame: None,
            shape: ShapeSpec {
                material: self.material(patch),
                gradient: patch.gradient().map(gradient_spec),
                radii: (!even(radii)).then_some(radii),
                border_widths: (!even(widths)).then_some(widths),
                border_style: patch.border_style().unwrap_or_default(),
                shadows: patch
                    .layout
                    .paint
                    .box_shadows
                    .iter()
                    .map(shadow_spec)
                    .collect(),
                ..ShapeSpec::default()
            },
        };
        for op in &patch.nana_ops {
            match op {
                NanaStyleOp::Frame(frame) => plate.frame = nine_slice(frame),
                NanaStyleOp::Contour(contour) => {
                    plate.shape.contour = Some(contour_preset(contour.kind));
                }
                _ => {}
            }
        }
        plate
    }

    fn text(&self, patch: &StylePatch, default: TextSpec) -> TextSpec {
        let text = &patch.layout.text_ext;
        let size = patch.layout.font_size.unwrap_or(default.size);
        let color = color(patch).unwrap_or(default.color);
        TextSpec {
            // `body`, `name` and `accent` are the skin's own fonts.
            font_family: text
                .font_family
                .clone()
                .filter(|family| font_role(family).is_none()),
            material: self.material(patch),
            color,
            size,
            line_height: patch.line_height(size).unwrap_or(default.line_height),
            letter_spacing: text.letter_spacing.unwrap_or(default.letter_spacing),
            stroke: stroke(patch, color),
            shadow: text_shadow(patch),
            align: patch.text_align().unwrap_or(default.align),
        }
    }

    fn edges(&self, declared: &StylePatch, default: Edges, which: Which) -> Edges {
        let mut layout = LayoutStyle::default();
        let [top, right, bottom, left] = default.to_trbl().map(|side| Some(LengthSpec::Px(side)));
        match which {
            Which::Padding => {
                layout.padding_top = top;
                layout.padding_right = right;
                layout.padding_bottom = bottom;
                layout.padding_left = left;
            }
            Which::Margin => {
                layout.margin_top = top;
                layout.margin_right = right;
                layout.margin_bottom = bottom;
                layout.margin_left = left;
            }
        }
        for op in &declared.style_ops {
            op.apply(&mut layout);
        }
        layout.resolve_logical_box_edges();
        let against = Some(self.size[0]);
        let side = match which {
            Which::Padding => layout.resolved_padding_against(against),
            Which::Margin => layout.resolved_margin_against(against),
        };
        Edges {
            top: side.top,
            right: side.right,
            bottom: side.bottom,
            left: side.left,
        }
    }

    /// A declared length on `axis` of the window.
    fn length(&self, length: Option<LengthSpec>, axis: usize) -> Option<f32> {
        length?
            .resolve_with(Some(self.size[axis]), Some((self.size[0], self.size[1])))
            .filter(|value| value.is_finite())
    }
}

#[derive(Clone, Copy)]
enum Which {
    Padding,
    Margin,
}

/// The painted surface of a part. Undeclared colours stay `None`.
#[derive(Debug, Clone, PartialEq, Default)]
struct Plate {
    color: Option<Rgba8>,
    border_color: Option<Rgba8>,
    border_width: f32,
    radius: f32,
    frame: Option<NineSlice>,
    shape: ShapeSpec,
}

impl Plate {
    fn painted(&self) -> bool {
        self.color.is_some_and(|color| color.a > 0)
            || self.border_width > 0.0
            || self.frame.is_some()
            || self.shape.gradient.is_some()
            || self.shape.material.is_some()
            || self.shape.contour.is_some()
            || !self.shape.shadows.is_empty()
    }
}

fn color(patch: &StylePatch) -> Option<Rgba8> {
    patch.layout.paint_colors.color.map(rgba8)
}

fn stroke(patch: &StylePatch, ink: Rgba8) -> Option<TextStrokeSpec> {
    let stroke = patch.layout.paint.text_stroke.filter(|s| s.width > 0.0)?;
    Some(TextStrokeSpec {
        color: stroke.color.map_or(ink, rgba8),
        width: stroke.width,
    })
}

fn text_shadow(patch: &StylePatch) -> Option<TextShadowSpec> {
    let shadow = patch.layout.paint.text_shadows.first()?;
    Some(TextShadowSpec {
        color: rgba8(shadow.color),
        dx: shadow.offset_x,
        dy: shadow.offset_y,
        blur: shadow.blur_radius,
    })
}

/// `[horizontal, vertical]`, the wider side of each axis.
fn axes(edges: Edges) -> [f32; 2] {
    [edges.left.max(edges.right), edges.top.max(edges.bottom)]
}

fn reply(patch: &StylePatch, visible: bool) -> ReplySpec {
    ReplySpec {
        visible,
        size: patch.layout.font_size,
        color: color(patch).map(ThemeColor::Rgba),
        opacity: patch.layout.opacity.unwrap_or(ReplySpec::default().opacity),
    }
}

/// Dress `d`, the manifest's layout for a window of `size`, in what the
/// stylesheet declares there.
pub(crate) fn dress_dialogue(skin: &PreparedSkin, d: &mut Dialogue, size: [f32; 2]) {
    let parts = Parts::new(
        skin,
        "nana-dialogue",
        size,
        [
            ("source", "display"),
            (
                "single-line",
                if d.overflow.unwrapped() {
                    "true"
                } else {
                    "false"
                },
            ),
            ("overflow", d.overflow.key()),
            ("writing", "horizontal"),
        ],
    );

    let patch = parts.part("box");
    let plate = parts.plate(&patch);
    d.box_ = BoxSpec {
        color: plate.color.unwrap_or(Rgba8::TRANSPARENT),
        border_color: plate.border_color.unwrap_or(Rgba8::TRANSPARENT),
        border_width: plate.border_width,
        radius: plate.radius,
        frame: plate.frame,
        width_fraction: match patch.layout.width {
            Some(LengthSpec::Percent(percent)) => percent / 100.0,
            _ => 1.0,
        },
        shape: plate.shape,
        margin: parts.edges(&patch, Edges::ZERO, Which::Margin),
    };
    d.padding = parts.edges(
        &parts.part("content"),
        Dialogue::default().padding,
        Which::Padding,
    );
    d.text = parts.text(&parts.part("body"), TextSpec::default());

    let standing = [
        ("placement", "anchored"),
        ("anchor", d.nameplate.anchor.token()),
    ];
    let default = NameplateSpec::default();
    let patch = parts.part_in("nameplate-surface", &standing);
    let label = parts.part_in("nameplate-text", &standing);
    let plate = parts.plate(&patch);
    let text_color = color(&label).unwrap_or(default.text_color);
    d.nameplate = NameplateSpec {
        visible: d.nameplate.visible,
        offset: d.nameplate.offset,
        anchor: d.nameplate.anchor,
        rotate: d.nameplate.rotate,
        typography: d.nameplate.typography.take(),
        color: plate.color.unwrap_or(default.color),
        text_color,
        size: label.layout.font_size.unwrap_or(default.size),
        radius: plate.radius,
        padding: axes(parts.edges(
            &patch,
            Edges::vh(default.padding[1], default.padding[0]),
            Which::Padding,
        )),
        frame: plate.frame,
        stroke: stroke(&label, text_color),
        border_color: plate.border_color.map(ThemeColor::Rgba),
        border_width: plate.border_width,
        shape: plate.shape,
        text_shadow: text_shadow(&label),
    };

    let side = match d.portrait.side {
        Side::Left => "left",
        Side::Right => "right",
    };
    let patch = parts.part_in("portrait", &[("side", side)]);
    let default = PortraitSpec::default();
    d.portrait.size = [
        parts
            .length(patch.layout.width, 0)
            .unwrap_or(default.size[0]),
        parts
            .length(patch.layout.height, 1)
            .unwrap_or(default.size[1]),
    ];
    d.portrait.radius = patch.radii().map_or(default.radius, |radii| radii[0]);

    let patch = parts.part_in(
        "continue",
        &[
            ("motion", d.continue_.motion.token()),
            ("anchor", d.continue_.anchor.token()),
        ],
    );
    let default = ContinueSpec::default();
    d.continue_.color = color(&patch).unwrap_or(default.color);
    d.continue_.size = patch.layout.font_size.unwrap_or(default.size);

    d.reply = reply(
        &parts.part_in("reply-text", &[("flow", "row")]),
        d.reply.visible,
    );
}

/// Dress `h` in what the stylesheet declares for a message row in a window of
/// the log's own size.
pub(crate) fn dress_history(skin: &PreparedSkin, h: &mut History) {
    let default = History::default();
    let parts = Parts::new(
        skin,
        "nana-history",
        [h.width, h.height],
        [
            ("direction", "bottom_to_top"),
            ("filtering", "false"),
            ("searchable", "false"),
            ("open", "false"),
            ("source", "typewriter"),
            ("event", "none"),
            ("follows", "false"),
            ("centered", "false"),
            ("shape", h.avatar.shape.token()),
        ],
    );

    let patch = parts.part("panel");
    let plate = parts.plate(&patch);
    h.margin = parts.edges(&patch, default.margin, Which::Margin);
    h.panel = plate.painted().then(|| HistoryPanel {
        color: plate.color.unwrap_or(Rgba8::TRANSPARENT),
        border_color: plate.border_color.map(ThemeColor::Rgba),
        border_width: plate.border_width,
        radius: plate.radius,
        shape: plate.shape,
    });
    let list = parts.part("list");
    h.padding = parts.edges(&list, default.padding, Which::Padding);
    h.gap = list
        .layout
        .row_gap
        .or(list.layout.gap)
        .and_then(length_px)
        .unwrap_or(default.gap);
    h.row_padding = axes(parts.edges(&parts.part("row"), Edges::ZERO, Which::Padding))[0];

    if let Some(title) = &mut h.title {
        let default = HistoryTitle::default();
        let bar = parts.part("title");
        let text = parts.part("title-text");
        *title = HistoryTitle {
            text: std::mem::take(&mut title.text),
            color: color(&text).unwrap_or(default.color),
            size: text.layout.font_size.unwrap_or(default.size),
            weight: text.layout.font_weight.unwrap_or(default.weight),
            background: bar.fill().map_or(default.background, rgba8),
            height: parts.length(bar.layout.height, 1).unwrap_or(default.height),
            padding: axes(parts.edges(&bar, Edges::all(default.padding), Which::Padding))[0],
        };
    }

    let patch = parts.part("avatar");
    let plate = parts.plate(&patch);
    h.avatar = HistoryAvatar {
        shape: h.avatar.shape,
        size: parts
            .length(patch.layout.width, 0)
            .unwrap_or(default.avatar.size),
        ring_color: plate.border_color.map(ThemeColor::Rgba),
        ring_width: plate.border_width,
        color: plate.color.map(ThemeColor::Rgba),
        radius: patch.radii().map(|radii| radii[0]),
    };

    let name = parts.part("name-text");
    let patch = parts.part("name-surface");
    let plate = parts.plate(&patch);
    h.name_color = color(&name).unwrap_or(default.name_color);
    h.name_size = name.layout.font_size.unwrap_or(default.name_size);
    h.name_weight = name.layout.font_weight.unwrap_or(default.name_weight);
    h.name_stroke = stroke(&name, h.name_color);
    h.name_plate = plate.painted().then(|| {
        let default = HistoryNamePlate::default();
        HistoryNamePlate {
            color: ThemeColor::Rgba(plate.color.unwrap_or(Rgba8::TRANSPARENT)),
            text_color: ThemeColor::Rgba(h.name_color),
            radius: plate.radius,
            padding: axes(parts.edges(
                &patch,
                Edges::vh(default.padding[1], default.padding[0]),
                Which::Padding,
            )),
            border_color: plate.border_color.map(ThemeColor::Rgba),
            border_width: plate.border_width,
            shape: plate.shape,
        }
    });

    let time = parts.part("time");
    h.time_color = color(&time).unwrap_or(default.time_color);
    h.time_size = time.layout.font_size;
    h.text = parts.text(&parts.part("body"), default.text);
    h.reply = reply(&parts.part("reply-text"), h.reply.visible);

    let patch = parts.part("bubble");
    let plate = parts.plate(&patch);
    h.bubble = HistoryBubble {
        color: plate.color.unwrap_or(Rgba8::TRANSPARENT),
        border: plate.border_color,
        border_width: plate.border_width,
        radius: plate.radius,
        padding: parts.edges(&patch, default.bubble.padding, Which::Padding),
        frame: plate.frame.clone(),
        shape: plate.shape.clone(),
    };

    if let Some(events) = &mut h.event {
        for kind in EventKind::ALL {
            let states = [("source", "event"), ("event", kind.token())];
            let bubble = parts.part_in("bubble", &states);
            let own = parts.plate(&bubble);
            let badge = parts.part_in("event-badge", &states);
            let ink = |part: &str| color(&parts.part_in(part, &states));
            let colors = HistoryEventColors {
                has_surface: own != plate,
                fill: own.color.unwrap_or(h.bubble.color),
                text: ink("body").unwrap_or(h.text.color),
                name: ink("name-text").unwrap_or(h.name_color),
                icon: ink("event-icon"),
                badge: badge.flat_fill().map(rgba8),
                badge_text: color(&badge),
                padding: parts.edges(&bubble, default.bubble.padding, Which::Padding),
            };
            events.colors.insert(kind, colors);
        }
    }
}
