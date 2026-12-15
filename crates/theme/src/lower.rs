//! The design system a skin does not write out.
//!
//! Derives a complete [`DesignSystem`] from a [`Skin`]'s `[dialogue]`,
//! `[history]` and `[chrome]` sections, so every
//! built-in and third-party skin styles scene templates such as
//! `nanatype.now_playing` and `nanatype.lyrics`, and the skin-sized
//! `nanatype.dialogue`, `nanatype.history` and `nanatype.danmaku` templates
//! every overlay window renders through.

use std::collections::BTreeMap;
use std::sync::Arc;

use nanatype_model::Rgba8;

use crate::design_system::{
    DesignSystem, MotionTokens, PaletteSpec, SpacingTokens, SurfaceRoles, SurfaceSpec,
    TextStyleSpec, ThemeColor, TypographyRoles,
};
use crate::manifest::{
    Appearance, ColorRole, FontRole, HistoryEntrance, ShapeSpec, Skin, TextAlign,
};

fn contrasting_text(bg: Rgba8) -> Rgba8 {
    if bg.luminance() > 0.42 {
        Rgba8::rgb(24, 24, 28)
    } else {
        Rgba8::WHITE
    }
}

/// Derive the [`DesignSystem`] of a [`Skin`] that declares none.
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
        // The box's frame image, artwork and decor are drawn for the dialogue
        // canvas (its padding, name plate and portrait); on any other window
        // they cover content. A skin that wants them on other windows names
        // them under `[design_system.surfaces.primary]`.
        frame: None,
        shape: b.shape.clone(),
        shader_effects: d
            .shader_effects
            .iter()
            .filter(|fx| fx.target != crate::ShaderTarget::Artwork)
            .cloned()
            .collect(),
        decor: Vec::new(),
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

/// Populate `resolved_design_system` on `skin` and refresh `provided_components`
/// from the skin's parsed Skin Kit overlay spec.
pub fn finalize_skin(skin: &mut Skin) {
    let ds = match &skin.design_system {
        Some(ds) => ds.clone(),
        None => lower_design_system(skin),
    };
    let ds = Arc::new(ds);
    skin.resolved_design_system = Arc::clone(&ds);
    if !skin.kit_overlay.is_empty() {
        let (provided, components) = skin.kit_overlay.resolve(&ds);
        skin.provided_components = Arc::new(provided);
        skin.components = components;
    } else if !skin.components.is_empty() {
        let mut provided = (*skin.provided_components).clone();
        for (comp, style) in &skin.components {
            provided.insert(*comp, style.clone());
        }
        skin.provided_components = Arc::new(provided);
    }
}

#[cfg(test)]
mod tests {
    use crate::SkinRegistry;
    use crate::skin_kit::KitComponent;
    use crate::template::{
        TEMPLATE_DANMAKU, TEMPLATE_DIALOGUE, TEMPLATE_HISTORY, TEMPLATE_LYRICS,
        TEMPLATE_NOW_PLAYING, resolve_template, validate_template,
    };

    #[test]
    fn all_builtin_skins_resolve_design_system_and_core_vue_templates_cleanly() {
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
                "{}: design_system errors: {ds_errors:?}",
                entry.id
            );

            for (tmpl_id, tmpl) in &skin.templates {
                let mut t_diags = Vec::new();
                validate_template(tmpl_id, tmpl, &skin.params, &mut t_diags);
                let t_errors: Vec<_> = t_diags
                    .iter()
                    .filter(|d| d.severity == crate::Severity::Error)
                    .collect();
                assert!(
                    t_errors.is_empty(),
                    "{}: template {tmpl_id} errors: {t_errors:?}",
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

            // Standard dialogue, history, and danmaku resolve directly through their `.vue`
            // built-in templates using `<NanaDialogue>` / `<NanaLog>` (zero lowered_templates).
            let dialogue = resolve_template(TEMPLATE_DIALOGUE, skin, None).unwrap();
            assert!(!dialogue.from_skin_override, "{}", entry.id);
            assert_eq!(
                dialogue.spec.used_components,
                vec![KitComponent::NanaDialogue]
            );
            for id in [TEMPLATE_HISTORY, TEMPLATE_DANMAKU] {
                let log = resolve_template(id, skin, None).unwrap();
                assert!(!log.from_skin_override, "{}: {id}", entry.id);
                assert_eq!(
                    log.spec.used_components,
                    vec![KitComponent::NanaLog],
                    "{}: {id}",
                    entry.id
                );
            }
        }
    }
}
