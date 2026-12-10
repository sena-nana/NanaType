//! Schema 3 → Universal IR Lowering Adapter.
//!
//! Derives a complete [`DesignSystem`] and lowered [`TemplateSpec`]s for
//! `nanatype.dialogue` and `nanatype.history` from any Schema 3 [`Skin`], so
//! every existing built-in and third-party skin automatically styles new scene
//! templates such as `nanatype.now_playing` and `nanatype.lyrics` without
//! breaking existing rendering.

use std::collections::BTreeMap;
use std::sync::Arc;

use nanatype_model::Rgba8;

use crate::design_system::{
    DesignSystem, MotionTokens, PaletteSpec, SpacingTokens, SurfaceRole, SurfaceRoles,
    SurfaceSpec, TextRole, TextStyleSpec, ThemeColor, TypographyRoles,
};
use crate::manifest::{
    Appearance, ColorRole, FontRole, HistoryEntrance, ShapeSpec, Skin, TextAlign,
};
use crate::template::{
    AxisAlign, BindingPath, Condition, ImageFit, ImageSource, JustifyContent, NodeLayout,
    PositionMode, RevealBindingMode, SizeSpec, TEMPLATE_DIALOGUE, TEMPLATE_HISTORY,
    TemplateBreakpointRule, TemplateNode, TemplateResponsive, TemplateSpec, TextTemplate,
};

fn contrasting_text(bg: Rgba8) -> Rgba8 {
    if bg.luminance() > 0.42 {
        Rgba8::rgb(24, 24, 28)
    } else {
        Rgba8::WHITE
    }
}

/// Derive a universal [`DesignSystem`] from a Schema 3 [`Skin`].
pub fn lower_design_system(skin: &Skin) -> DesignSystem {
    let d = &skin.dialogue;
    let h = &skin.history;
    let b = &d.box_;

    let surface = if b.color.a > 0 {
        b.color
    } else {
        skin.chrome.surface
    };
    let surface_alt = if h.bubble_color.a > 0 {
        h.bubble_color
    } else if let Some(p) = &h.panel
        && p.color.a > 0
    {
        p.color
    } else {
        match skin.chrome.appearance {
            Appearance::Light => surface.mix(Rgba8::rgb(242, 244, 248), 0.35),
            Appearance::Dark => surface.mix(Rgba8::rgb(36, 38, 46), 0.35),
        }
    };
    let surface_subtle = match skin.chrome.appearance {
        Appearance::Light => surface.mix(skin.chrome.accent, 0.12),
        Appearance::Dark => surface.mix(Rgba8::WHITE, 0.12),
    };
    let text_muted = if h.time_color.a > 0 {
        h.time_color
    } else {
        d.text.color.with_alpha(180)
    };
    let border = if b.border_color.a > 0 {
        b.border_color
    } else {
        skin.chrome.accent.with_alpha(96)
    };

    let palette = PaletteSpec {
        appearance: skin.chrome.appearance,
        accent: skin.chrome.accent,
        surface,
        surface_alt,
        surface_subtle,
        border,
        text: d.text.color,
        text_muted,
        text_on_accent: contrasting_text(skin.chrome.accent),
        success: None,
        warning: None,
        danger: None,
    };

    let typography = TypographyRoles {
        body: TextStyleSpec {
            font: FontRole::Body,
            color: ThemeColor::Rgba(d.text.color),
            size: d.text.size,
            line_height: d.text.line_height,
            letter_spacing: d.text.letter_spacing,
            align: Some(d.text.align),
            stroke: d.text.stroke.clone(),
            shadow: d.text.shadow.clone(),
            material: d.text.material.clone(),
            opacity: 1.0,
        },
        heading: TextStyleSpec {
            font: FontRole::Name,
            color: ThemeColor::Rgba(d.nameplate.text_color),
            size: d.nameplate.size,
            line_height: 1.3,
            letter_spacing: d
                .nameplate
                .typography
                .as_ref()
                .map_or(0.0, |t| t.letter_spacing),
            align: Some(TextAlign::Start),
            stroke: d.nameplate.stroke.clone(),
            shadow: d.nameplate.text_shadow.clone(),
            material: None,
            opacity: 1.0,
        },
        caption: TextStyleSpec {
            font: FontRole::Body,
            color: ThemeColor::Rgba(
                d.reply
                    .color
                    .map(|c| skin.color(c))
                    .unwrap_or(palette.text_muted),
            ),
            size: d.reply.size.unwrap_or((d.text.size * 0.62).max(12.0)),
            line_height: 1.35,
            letter_spacing: 0.0,
            align: None,
            stroke: None,
            shadow: None,
            material: None,
            opacity: d.reply.opacity.clamp(0.0, 1.0),
        },
        meta: TextStyleSpec {
            font: FontRole::Accent,
            color: ThemeColor::Rgba(palette.text_muted),
            size: h.time_size.unwrap_or((h.name_size - 3.0).max(10.0)),
            line_height: 1.25,
            letter_spacing: 0.0,
            align: None,
            stroke: None,
            shadow: None,
            material: None,
            opacity: 1.0,
        },
        custom: BTreeMap::new(),
    };

    let primary = SurfaceSpec {
        color: ThemeColor::Rgba(b.color),
        border_color: ThemeColor::Rgba(b.border_color),
        border_width: b.border_width,
        radius: b.radius,
        padding: d.padding,
        inner_border_color: b.inner_border_color.map(ThemeColor::Rgba),
        inner_border_width: b.inner_border_width,
        glow: b.glow.map(ThemeColor::Rgba),
        glow_blur: b.glow_blur,
        shadow: b.shadow.clone(),
        frame: b.frame.clone(),
        shape: b.shape.clone(),
        shader_effects: d.shader_effects.clone(),
        decor: d.decor.clone(),
    };

    let card = SurfaceSpec {
        color: ThemeColor::Rgba(if h.bubble_color.a > 0 {
            h.bubble_color
        } else {
            palette.surface_alt
        }),
        border_color: ThemeColor::Rgba(h.bubble_border.unwrap_or(palette.border)),
        border_width: h.bubble_border_width,
        radius: h.bubble_radius,
        padding: [
            h.bubble_padding[0],
            h.bubble_padding[1],
            h.bubble_padding[0],
            h.bubble_padding[1],
        ],
        inner_border_color: None,
        inner_border_width: 0.0,
        glow: None,
        glow_blur: 0.0,
        shadow: None,
        frame: h.bubble_frame.clone(),
        shape: ShapeSpec {
            material: h.bubble_material.clone(),
            contour: h.bubble_contour,
            gradient: h.bubble_gradient.clone(),
            radii: h.bubble_radii,
            shadows: h.bubble_shadows.clone(),
            ..ShapeSpec::default()
        },
        shader_effects: Vec::new(),
        decor: Vec::new(),
    };

    let pill = if let Some(np) = &h.name_plate {
        SurfaceSpec {
            color: np.color.into(),
            border_color: np
                .border_color
                .map(ThemeColor::from)
                .unwrap_or(ThemeColor::Legacy(ColorRole::Border)),
            border_width: np.border_width,
            radius: np.radius,
            padding: [np.padding[0], np.padding[1], np.padding[0], np.padding[1]],
            inner_border_color: None,
            inner_border_width: 0.0,
            glow: None,
            glow_blur: 0.0,
            shadow: None,
            frame: None,
            shape: np.shape.clone(),
            shader_effects: Vec::new(),
            decor: Vec::new(),
        }
    } else {
        SurfaceSpec {
            color: ThemeColor::Rgba(if d.nameplate.color.a > 0 {
                d.nameplate.color
            } else {
                skin.color(skin.mention.fill)
            }),
            border_color: d
                .nameplate
                .border_color
                .map(ThemeColor::from)
                .unwrap_or(ThemeColor::Legacy(ColorRole::Border)),
            border_width: d.nameplate.border_width,
            radius: d.nameplate.radius,
            padding: [
                d.nameplate.padding[0],
                d.nameplate.padding[1],
                d.nameplate.padding[0],
                d.nameplate.padding[1],
            ],
            inner_border_color: None,
            inner_border_width: 0.0,
            glow: None,
            glow_blur: 0.0,
            shadow: None,
            frame: d.nameplate.frame.clone(),
            shape: d.nameplate.shape.clone(),
            shader_effects: Vec::new(),
            decor: Vec::new(),
        }
    };

    let panel = if let Some(hp) = &h.panel {
        SurfaceSpec {
            color: ThemeColor::Rgba(hp.color),
            border_color: hp
                .border_color
                .map(ThemeColor::from)
                .unwrap_or(ThemeColor::Legacy(ColorRole::Border)),
            border_width: hp.border_width,
            radius: hp.radius,
            padding: hp.padding,
            inner_border_color: None,
            inner_border_width: 0.0,
            glow: None,
            glow_blur: 0.0,
            shadow: None,
            frame: None,
            shape: hp.shape.clone(),
            shader_effects: Vec::new(),
            decor: h.decor.clone(),
        }
    } else {
        SurfaceSpec {
            decor: h.decor.clone(),
            ..primary.clone()
        }
    };

    let track_radius = if b.radius > 0.0 { 999.0 } else { 0.0 };
    let track = SurfaceSpec {
        color: ThemeColor::SurfaceSubtle,
        border_color: ThemeColor::Rgba(Rgba8::TRANSPARENT),
        border_width: 0.0,
        radius: track_radius,
        padding: [0.0; 4],
        inner_border_color: None,
        inner_border_width: 0.0,
        glow: None,
        glow_blur: 0.0,
        shadow: None,
        frame: None,
        shape: ShapeSpec::default(),
        shader_effects: Vec::new(),
        decor: Vec::new(),
    };
    let fill = SurfaceSpec {
        color: ThemeColor::Legacy(ColorRole::Accent),
        ..track.clone()
    };

    let surfaces = SurfaceRoles {
        primary,
        card,
        pill,
        panel,
        track,
        fill,
        custom: BTreeMap::new(),
    };

    let spacing = SpacingTokens {
        xs: 4.0,
        sm: 8.0,
        md: (d.padding[1]).clamp(4.0, 24.0),
        lg: (d.padding[0]).clamp(8.0, 32.0),
        xl: (d.padding[0] * 1.4).clamp(12.0, 48.0),
        radius_sm: (b.radius * 0.5).clamp(0.0, 12.0),
        radius_md: b.radius.clamp(0.0, 24.0),
        radius_lg: (b.radius * 1.5).clamp(0.0, 36.0),
    };

    let motion = MotionTokens {
        entrance: d.reveal.entrance.kind,
        entrance_ms: u32::from(d.reveal.entrance.ms),
        transition_ms: if h.entrance == HistoryEntrance::None {
            160
        } else {
            u32::from(h.entrance_ms)
        },
    };

    DesignSystem {
        palette,
        typography,
        surfaces,
        spacing,
        motion,
    }
}

/// Lower Schema 3 `[dialogue]` into a [`TemplateSpec`] overriding `nanatype.dialogue`.
pub fn lower_dialogue_template(skin: &Skin) -> TemplateSpec {
    let d = &skin.dialogue;
    let build_root = |resolved: &crate::manifest::Dialogue, tag: &str| -> TemplateNode {
        let mut children = Vec::new();
        for (i, dec) in resolved.decor.iter().enumerate() {
            children.push(TemplateNode::Decor {
                id: Some(format!("{tag}_decor_{i}")),
                when: None,
                layout: NodeLayout {
                    position: PositionMode::Absolute,
                    anchor: Some(dec.anchor),
                    offset: Some(dec.offset),
                    inset: dec.inset,
                    z_index: match dec.layer {
                        crate::manifest::DecorLayer::Below => -1,
                        crate::manifest::DecorLayer::Above => 10,
                    },
                    opacity: dec.opacity,
                    rotate: dec.rotate,
                    ..NodeLayout::default()
                },
                spec: dec.clone(),
            });
        }
        if resolved.portrait.visible
            && let Some(img) = &resolved.portrait.image
        {
            children.push(TemplateNode::Image {
                id: Some(format!("{tag}_portrait")),
                when: Some(Condition::parse_shorthand("dialogue.has_portrait").unwrap()),
                layout: NodeLayout {
                    width: Some(SizeSpec::Px(resolved.portrait.size[0])),
                    height: Some(SizeSpec::Px(resolved.portrait.size[1])),
                    position: PositionMode::Absolute,
                    offset: Some(resolved.portrait.offset),
                    ..NodeLayout::default()
                },
                source: ImageSource::Asset(img.clone()),
                fit: ImageFit::Contain,
                radius: resolved.portrait.radius,
                fallback: None,
                blur: None,
                tint: None,
            });
        }
        if resolved.nameplate.visible {
            children.push(TemplateNode::Badge {
                id: Some(format!("{tag}_nameplate")),
                when: Some(Condition::parse_shorthand("dialogue.has_speaker").unwrap()),
                layout: NodeLayout {
                    position: PositionMode::Absolute,
                    anchor: Some(resolved.nameplate.anchor),
                    offset: Some(resolved.nameplate.offset),
                    rotate: resolved.nameplate.rotate,
                    z_index: 5,
                    ..NodeLayout::default()
                },
                text: TextTemplate::from("{dialogue.speaker.name}"),
                surface: SurfaceRole::Pill,
                text_role: TextRole::Heading,
            });
        }
        let mut body_children = Vec::new();
        if resolved.reply.visible {
            body_children.push(TemplateNode::Text {
                id: Some(format!("{tag}_reply")),
                when: Some(Condition::parse_shorthand("dialogue.has_reply").unwrap()),
                layout: NodeLayout {
                    width: Some(SizeSpec::Fill),
                    ..NodeLayout::default()
                },
                text: TextTemplate::from("{dialogue.reply.author}: {dialogue.reply.text}"),
                role: TextRole::Caption,
                color: None,
                size: None,
                align: None,
                max_lines: Some(1),
                ellipsis: true,
            });
        }
        body_children.push(TemplateNode::RichText {
            id: Some(format!("{tag}_body")),
            when: None,
            layout: NodeLayout {
                width: Some(SizeSpec::Fill),
                flex_grow: Some(1.0),
                ..NodeLayout::default()
            },
            bind: BindingPath::parse("dialogue.document").unwrap(),
            role: TextRole::Body,
            reveal_mode: RevealBindingMode::Dialogue,
            vertical_capable: true,
            max_lines: None,
        });
        children.push(TemplateNode::Column {
            id: Some(format!("{tag}_content")),
            when: None,
            layout: NodeLayout {
                width: Some(SizeSpec::Fill),
                height: Some(SizeSpec::Fill),
                padding: Some(resolved.padding),
                ..NodeLayout::default()
            },
            gap: 4.0,
            align: AxisAlign::Start,
            justify: JustifyContent::Start,
            children: body_children,
        });
        TemplateNode::Box {
            id: Some(format!("{tag}_box")),
            when: Some(Condition::parse_shorthand("dialogue.visible").unwrap()),
            layout: NodeLayout {
                width: Some(SizeSpec::Fill),
                height: Some(SizeSpec::Fill),
                margin: Some(resolved.box_.margin),
                ..NodeLayout::default()
            },
            surface: SurfaceRole::Primary,
            tail: resolved.tail.clone(),
            child: None,
            children,
        }
    };

    let root = build_root(d, "dialogue");
    let responsive = d.responsive.as_ref().map(|resp| {
        let mut d_portrait = d.clone();
        resp.portrait.apply_to(&mut d_portrait);
        let mut d_single = d.clone();
        resp.single_line.apply_to(&mut d_single);
        d_single.nameplate.visible = false;
        d_single.portrait.visible = false;
        d_single.reply.visible = false;

        let rules = resp
            .rules
            .iter()
            .enumerate()
            .map(|(idx, rule)| {
                let mut dr = d.clone();
                rule.layout.apply_to(&mut dr);
                TemplateBreakpointRule {
                    max_width: rule.max_width,
                    max_height: rule.max_height,
                    portrait: rule.portrait,
                    root: build_root(&dr, &format!("rule_{idx}")),
                }
            })
            .collect();

        TemplateResponsive {
            portrait: Some(build_root(&d_portrait, "portrait")),
            single_line: Some(build_root(&d_single, "single")),
            rules,
        }
    });

    TemplateSpec {
        param_binding: None,
        name: skin.meta.name.clone(),
        description: skin.meta.description.clone(),
        overrides: Some(TEMPLATE_DIALOGUE.into()),
        default_size: d.region,
        overscan: d.overscan,
        supports_vertical: d.responsive.is_some(),
        params: BTreeMap::new(),
        param_groups: BTreeMap::new(),
        presets: BTreeMap::new(),
        root,
        responsive,
    }
}

/// Lower Schema 3 `[history]` into a [`TemplateSpec`] overriding `nanatype.history`.
pub fn lower_history_template(skin: &Skin) -> TemplateSpec {
    let h = &skin.history;
    let list_node = TemplateNode::List {
        direction: Default::default(),
        id: Some("history_list".into()),
        when: None,
        layout: NodeLayout {
            width: Some(SizeSpec::Fill),
            height: Some(SizeSpec::Fill),
            ..NodeLayout::default()
        },
        bind: BindingPath::parse("history.items").unwrap(),
        gap: h.gap,
        reverse: false,
        max_items: Some(128),
        item: Box::new(TemplateNode::Box {
            id: Some("history_row".into()),
            when: None,
            layout: NodeLayout {
                width: Some(SizeSpec::Fill),
                ..NodeLayout::default()
            },
            surface: SurfaceRole::Card,
            tail: None,
            child: Some(Box::new(TemplateNode::Column {
                id: Some("history_row_col".into()),
                when: None,
                layout: NodeLayout::default(),
                gap: 4.0,
                align: AxisAlign::Start,
                justify: JustifyContent::Start,
                children: vec![
                    TemplateNode::Text {
                        id: Some("history_speaker".into()),
                        when: None,
                        layout: NodeLayout::default(),
                        text: TextTemplate::from("{item.speaker}"),
                        role: TextRole::Heading,
                        color: Some(ThemeColor::Rgba(h.name_color)),
                        size: Some(h.name_size),
                        align: None,
                        max_lines: Some(1),
                        ellipsis: true,
                    },
                    TemplateNode::RichText {
                        id: Some("history_body".into()),
                        when: None,
                        layout: NodeLayout {
                            width: Some(SizeSpec::Fill),
                            ..NodeLayout::default()
                        },
                        bind: BindingPath::parse("item.document").unwrap(),
                        role: TextRole::Body,
                        reveal_mode: RevealBindingMode::Instant,
                        vertical_capable: false,
                        max_lines: None,
                    },
                ],
            })),
            children: Vec::new(),
        }),
        empty: None,
    };

    let mut panel_children = Vec::new();
    for (i, dec) in h.decor.iter().enumerate() {
        panel_children.push(TemplateNode::Decor {
            id: Some(format!("history_decor_{i}")),
            when: None,
            layout: NodeLayout {
                position: PositionMode::Absolute,
                anchor: Some(dec.anchor),
                offset: Some(dec.offset),
                inset: dec.inset,
                opacity: dec.opacity,
                rotate: dec.rotate,
                ..NodeLayout::default()
            },
            spec: dec.clone(),
        });
    }
    if let Some(title) = &h.title {
        panel_children.push(TemplateNode::Text {
            id: Some("history_title".into()),
            when: None,
            layout: NodeLayout {
                width: Some(SizeSpec::Fill),
                padding: Some([title.padding, 0.0, title.padding, 0.0]),
                ..NodeLayout::default()
            },
            text: TextTemplate(title.text.clone()),
            role: TextRole::Heading,
            color: Some(ThemeColor::Rgba(title.color)),
            size: Some(title.size),
            align: None,
            max_lines: Some(1),
            ellipsis: true,
        });
    }
    panel_children.push(list_node);

    let root = TemplateNode::Box {
        id: Some("history_panel".into()),
        when: None,
        layout: NodeLayout {
            width: Some(SizeSpec::Fill),
            height: Some(SizeSpec::Fill),
            padding: Some(h.panel.as_ref().map_or(h.padding, |p| p.padding)),
            margin: Some(h.panel.as_ref().map_or(h.margin, |p| p.margin)),
            ..NodeLayout::default()
        },
        surface: if h.panel.is_some() {
            SurfaceRole::Panel
        } else {
            SurfaceRole::Transparent
        },
        tail: None,
        child: None,
        children: panel_children,
    };

    TemplateSpec {
        param_binding: None,
        name: skin.meta.name.clone(),
        description: skin.meta.description.clone(),
        overrides: Some(TEMPLATE_HISTORY.into()),
        default_size: [h.width, h.height],
        overscan: 0.0,
        supports_vertical: false,
        params: BTreeMap::new(),
        param_groups: BTreeMap::new(),
        presets: BTreeMap::new(),
        root,
        responsive: None,
    }
}

/// Populate `resolved_design_system` and `lowered_templates` on `skin`.
pub fn finalize_skin(skin: &mut Skin) {
    let ds = match &skin.design_system {
        Some(ds) => ds.clone(),
        None => lower_design_system(skin),
    };
    skin.resolved_design_system = Arc::new(ds);

    let mut lowered = BTreeMap::new();
    if skin.template_override_explicit(TEMPLATE_DIALOGUE).is_none() {
        lowered.insert(TEMPLATE_DIALOGUE.into(), lower_dialogue_template(skin));
    }
    if skin.template_override_explicit(TEMPLATE_HISTORY).is_none() {
        lowered.insert(TEMPLATE_HISTORY.into(), lower_history_template(skin));
    }
    skin.lowered_templates = lowered;
}

#[cfg(test)]
mod tests {
    use crate::SkinRegistry;
    use crate::template::{TEMPLATE_LYRICS, TEMPLATE_NOW_PLAYING, resolve_template, validate_template};

    #[test]
    fn all_builtin_skins_lower_design_system_and_templates_cleanly() {
        let registry = SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
        for entry in registry.entries() {
            let loaded = registry.load(&entry.id).unwrap();
            let skin = &loaded.skin;

            let mut diags = Vec::new();
            skin.effective_design_system().validate(&mut diags);
            let ds_errors: Vec<_> = diags
                .iter()
                .filter(|d| d.severity == crate::Severity::Error)
                .collect();
            assert!(
                ds_errors.is_empty(),
                "{}: lowered design_system errors: {ds_errors:?}",
                entry.id
            );

            for (tmpl_id, tmpl) in &skin.lowered_templates {
                let mut t_diags = Vec::new();
                validate_template(tmpl_id, tmpl, &skin.params, &mut t_diags);
                let t_errors: Vec<_> = t_diags
                    .iter()
                    .filter(|d| d.severity == crate::Severity::Error)
                    .collect();
                assert!(
                    t_errors.is_empty(),
                    "{}: lowered template {tmpl_id} errors: {t_errors:?}",
                    entry.id
                );
            }

            // Every built-in skin resolves standard now_playing and lyrics templates
            // styled by that skin's DesignSystem.
            let np = resolve_template(TEMPLATE_NOW_PLAYING, skin, None).unwrap();
            assert_eq!(np.id, TEMPLATE_NOW_PLAYING);
            assert_eq!(np.design_system.palette.accent, skin.chrome.accent);

            let lyr = resolve_template(TEMPLATE_LYRICS, skin, None).unwrap();
            assert_eq!(lyr.id, TEMPLATE_LYRICS);
            assert_eq!(lyr.design_system.palette.text, skin.dialogue.text.color);
        }
    }
}
