//! Stage 2 pure skin lowering (`lower_skin`, `lower_table`, `lower_design_system`).
//!
//! Substitutes `[params.*]` placeholders directly on the cached merged raw TOML
//! table, resolves `[design_system]` (including acyclic `[design_system.surfaces.*].inherits`),
//! aligns `[dialogue.box]` / `[history.panel]` / `[history.bubble]` against the
//! resolved design system surfaces, applies user overrides & personalization,
//! and resolves Skin Kit components in ONE pure pass.

use std::collections::BTreeMap;
use std::sync::Arc;

use nanatype_model::{Overflow, ParamValue, Rgba8};
use toml::{Table, Value};

use crate::design_system::{
    DesignSystem, MotionTokens, PaletteSpec, SpacingTokens, SurfaceRole, SurfaceRoles, SurfaceSpec,
    TextStyleSpec, ThemeColor, TypographyRoles,
};
use crate::load::{Severity, SkinDiagnostic, deep_merge, validate_values};
use crate::manifest::{Appearance, FontRole, HistoryEntrance, NameplateSpec, Skin, TextAlign};
use crate::params::{ParamSite, coerce_values, substitute_into_table};
use crate::prepared::PreparedSkin;
use nanatype_template::{
    BASE_KIT_SOURCE, DecorSpec, Edges, KitComponent, KitComponentStyle, Len, Resolved, ShapeSpec,
    SkinKitConfig, resolve_base_kit_component,
};

/// Per-surface text overrides applied during Stage 2 lowering.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SurfaceTextOverrides {
    pub font_family: Option<String>,
    pub text_size: Option<f32>,
    pub line_height: Option<f32>,
    pub text_color: Option<Rgba8>,
}

impl SurfaceTextOverrides {
    pub fn is_empty(&self) -> bool {
        self.font_family.is_none()
            && self.text_size.is_none()
            && self.line_height.is_none()
            && self.text_color.is_none()
    }
}

/// Complete personalization & override options applied in ONE pure Stage-2 pass.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SkinLoweringOptions {
    /// Raw user parameter overrides (coerced against `skin.params`).
    pub params: Option<BTreeMap<String, ParamValue>>,
    pub box_color: Option<Rgba8>,
    pub name_color: Option<Rgba8>,
    pub accent: Option<Rgba8>,
    pub overflow: Option<Overflow>,
    pub overflow_auto_ms: Option<u32>,
    pub single_line: bool,
    pub name_visible: Option<bool>,
    pub name_scale: Option<f32>,
    pub decor_scale: Option<f32>,
    pub display_text: SurfaceTextOverrides,
    pub history_text: SurfaceTextOverrides,
}

impl SkinLoweringOptions {
    pub fn has_visual_overrides(&self) -> bool {
        self.box_color.is_some()
            || self.name_color.is_some()
            || self.accent.is_some()
            || self.overflow.is_some()
            || self.overflow_auto_ms.is_some()
            || self.single_line
            || self.name_visible.is_some()
            || self.name_scale.is_some()
            || self.decor_scale.is_some()
            || !self.display_text.is_empty()
            || !self.history_text.is_empty()
    }
}

/// Result of lowering a merged raw TOML table into typed Schema 6 skin data.
pub(crate) struct LoweredResult {
    pub skin: Skin,
    pub has_explicit_design_system: bool,
    pub provided_components: BTreeMap<KitComponent, KitComponentStyle>,
    pub decor_scale: Option<f32>,
    pub name_scale: Option<f32>,
    pub speaker_decor_hidden: bool,
}

fn contrasting_text(bg: Rgba8) -> Rgba8 {
    if bg.luminance() > 0.42 {
        Rgba8::rgb(24, 24, 28)
    } else {
        Rgba8::WHITE
    }
}

/// Derive a complete [`DesignSystem`] from a [`Skin`] that does not explicitly
/// declare one (or as the fallback base underneath a partial `[design_system]`).
pub fn lower_design_system(skin: &Skin) -> DesignSystem {
    let d = &skin.dialogue;
    let h = &skin.history;
    let b = &d.box_;
    let base_pal = &skin.design_system.palette;

    let surface = if b.color.a > 0 {
        b.color
    } else {
        base_pal.surface
    };
    let appearance = if surface.luminance() < 0.35
        && base_pal.appearance == Appearance::Light
        && b.color.a > 0
    {
        Appearance::Dark
    } else {
        base_pal.appearance
    };
    let accent = if d.continue_.color != Rgba8::rgb(0, 0, 0)
        && base_pal.accent == PaletteSpec::default().accent
    {
        d.continue_.color
    } else {
        base_pal.accent
    };
    let surface_alt = if h.bubble.color.a > 0 {
        h.bubble.color
    } else if let Some(p) = &h.panel
        && p.color.a > 0
    {
        p.color
    } else {
        match appearance {
            Appearance::Light => surface.mix(Rgba8::rgb(242, 244, 248), 0.35),
            Appearance::Dark => surface.mix(Rgba8::rgb(36, 38, 46), 0.35),
        }
    };
    let surface_subtle = match appearance {
        Appearance::Light => surface.mix(accent, 0.12),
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
        accent.with_alpha(96)
    };

    let palette = PaletteSpec {
        appearance,
        accent,
        surface,
        surface_alt,
        surface_subtle,
        border,
        text: d.text.color,
        text_muted,
        text_on_accent: contrasting_text(accent),
        success: base_pal.success,
        warning: base_pal.warning,
        danger: base_pal.danger,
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
        inherits: None,
        color: ThemeColor::Rgba(b.color),
        border_color: ThemeColor::Rgba(b.border_color),
        border_width: b.border_width,
        radius: b.radius,
        padding: d.padding,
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
        inherits: None,
        color: ThemeColor::Rgba(if h.bubble.color.a > 0 {
            h.bubble.color
        } else {
            palette.surface_alt
        }),
        border_color: ThemeColor::Rgba(h.bubble.border.unwrap_or(palette.border)),
        border_width: h.bubble.border_width,
        radius: h.bubble.radius,
        padding: h.bubble.padding,
        frame: h.bubble.frame.clone(),
        shape: h.bubble.shape.clone(),
        shader_effects: Vec::new(),
        decor: Vec::new(),
    };

    let pill = if let Some(np) = &h.name_plate {
        SurfaceSpec {
            inherits: None,
            color: np.color,
            border_color: np.border_color.unwrap_or(ThemeColor::Border),
            border_width: np.border_width,
            radius: np.radius,
            padding: Edges::vh(np.padding[1], np.padding[0]),
            frame: None,
            shape: np.shape.clone(),
            shader_effects: Vec::new(),
            decor: Vec::new(),
        }
    } else {
        SurfaceSpec {
            inherits: None,
            color: ThemeColor::Rgba(if d.nameplate.color.a > 0 {
                d.nameplate.color
            } else {
                skin.color(skin.mention.fill)
            }),
            border_color: d.nameplate.border_color.unwrap_or(ThemeColor::Border),
            border_width: d.nameplate.border_width,
            radius: d.nameplate.radius,
            padding: Edges::vh(d.nameplate.padding[1], d.nameplate.padding[0]),
            frame: d.nameplate.frame.clone(),
            shape: d.nameplate.shape.clone(),
            shader_effects: Vec::new(),
            decor: Vec::new(),
        }
    };

    let panel = if let Some(hp) = &h.panel {
        SurfaceSpec {
            inherits: None,
            color: ThemeColor::Rgba(hp.color),
            border_color: hp.border_color.unwrap_or(ThemeColor::Border),
            border_width: hp.border_width,
            radius: hp.radius,
            padding: hp.padding,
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
        inherits: None,
        color: ThemeColor::SurfaceSubtle,
        border_color: ThemeColor::Rgba(Rgba8::TRANSPARENT),
        border_width: 0.0,
        radius: track_radius,
        padding: Edges::ZERO,
        frame: None,
        shape: ShapeSpec::default(),
        shader_effects: Vec::new(),
        decor: Vec::new(),
    };
    let fill = SurfaceSpec {
        color: ThemeColor::Accent,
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
        md: d.padding.top.clamp(4.0, 24.0),
        lg: d.padding.left.clamp(8.0, 32.0),
        xl: (d.padding.left * 1.4).clamp(12.0, 48.0),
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

/// Apply the two contextual nested defaults that differ from their inner type's
/// generic `Default`: `fonts.name.weight = 600` and `history.text.{size=18, line_height=1.45}`.
fn apply_contextual_defaults(table: &mut Table) {
    if let Some(Value::Table(fonts)) = table.get_mut("fonts")
        && let Some(Value::Table(name)) = fonts.get_mut("name")
    {
        name.entry("weight".to_owned())
            .or_insert_with(|| Value::Integer(600));
    }
    if let Some(Value::Table(history)) = table.get_mut("history")
        && let Some(Value::Table(text)) = history.get_mut("text")
    {
        text.entry("size".to_owned())
            .or_insert_with(|| Value::Float(18.0));
        text.entry("line_height".to_owned())
            .or_insert_with(|| Value::Float(1.45));
    }
}

fn to_table<T: serde::Serialize>(val: &T) -> Table {
    match Value::try_from(val) {
        Ok(Value::Table(t)) => t,
        _ => Table::new(),
    }
}

fn surface_role_key(role: &SurfaceRole) -> String {
    match role {
        SurfaceRole::Primary => "primary".into(),
        SurfaceRole::Card => "card".into(),
        SurfaceRole::Pill => "pill".into(),
        SurfaceRole::Panel => "panel".into(),
        SurfaceRole::Track => "track".into(),
        SurfaceRole::Fill => "fill".into(),
        SurfaceRole::Transparent => "transparent".into(),
        SurfaceRole::Custom(id) => format!("custom.{id}"),
    }
}

/// Expand `[design_system.surfaces.*].inherits` acyclically directly on TOML
/// tables, merging parent surfaces underneath child surfaces before deserializing.
fn resolve_design_system_table(
    base_ds: &DesignSystem,
    authored: &Table,
    diags: &mut Vec<SkinDiagnostic>,
) -> DesignSystem {
    let mut merged = to_table(base_ds);
    let mut authored_non_surfaces = authored.clone();
    let authored_surfaces = authored_non_surfaces
        .remove("surfaces")
        .and_then(|v| match v {
            Value::Table(t) => Some(t),
            _ => None,
        });
    deep_merge(&mut merged, &authored_non_surfaces);

    if let Some(auth_surfs) = authored_surfaces {
        let base_surfs = merged
            .get("surfaces")
            .and_then(Value::as_table)
            .cloned()
            .unwrap_or_default();
        let default_surf_tbl = to_table(&SurfaceSpec::default());

        let mut roles = vec![
            SurfaceRole::Primary,
            SurfaceRole::Card,
            SurfaceRole::Pill,
            SurfaceRole::Panel,
            SurfaceRole::Track,
            SurfaceRole::Fill,
        ];
        if let Some(Value::Table(custom)) = base_surfs.get("custom") {
            for name in custom.keys() {
                roles.push(SurfaceRole::Custom(name.clone()));
            }
        }
        if let Some(Value::Table(custom)) = auth_surfs.get("custom") {
            for name in custom.keys() {
                let role = SurfaceRole::Custom(name.clone());
                if !roles.contains(&role) {
                    roles.push(role);
                }
            }
        }

        fn lookup_surf<'a>(surfs: &'a Table, role: &SurfaceRole) -> Option<&'a Table> {
            match role {
                SurfaceRole::Primary => surfs.get("primary").and_then(Value::as_table),
                SurfaceRole::Card => surfs.get("card").and_then(Value::as_table),
                SurfaceRole::Pill => surfs.get("pill").and_then(Value::as_table),
                SurfaceRole::Panel => surfs.get("panel").and_then(Value::as_table),
                SurfaceRole::Track => surfs.get("track").and_then(Value::as_table),
                SurfaceRole::Fill => surfs.get("fill").and_then(Value::as_table),
                SurfaceRole::Custom(id) => surfs
                    .get("custom")
                    .and_then(Value::as_table)
                    .and_then(|c| c.get(id))
                    .and_then(Value::as_table),
                SurfaceRole::Transparent => None,
            }
        }

        #[derive(Clone)]
        enum State {
            Visiting,
            Done(Table),
        }

        fn resolve_role(
            role: &SurfaceRole,
            base_surfs: &Table,
            auth_surfs: &Table,
            default_surf: &Table,
            memo: &mut BTreeMap<SurfaceRole, State>,
            diags: &mut Vec<SkinDiagnostic>,
        ) -> Table {
            if let Some(state) = memo.get(role) {
                return match state {
                    State::Done(t) => t.clone(),
                    State::Visiting => default_surf.clone(),
                };
            }
            memo.insert(role.clone(), State::Visiting);
            let auth = lookup_surf(auth_surfs, role);
            let base = lookup_surf(base_surfs, role);
            let inherits_raw = auth
                .and_then(|t| t.get("inherits"))
                .or_else(|| base.and_then(|t| t.get("inherits")))
                .and_then(Value::as_str);

            let mut resolved = if let Some(parent_str) = inherits_raw {
                let field = format!("design_system.surfaces.{}.inherits", surface_role_key(role));
                match SurfaceRole::parse(parent_str) {
                    Err(e) => {
                        diags.push(SkinDiagnostic::error(field, e));
                        base.cloned().unwrap_or_else(|| default_surf.clone())
                    }
                    Ok(SurfaceRole::Transparent) => {
                        diags.push(SkinDiagnostic::error(
                            field,
                            "surface cannot inherit from `transparent`",
                        ));
                        base.cloned().unwrap_or_else(|| default_surf.clone())
                    }
                    Ok(parent_role) => {
                        if matches!(memo.get(&parent_role), Some(State::Visiting)) {
                            diags.push(SkinDiagnostic::error(
                                field,
                                format!(
                                    "surface inheritance cycle involving `{}`",
                                    parent_role.as_str()
                                ),
                            ));
                            base.cloned().unwrap_or_else(|| default_surf.clone())
                        } else if lookup_surf(base_surfs, &parent_role).is_none()
                            && lookup_surf(auth_surfs, &parent_role).is_none()
                        {
                            diags.push(SkinDiagnostic::error(
                                field,
                                format!("unknown surface role `{}`", parent_role.as_str()),
                            ));
                            base.cloned().unwrap_or_else(|| default_surf.clone())
                        } else {
                            let mut parent_tbl = resolve_role(
                                &parent_role,
                                base_surfs,
                                auth_surfs,
                                default_surf,
                                memo,
                                diags,
                            );
                            parent_tbl
                                .insert("inherits".into(), Value::String(parent_role.as_str()));
                            parent_tbl
                        }
                    }
                }
            } else {
                base.cloned().unwrap_or_else(|| default_surf.clone())
            };

            if let Some(a) = auth {
                deep_merge(&mut resolved, a);
            }
            memo.insert(role.clone(), State::Done(resolved.clone()));
            resolved
        }

        let mut memo = BTreeMap::new();
        let mut out_surfs = Table::new();
        let mut out_custom = Table::new();
        for role in roles {
            let tbl = resolve_role(
                &role,
                &base_surfs,
                &auth_surfs,
                &default_surf_tbl,
                &mut memo,
                diags,
            );
            match role {
                SurfaceRole::Primary => {
                    out_surfs.insert("primary".into(), Value::Table(tbl));
                }
                SurfaceRole::Card => {
                    out_surfs.insert("card".into(), Value::Table(tbl));
                }
                SurfaceRole::Pill => {
                    out_surfs.insert("pill".into(), Value::Table(tbl));
                }
                SurfaceRole::Panel => {
                    out_surfs.insert("panel".into(), Value::Table(tbl));
                }
                SurfaceRole::Track => {
                    out_surfs.insert("track".into(), Value::Table(tbl));
                }
                SurfaceRole::Fill => {
                    out_surfs.insert("fill".into(), Value::Table(tbl));
                }
                SurfaceRole::Custom(id) => {
                    out_custom.insert(id, Value::Table(tbl));
                }
                SurfaceRole::Transparent => {}
            }
        }
        if !out_custom.is_empty() {
            out_surfs.insert("custom".into(), Value::Table(out_custom));
        }
        merged.insert("surfaces".into(), Value::Table(out_surfs));
    }

    match Value::Table(merged).try_into::<DesignSystem>() {
        Ok(ds) => ds,
        Err(e) => {
            diags.push(SkinDiagnostic::error(
                "design_system",
                e.to_string().trim().to_owned(),
            ));
            base_ds.clone()
        }
    }
}

fn resolve_aligned_surface(
    ds: &DesignSystem,
    role: &SurfaceRole,
    field: &str,
    diags: &mut Vec<SkinDiagnostic>,
) -> Option<SurfaceSpec> {
    if *role == SurfaceRole::Transparent {
        return Some(SurfaceSpec {
            color: ThemeColor::Rgba(Rgba8::TRANSPARENT),
            border_color: ThemeColor::Rgba(Rgba8::TRANSPARENT),
            border_width: 0.0,
            radius: 0.0,
            padding: Edges::ZERO,
            ..SurfaceSpec::default()
        });
    }
    let resolved = ds.resolve_surface(role).cloned();
    if resolved.is_none() {
        diags.push(SkinDiagnostic::error(
            field.to_owned(),
            format!("unknown surface role `{}`", role.as_str()),
        ));
    }
    resolved
}

fn insert_shape_fields(dst: &mut Table, shape: &ShapeSpec) {
    if let Ok(Value::Table(st)) = Value::try_from(shape) {
        for (k, v) in st {
            dst.insert(k, v);
        }
    }
}

fn align_box_table(
    box_tbl: &mut Table,
    ds: &DesignSystem,
    field: &str,
    diags: &mut Vec<SkinDiagnostic>,
) -> Option<Edges> {
    let role_str = box_tbl.get("surface").and_then(Value::as_str)?;
    let role = match SurfaceRole::parse(role_str) {
        Ok(r) => r,
        Err(e) => {
            diags.push(SkinDiagnostic::error(field, e));
            return None;
        }
    };
    let surf = resolve_aligned_surface(ds, &role, field, diags)?;
    let mut base = Table::new();
    base.insert(
        "color".into(),
        Value::String(ds.resolve_color(surf.color).to_hex()),
    );
    base.insert(
        "border_color".into(),
        Value::String(ds.resolve_color(surf.border_color).to_hex()),
    );
    base.insert(
        "border_width".into(),
        Value::Float(f64::from(surf.border_width)),
    );
    base.insert("radius".into(), Value::Float(f64::from(surf.radius)));
    if let Some(frame) = &surf.frame
        && let Ok(v) = Value::try_from(frame)
    {
        base.insert("frame".into(), v);
    }
    insert_shape_fields(&mut base, &surf.shape);
    deep_merge(&mut base, box_tbl);
    *box_tbl = base;
    Some(surf.padding)
}

fn align_panel_table(panel_tbl: &mut Table, ds: &DesignSystem, diags: &mut Vec<SkinDiagnostic>) {
    let Some(role_str) = panel_tbl.get("surface").and_then(Value::as_str) else {
        return;
    };
    let role = match SurfaceRole::parse(role_str) {
        Ok(r) => r,
        Err(e) => {
            diags.push(SkinDiagnostic::error("history.panel.surface", e));
            return;
        }
    };
    let Some(surf) = resolve_aligned_surface(ds, &role, "history.panel.surface", diags) else {
        return;
    };
    let mut base = Table::new();
    base.insert(
        "color".into(),
        Value::String(ds.resolve_color(surf.color).to_hex()),
    );
    let border_c = ds.resolve_color(surf.border_color);
    if border_c.a > 0 || surf.border_width > 0.0 {
        base.insert("border_color".into(), Value::String(border_c.to_hex()));
    }
    base.insert(
        "border_width".into(),
        Value::Float(f64::from(surf.border_width)),
    );
    base.insert("radius".into(), Value::Float(f64::from(surf.radius)));
    if let Ok(v) = Value::try_from(surf.padding) {
        base.insert("padding".into(), v);
    }
    insert_shape_fields(&mut base, &surf.shape);
    deep_merge(&mut base, panel_tbl);
    *panel_tbl = base;
}

fn align_bubble_table(bubble_tbl: &mut Table, ds: &DesignSystem, diags: &mut Vec<SkinDiagnostic>) {
    let Some(role_str) = bubble_tbl.get("surface").and_then(Value::as_str) else {
        return;
    };
    let role = match SurfaceRole::parse(role_str) {
        Ok(r) => r,
        Err(e) => {
            diags.push(SkinDiagnostic::error("history.bubble.surface", e));
            return;
        }
    };
    let Some(surf) = resolve_aligned_surface(ds, &role, "history.bubble.surface", diags) else {
        return;
    };
    let mut base = Table::new();
    base.insert(
        "color".into(),
        Value::String(ds.resolve_color(surf.color).to_hex()),
    );
    let border_c = ds.resolve_color(surf.border_color);
    if border_c.a > 0 || surf.border_width > 0.0 {
        base.insert("border".into(), Value::String(border_c.to_hex()));
    }
    base.insert(
        "border_width".into(),
        Value::Float(f64::from(surf.border_width)),
    );
    base.insert("radius".into(), Value::Float(f64::from(surf.radius)));
    if let Ok(v) = Value::try_from(surf.padding) {
        base.insert("padding".into(), v);
    }
    if let Some(frame) = &surf.frame
        && let Ok(v) = Value::try_from(frame)
    {
        base.insert("frame".into(), v);
    }
    insert_shape_fields(&mut base, &surf.shape);
    deep_merge(&mut base, bubble_tbl);
    *bubble_tbl = base;
}

fn align_all_surface_tables(
    working: &mut Table,
    ds: &DesignSystem,
    diags: &mut Vec<SkinDiagnostic>,
) {
    if let Some(Value::Table(dialogue)) = working.get_mut("dialogue") {
        let padding_authored = dialogue.contains_key("padding");
        if let Some(Value::Table(box_tbl)) = dialogue.get_mut("box")
            && let Some(surf_pad) = align_box_table(box_tbl, ds, "dialogue.box.surface", diags)
            && !padding_authored
            && let Ok(v) = Value::try_from(surf_pad)
        {
            dialogue.insert("padding".into(), v);
        }
        if let Some(Value::Table(resp)) = dialogue.get_mut("responsive") {
            for bp in ["landscape", "portrait", "single_line"] {
                if let Some(Value::Table(layout)) = resp.get_mut(bp)
                    && let Some(Value::Table(box_tbl)) = layout.get_mut("box")
                {
                    align_box_table(
                        box_tbl,
                        ds,
                        &format!("dialogue.responsive.{bp}.box.surface"),
                        diags,
                    );
                }
            }
            if let Some(Value::Array(rules)) = resp.get_mut("rules") {
                for (i, rule) in rules.iter_mut().enumerate() {
                    if let Some(Value::Table(layout)) =
                        rule.as_table_mut().and_then(|r| r.get_mut("layout"))
                        && let Some(Value::Table(box_tbl)) = layout.get_mut("box")
                    {
                        align_box_table(
                            box_tbl,
                            ds,
                            &format!("dialogue.responsive.rules.{i}.layout.box.surface"),
                            diags,
                        );
                    }
                }
            }
        }
    }
    if let Some(Value::Table(history)) = working.get_mut("history") {
        if let Some(Value::Table(panel)) = history.get_mut("panel") {
            align_panel_table(panel, ds, diags);
        }
        if let Some(Value::Table(bubble)) = history.get_mut("bubble") {
            align_bubble_table(bubble, ds, diags);
        }
    }
}

fn apply_ds_options(ds: &mut DesignSystem, options: &SkinLoweringOptions) {
    if let Some(c) = options.name_color {
        ds.surfaces.pill.color = ThemeColor::Rgba(c);
        ds.surfaces.pill.shape.gradient = None;
    }
    if let Some(c) = options.box_color {
        ds.palette.surface = c;
        let primary = &mut ds.surfaces.primary;
        primary.color = ThemeColor::Rgba(c);
        primary.shape.gradient = None;
        primary.shape.material = None;
        primary.frame = None;
    }
    if let Some(c) = options.accent {
        ds.palette.accent = c;
    }
    let p = &options.display_text;
    if let Some(v) = p.text_size {
        ds.typography.body.size = v;
    }
    if let Some(v) = p.line_height {
        ds.typography.body.line_height = v;
    }
    if let Some(v) = p.text_color {
        ds.typography.body.color = ThemeColor::Rgba(v);
        ds.palette.text = v;
    }
}

fn apply_skin_options(
    skin: &mut Skin,
    options: &SkinLoweringOptions,
) -> (Option<f32>, Option<f32>, bool) {
    if let Some(c) = options.name_color {
        skin.dialogue.nameplate.color = c;
        skin.dialogue.nameplate.shape.gradient = None;
        skin.history.name_color = c;
    }
    if let Some(c) = options.box_color {
        skin.dialogue.box_.color = c;
        skin.dialogue.box_.shape.gradient = None;
        skin.dialogue.box_.shape.material = None;
        if skin.has_dialogue_artwork() {
            skin.dialogue.box_.frame = None;
            skin.dialogue
                .shader_effects
                .retain(|e| e.target != nanatype_pkg::ShaderTarget::Artwork);
        }
    }
    if let Some(c) = options.accent {
        skin.dialogue.continue_.color = c;
    }
    if let Some(overflow) = options.overflow {
        skin.dialogue.overflow = overflow;
    }
    if options.overflow_auto_ms.is_some() {
        skin.dialogue.overflow_auto_ms = options.overflow_auto_ms;
    }
    if options.single_line {
        skin.dialogue.overflow = Overflow::Ticker;
    }
    for (text, p) in [
        (&mut skin.dialogue.text, &options.display_text),
        (&mut skin.history.text, &options.history_text),
    ] {
        if let Some(f) = &p.font_family {
            text.font_family = Some(f.clone());
        }
        if let Some(v) = p.text_size {
            text.size = v;
        }
        if let Some(v) = p.line_height {
            text.line_height = v;
        }
        if let Some(v) = p.text_color {
            text.color = v;
        }
    }
    let name_scale = options.name_scale;
    if let Some(k) = name_scale {
        scale_nameplate(&mut skin.dialogue.nameplate, k);
    }
    let speaker_decor_hidden = options.name_visible == Some(false);
    if speaker_decor_hidden {
        skin.dialogue.nameplate.visible = false;
    }
    let decor_scale = options.decor_scale;
    if let Some(k) = decor_scale
        && skin.dialogue.responsive.is_none()
    {
        skin.dialogue
            .decor
            .iter_mut()
            .for_each(|d| scale_decor(d, k));
    }
    (decor_scale, name_scale, speaker_decor_hidden)
}

/// The name plate `k` times its size: its text, padding, corners, borders,
/// shadows, and its distance from the corner it hangs on.
pub fn scale_nameplate(p: &mut NameplateSpec, k: f32) {
    p.size *= k;
    p.radius *= k;
    p.border_width *= k;
    for v in p.padding.iter_mut().chain(&mut p.offset) {
        *v *= k;
    }
    if let Some(frame) = &mut p.frame {
        frame.scale *= k;
    }
    if let Some(stroke) = &mut p.stroke {
        stroke.width *= k;
    }
    if let Some(shadow) = &mut p.text_shadow {
        shadow.dx *= k;
        shadow.dy *= k;
        shadow.blur *= k;
    }
    if let Some(typo) = &mut p.typography {
        typo.letter_spacing *= k;
    }
    scale_shape(&mut p.shape, k);
}

fn scale_decor(d: &mut DecorSpec, k: f32) {
    if d.inset.is_some() {
        return;
    }
    for len in &mut d.size {
        *len = match *len {
            Len::Px(v) => Len::Px(v * k),
            Len::Percent(v) => Len::Percent(v * k),
        };
    }
    for v in &mut d.offset {
        *v *= k;
    }
    d.radius *= k;
    d.border_width *= k;
    d.text_size *= k;
    scale_shape(&mut d.shape, k);
}

fn scale_shape(shape: &mut ShapeSpec, k: f32) {
    for v in shape.radii.iter_mut().flatten() {
        *v *= k;
    }
    for v in shape.border_widths.iter_mut().flatten() {
        *v *= k;
    }
    for shadow in &mut shape.shadows {
        shadow.dx *= k;
        shadow.dy *= k;
        shadow.blur *= k;
        shadow.spread *= k;
    }
}

/// Resolve `[skin.kit]` imports and `[components.*]` table overrides directly
/// against `ds` using TOML deep-merge (zero `*Patch` mirror structs).
fn resolve_components_from_tables(
    ds: &DesignSystem,
    skin_kit: Option<&SkinKitConfig>,
    inherited_kit_imports: &[KitComponent],
    external_kit_imports: &BTreeMap<KitComponent, KitComponentStyle>,
    components_tbl: Option<&Table>,
    diags: &mut Vec<SkinDiagnostic>,
) -> (
    BTreeMap<KitComponent, KitComponentStyle>,
    BTreeMap<KitComponent, KitComponentStyle>,
) {
    let mut provided = BTreeMap::new();

    for &comp in inherited_kit_imports {
        let style = external_kit_imports
            .get(&comp)
            .cloned()
            .unwrap_or_else(|| resolve_base_kit_component(ds, comp));
        provided.insert(comp, style);
    }

    if let Some(cfg) = skin_kit {
        let is_external = cfg
            .import_from
            .as_deref()
            .is_some_and(|s| s != BASE_KIT_SOURCE);
        for &comp in &cfg.import {
            if is_external {
                if let Some(style) = external_kit_imports.get(&comp) {
                    provided.insert(comp, style.clone());
                }
            } else {
                provided
                    .entry(comp)
                    .or_insert_with(|| resolve_base_kit_component(ds, comp));
            }
        }
    }

    let mut explicit_overrides = BTreeMap::new();
    if let Some(tbl) = components_tbl {
        for (key, value) in tbl {
            let Some(comp) = KitComponent::from_snake_case(key) else {
                diags.push(SkinDiagnostic::error(
                    format!("components.{key}"),
                    format!("unknown or non-snake_case Skin Kit component `{key}`"),
                ));
                continue;
            };
            let Value::Table(comp_over) = value else {
                diags.push(SkinDiagnostic::error(
                    format!("components.{key}"),
                    format!("`[components.{key}]` must be a table"),
                ));
                continue;
            };
            let base_style = provided
                .get(&comp)
                .cloned()
                .unwrap_or_else(|| resolve_base_kit_component(ds, comp));
            let mut merged = to_table(&base_style);
            deep_merge(&mut merged, comp_over);
            match Value::Table(merged).try_into::<KitComponentStyle>() {
                Ok(style) => {
                    provided.insert(comp, style.clone());
                    explicit_overrides.insert(comp, style);
                }
                Err(e) => {
                    diags.push(SkinDiagnostic::error(
                        format!("components.{key}"),
                        e.to_string().trim().to_owned(),
                    ));
                }
            }
        }
    }

    (provided, explicit_overrides)
}

/// Core Stage 2 pure lowering from a merged raw TOML table into typed [`Skin`] +
/// resolved Skin Kit components.
#[allow(clippy::too_many_arguments)]
pub(crate) fn lower_table(
    raw_table: &Table,
    param_sites: &[ParamSite],
    param_values: &BTreeMap<String, Resolved>,
    skin_kit: Option<SkinKitConfig>,
    inherited_kit_imports: &[KitComponent],
    external_kit_imports: &BTreeMap<KitComponent, KitComponentStyle>,
    options: &SkinLoweringOptions,
    diags: &mut Vec<SkinDiagnostic>,
) -> Result<LoweredResult, String> {
    let mut working = raw_table.clone();
    substitute_into_table(&mut working, param_sites, param_values)?;
    apply_contextual_defaults(&mut working);

    let authored_ds = working.remove("design_system").and_then(|v| match v {
        Value::Table(t) => Some(t),
        _ => None,
    });
    working.remove("skin");
    let components_tbl = working.remove("components").and_then(|v| match v {
        Value::Table(t) => Some(t),
        _ => None,
    });

    // Preliminary parse to compute derived fallback DesignSystem when needed.
    let prelim: Skin = Value::Table(working.clone())
        .try_into()
        .map_err(|e: toml::de::Error| e.to_string().trim().to_owned())?;
    let derived_ds = lower_design_system(&prelim);

    let has_explicit_design_system = authored_ds.is_some();
    let mut ds = match &authored_ds {
        Some(ds_tbl) => resolve_design_system_table(&derived_ds, ds_tbl, diags),
        None => derived_ds,
    };

    if has_explicit_design_system && options.has_visual_overrides() {
        apply_ds_options(&mut ds, options);
    }

    align_all_surface_tables(&mut working, &ds, diags);

    let mut skin: Skin = Value::Table(working)
        .try_into()
        .map_err(|e: toml::de::Error| e.to_string().trim().to_owned())?;
    skin.design_system = Arc::new(ds);
    skin.skin_kit = skin_kit;

    let (decor_scale, name_scale, speaker_decor_hidden) = apply_skin_options(&mut skin, options);

    if !has_explicit_design_system && options.has_visual_overrides() {
        rebuild_derived_design_system(&mut skin, options);
    }

    let (provided_components, explicit_components) = resolve_components_from_tables(
        &skin.design_system,
        skin.skin_kit.as_ref(),
        inherited_kit_imports,
        external_kit_imports,
        components_tbl.as_ref(),
        diags,
    );
    skin.components = explicit_components;

    Ok(LoweredResult {
        skin,
        has_explicit_design_system,
        provided_components,
        decor_scale,
        name_scale,
        speaker_decor_hidden,
    })
}

/// Pure Stage 2 lowering entry point for runtime param changes, overrides, and
/// personalization. Re-lowers from `prepared.raw_table` in ONE pass without
/// recompiling shaders or mutating `prepared`.
pub fn lower_skin(
    prepared: &PreparedSkin,
    options: &SkinLoweringOptions,
    app_version: &str,
) -> (PreparedSkin, Vec<SkinDiagnostic>) {
    let mut diagnostics = Vec::new();
    let resolved_params = match &options.params {
        Some(raw) if !prepared.params.is_empty() => coerce_values(prepared, raw, &mut diagnostics),
        _ => (*prepared.param_values).clone(),
    };

    let params_changed = *prepared.param_values != resolved_params;
    if !params_changed && !options.has_visual_overrides() {
        return (prepared.clone(), diagnostics);
    }

    if let Some(raw_table) = &prepared.raw_table {
        let mut lower_diags = Vec::new();
        match lower_table(
            raw_table,
            &prepared.param_sites,
            &resolved_params,
            prepared.skin_kit.clone(),
            &prepared.inherited_kit_imports,
            &prepared.external_kit_imports,
            options,
            &mut lower_diags,
        ) {
            Ok(lowered) => {
                let candidate = PreparedSkin {
                    skin: lowered.skin,
                    raw_table: prepared.raw_table.clone(),
                    param_sites: prepared.param_sites.clone(),
                    param_values: Arc::new(resolved_params),
                    has_explicit_design_system: lowered.has_explicit_design_system,
                    shader_programs: prepared.shader_programs.clone(),
                    material_programs: prepared.material_programs.clone(),
                    material_bindings: prepared.material_bindings.clone(),
                    templates: prepared.templates.clone(),
                    provided_components: Arc::new(lowered.provided_components),
                    external_kit_imports: prepared.external_kit_imports.clone(),
                    inherited_kit_imports: prepared.inherited_kit_imports.clone(),
                    decor_indices: Vec::new(),
                    decor_scale: lowered.decor_scale,
                    name_scale: lowered.name_scale,
                    speaker_decor_hidden: lowered.speaker_decor_hidden,
                };
                if params_changed {
                    let mut errors = lower_diags;
                    validate_values(&candidate, app_version, &mut errors);
                    errors.retain(|d| d.severity == Severity::Error);
                    if !errors.is_empty() {
                        diagnostics.extend(errors.into_iter().map(|d| {
                            SkinDiagnostic::warning(
                                d.field,
                                format!("{}; params ignored", d.message),
                            )
                        }));
                        // Retry with defaults if only params failed while still applying visual overrides.
                        if options.has_visual_overrides() {
                            let mut no_param_opts = options.clone();
                            no_param_opts.params = None;
                            let (fallback, _) = lower_skin(prepared, &no_param_opts, app_version);
                            return (fallback, diagnostics);
                        }
                        return (prepared.clone(), diagnostics);
                    }
                }
                return (candidate, diagnostics);
            }
            Err(e) => {
                diagnostics.push(SkinDiagnostic::warning("params", e));
                return (prepared.clone(), diagnostics);
            }
        }
    }

    // In-memory PreparedSkin without a raw_table (e.g. constructed from `Skin::default()` in tests).
    let mut out = prepared.clone();
    let (decor_scale, name_scale, speaker_decor_hidden) =
        apply_skin_options(&mut out.skin, options);
    out.decor_scale = decor_scale;
    out.name_scale = name_scale;
    out.speaker_decor_hidden = speaker_decor_hidden;
    apply_design_system_overrides(&mut out.skin, out.has_explicit_design_system, options);
    (out, diagnostics)
}

fn rebuild_derived_design_system(skin: &mut Skin, options: &SkinLoweringOptions) {
    let mut rebuilt = lower_design_system(skin);
    if let Some(c) = options.accent {
        rebuilt.palette.accent = c;
        rebuilt.palette.text_on_accent = contrasting_text(c);
    }
    skin.design_system = Arc::new(rebuilt);
}

fn apply_design_system_overrides(
    skin: &mut Skin,
    has_explicit_design_system: bool,
    options: &SkinLoweringOptions,
) {
    if !options.has_visual_overrides() {
        return;
    }
    if has_explicit_design_system {
        apply_ds_options(skin.design_system_mut(), options);
    } else {
        rebuild_derived_design_system(skin, options);
    }
}

#[cfg(test)]
mod tests {
    use crate::template::{
        LegacyHostStageKind, TEMPLATE_DANMAKU, TEMPLATE_DIALOGUE, TEMPLATE_HISTORY,
        TEMPLATE_LYRICS, TEMPLATE_NOW_PLAYING, validate_template,
    };
    use crate::{SkinRegistry, resolve_template};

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

            let np = resolve_template(TEMPLATE_NOW_PLAYING, skin, None).unwrap();
            assert_eq!(np.id, TEMPLATE_NOW_PLAYING);
            assert_eq!(np.design_system.palette.accent, skin.palette().accent);

            let lyr = resolve_template(TEMPLATE_LYRICS, skin, None).unwrap();
            assert_eq!(lyr.id, TEMPLATE_LYRICS);
            assert_eq!(lyr.design_system.palette.text, skin.dialogue.text.color);

            let dialogue = resolve_template(TEMPLATE_DIALOGUE, skin, None).unwrap();
            assert!(!dialogue.from_skin_override, "{}", entry.id);
            assert!(dialogue.spec.used_components.is_empty(), "{}", entry.id);
            assert!(
                dialogue
                    .spec
                    .uses_legacy_host_stage(LegacyHostStageKind::Dialogue),
                "{}",
                entry.id
            );
            for id in [TEMPLATE_HISTORY, TEMPLATE_DANMAKU] {
                let log = resolve_template(id, skin, None).unwrap();
                assert!(!log.from_skin_override, "{}: {id}", entry.id);
                assert!(log.spec.used_components.is_empty(), "{}: {id}", entry.id);
                assert!(
                    log.spec.uses_legacy_host_stage(LegacyHostStageKind::Log),
                    "{}: {id}",
                    entry.id
                );
            }
        }
    }

    #[test]
    fn surface_alignment_and_param_cascade_resolve_in_one_pass() {
        let files = crate::MemoryFiles::new(&[
            (
                "package.toml",
                br#"
format = 1
schema = 6
id = "user.surface_aligned"
version = "1.0.0"
capabilities = ["skin"]
"#,
            ),
            (
                "skin.toml",
                br##"
[meta]
schema = 6
id = "user.surface_aligned"
version = "1.0.0"

[params.bg]
type = "color"
default = "#111827ee"
alpha = true

[design_system.palette]
appearance = "dark"
surface = { param = "bg" }
border = "#38bdf899"

[design_system.surfaces.primary]
color = "surface"
border_color = "border"
border_width = 2
radius = 18
padding = [26, 20]

[design_system.surfaces.panel]
inherits = "primary"
radius = 12

[design_system.surfaces.card]
inherits = "primary"
radius = 10
padding = [14, 12]

[dialogue.box]
surface = "primary"
radius = 6

[history.panel]
surface = "panel"

[history.bubble]
surface = "card"
"##,
            ),
        ]);
        let loaded = crate::load(
            std::sync::Arc::new(files),
            crate::SkinOrigin::Builtin,
            &(),
            "0.1.0",
        )
        .unwrap();
        let skin = &loaded.skin;
        assert_eq!(
            skin.dialogue.box_.color,
            nanatype_model::Rgba8::rgba(0x11, 0x18, 0x27, 0xee)
        );
        assert_eq!(skin.dialogue.box_.radius, 6.0);
        assert_eq!(skin.dialogue.padding, crate::Edges::vh(26.0, 20.0));
        assert_eq!(skin.history.panel.as_ref().unwrap().radius, 12.0);
        assert_eq!(skin.history.bubble.radius, 10.0);
        assert_eq!(skin.history.bubble.padding, crate::Edges::vh(14.0, 12.0));

        // Changing param `bg` cascades through palette -> surfaces.primary -> panel/card -> box/panel/bubble!
        let (updated, diags) = crate::resolve_params(
            skin,
            &std::collections::BTreeMap::from([(
                "bg".into(),
                nanatype_model::ParamValue::Text("#223344ff".into()),
            )]),
            "0.1.0",
        );
        assert!(diags.is_empty(), "{diags:?}");
        let expected = nanatype_model::Rgba8::rgba(0x22, 0x33, 0x44, 0xff);
        assert_eq!(updated.palette().surface, expected);
        assert_eq!(updated.dialogue.box_.color, expected);
        assert_eq!(updated.history.panel.as_ref().unwrap().color, expected);
        assert_eq!(updated.history.bubble.color, expected);
    }
}
