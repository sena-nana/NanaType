//! Translation from the typed `-nt-decor: decor(...)` operation into the
//! scene renderer's decoration model.

use nana_ui_core::LengthSpec;
use nanatype_style::{
    ContourKind, DecorAnchor, DecorFontStyle, DecorLayerStyle, DecorMotionKindStyle,
    DecorSpecStyle, DecorWhenStyle, MotifKind, StyleSource,
};
use nanatype_template::{
    Anchor, BorderStyleSpec, ContourPreset, DecorLayer, DecorMotionKind, DecorMotionSpec,
    DecorSpec, DecorWhen, FontRole, Len, MotifPreset, ShapeSpec, ThemeColor,
};

pub(super) fn decor_spec(style: &DecorSpecStyle) -> DecorSpec {
    let anchor = style.anchor.map_or(Anchor::TopLeft, anchor);
    let radii = style.radii.map(px_edges);
    let border_widths = style.border_widths.map(px_edges);
    let shadows = style
        .shadows
        .iter()
        .map(super::style_runtime::shadow_spec)
        .collect::<Vec<_>>();
    let shape = ShapeSpec {
        material: style.material.as_ref().map(ToString::to_string),
        border_material: style.border_material.as_ref().map(ToString::to_string),
        contour: style.contour.map(contour),
        gradient: style
            .gradient
            .as_ref()
            .map(super::style_runtime::gradient_spec),
        radii,
        border_widths,
        border_style: border_style(style.border_style),
        shadows,
    };
    DecorSpec {
        aspect_ratio: style.aspect_ratio,
        max_fraction: style.max_fraction,
        min_window: style.min_window,
        shader: style.shader.as_ref().and_then(style_source),
        image: style
            .resource
            .as_ref()
            .map(|resource| resource.path.to_string()),
        motif: style.motif.map(motif),
        layer: layer(style.layer),
        anchor,
        offset: style.offset.map(|value| match value {
            LengthSpec::Px(value) if value.is_finite() => value,
            _ => 0.0,
        }),
        size: len_pair(style.size, [16.0, 16.0]),
        inset: style.inset.and_then(px_inset),
        color: style.color.map(super::style_runtime::theme_color),
        radius: style
            .radius
            .and_then(|value| length(value)?.into_px())
            .unwrap_or(0.0),
        border_color: style.border_color.map(super::style_runtime::theme_color),
        border_width: style
            .border_width
            .and_then(|value| length(value)?.into_px())
            .unwrap_or(0.0),
        shape,
        polygon: style.polygon.clone(),
        rotate: style.rotate_deg,
        opacity: style.opacity.unwrap_or(1.0).clamp(0.0, 1.0),
        text: style.text.clone(),
        text_color: style
            .text_color
            .map(super::style_runtime::theme_color)
            .unwrap_or(ThemeColor::Text),
        text_size: style
            .text_size
            .and_then(|value| length(value)?.into_px())
            .unwrap_or(16.0),
        font: font(style.font),
        when: when(style.when),
        motion: style.motion.map(|motion| DecorMotionSpec {
            kind: match motion.kind {
                DecorMotionKindStyle::Float => DecorMotionKind::Float,
                DecorMotionKindStyle::Breathe => DecorMotionKind::Breathe,
            },
            period_s: motion.period_s,
            amplitude: motion.amplitude,
            phase: motion.phase,
        }),
    }
}

fn length(value: LengthSpec) -> Option<Len> {
    match value {
        LengthSpec::Px(value) if value.is_finite() => Some(Len::Px(value.max(0.0))),
        LengthSpec::Percent(value) if value.is_finite() => Some(Len::Percent(value.max(0.0))),
        _ => None,
    }
}

fn len_pair(values: [LengthSpec; 2], fallback: [f32; 2]) -> [Len; 2] {
    [
        length(values[0]).unwrap_or(Len::Px(fallback[0])),
        length(values[1]).unwrap_or(Len::Px(fallback[1])),
    ]
}

trait LenPx {
    fn into_px(self) -> Option<f32>;
}

impl LenPx for Len {
    fn into_px(self) -> Option<f32> {
        match self {
            Len::Px(value) => Some(value),
            Len::Percent(_) => None,
        }
    }
}

fn px_edges(values: [LengthSpec; 4]) -> [f32; 4] {
    values.map(|value| length(value).and_then(LenPx::into_px).unwrap_or(0.0))
}

fn px_inset(values: [LengthSpec; 4]) -> Option<nanatype_template::Edges> {
    let [top, right, bottom, left] = values.map(|value| match value {
        LengthSpec::Px(value) if value.is_finite() => Some(value),
        _ => None,
    });
    Some(nanatype_template::Edges::trbl(top?, right?, bottom?, left?))
}

fn border_style(style: Option<nana_ui_core::BorderStyle>) -> BorderStyleSpec {
    match style {
        Some(nana_ui_core::BorderStyle::Dashed) => BorderStyleSpec::Dashed,
        Some(nana_ui_core::BorderStyle::Dotted) => BorderStyleSpec::Dotted,
        Some(nana_ui_core::BorderStyle::None) => BorderStyleSpec::Solid,
        _ => BorderStyleSpec::Solid,
    }
}

fn layer(value: DecorLayerStyle) -> DecorLayer {
    match value {
        DecorLayerStyle::Below => DecorLayer::Below,
        DecorLayerStyle::Above => DecorLayer::Above,
    }
}

fn when(value: DecorWhenStyle) -> DecorWhen {
    match value {
        DecorWhenStyle::Always => DecorWhen::Always,
        DecorWhenStyle::Speaker => DecorWhen::Speaker,
        DecorWhenStyle::Display => DecorWhen::Display,
    }
}

fn font(value: DecorFontStyle) -> FontRole {
    match value {
        DecorFontStyle::Body => FontRole::Body,
        DecorFontStyle::Name => FontRole::Name,
        DecorFontStyle::Accent => FontRole::Accent,
    }
}

fn anchor(value: DecorAnchor) -> Anchor {
    match value {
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

fn contour(value: ContourKind) -> ContourPreset {
    match value {
        ContourKind::Rounded => ContourPreset::Rounded,
        ContourKind::Orbit => ContourPreset::Orbit,
        ContourKind::Hud => ContourPreset::Hud,
        ContourKind::Parchment => ContourPreset::Parchment,
        ContourKind::Cinema => ContourPreset::Cinema,
        ContourKind::Rpg => ContourPreset::Rpg,
        ContourKind::Slant => ContourPreset::Slant,
        ContourKind::Cloud => ContourPreset::Cloud,
        ContourKind::Chat => ContourPreset::Chat,
        ContourKind::Comic => ContourPreset::Comic,
        ContourKind::Terminal => ContourPreset::Terminal,
        ContourKind::Pixel => ContourPreset::Pixel,
        ContourKind::Sakura => ContourPreset::Sakura,
        ContourKind::Ink => ContourPreset::Ink,
        ContourKind::Ribbon => ContourPreset::Ribbon,
        ContourKind::Seal => ContourPreset::Seal,
    }
}

fn motif(value: MotifKind) -> MotifPreset {
    match value {
        MotifKind::Rose => MotifPreset::Rose,
        MotifKind::Moon => MotifPreset::Moon,
        MotifKind::Leaf => MotifPreset::Leaf,
        MotifKind::Jellyfish => MotifPreset::Jellyfish,
        MotifKind::Lantern => MotifPreset::Lantern,
        MotifKind::CitrusSlice => MotifPreset::CitrusSlice,
        MotifKind::Orbit => MotifPreset::Orbit,
        MotifKind::Sparkle => MotifPreset::Sparkle,
        MotifKind::Blossom => MotifPreset::Blossom,
        MotifKind::Petal => MotifPreset::Petal,
        MotifKind::Flourish => MotifPreset::Flourish,
        MotifKind::Rays => MotifPreset::Rays,
        MotifKind::Halftone => MotifPreset::Halftone,
        MotifKind::Fold => MotifPreset::Fold,
        MotifKind::Circuit => MotifPreset::Circuit,
        MotifKind::Paper => MotifPreset::Paper,
    }
}

pub(crate) fn style_source(source: &StyleSource) -> Option<String> {
    match source {
        StyleSource::Named(name) => Some(name.to_string()),
        StyleSource::Resource(resource) => Some(resource.path.to_string()),
        StyleSource::None => None,
    }
}
