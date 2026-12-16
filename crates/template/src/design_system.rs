//! Universal Visual Design System for NanaType Schema 5 skins.
//!
//! Decouples a skin's visual tokens (palette, typography roles, surface roles,
//! spacing, and motion) from any specific scene template (dialogue, history,
//! lyrics, now_playing, or third-party templates).

use std::collections::BTreeMap;
use std::fmt;

use nanatype_model::{EntranceKind, Rgba8};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::style::{
    Appearance, BorderStyleSpec, ColorRef, ColorRole, ContourPreset, DecorSpec, FileKind, FontRole,
    GradientSpec, NineSlice, ShadowSpec, ShapeSpec, TextAlign, TextShadowSpec, TextStrokeSpec,
    check_borders, check_decor, check_shape,
};
use nanatype_pkg::{ShaderEffect, SkinDiagnostic};

pub const MAX_CUSTOM_SURFACES: usize = 16;
pub const MAX_CUSTOM_TEXT_STYLES: usize = 16;

/// Semantic or literal colour reference used throughout the universal design
/// system and scene templates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeColor {
    Rgba(Rgba8),
    Legacy(ColorRole),
    Surface,
    SurfaceAlt,
    SurfaceSubtle,
    TextMuted,
    TextOnAccent,
    Success,
    Warning,
    Danger,
    DynamicCoverAccent,
}

impl ThemeColor {
    pub fn parse(text: &str) -> Option<Self> {
        let trimmed = text.trim();
        match trimmed {
            "surface" => Some(Self::Surface),
            "surface_alt" => Some(Self::SurfaceAlt),
            "surface_subtle" => Some(Self::SurfaceSubtle),
            "text_muted" => Some(Self::TextMuted),
            "text_on_accent" => Some(Self::TextOnAccent),
            "success" => Some(Self::Success),
            "warning" => Some(Self::Warning),
            "danger" => Some(Self::Danger),
            "dynamic_cover_accent" => Some(Self::DynamicCoverAccent),
            _ => {
                if let Some(role) = ColorRole::parse(trimmed) {
                    Some(Self::Legacy(role))
                } else {
                    trimmed.parse::<Rgba8>().ok().map(Self::Rgba)
                }
            }
        }
    }

    pub fn as_token(&self) -> Option<&'static str> {
        match self {
            Self::Rgba(_) => None,
            Self::Legacy(r) => Some(r.name()),
            Self::Surface => Some("surface"),
            Self::SurfaceAlt => Some("surface_alt"),
            Self::SurfaceSubtle => Some("surface_subtle"),
            Self::TextMuted => Some("text_muted"),
            Self::TextOnAccent => Some("text_on_accent"),
            Self::Success => Some("success"),
            Self::Warning => Some("warning"),
            Self::Danger => Some("danger"),
            Self::DynamicCoverAccent => Some("dynamic_cover_accent"),
        }
    }
}

impl Default for ThemeColor {
    fn default() -> Self {
        Self::Legacy(ColorRole::Text)
    }
}

impl From<Rgba8> for ThemeColor {
    fn from(c: Rgba8) -> Self {
        Self::Rgba(c)
    }
}

impl From<ColorRef> for ThemeColor {
    fn from(c: ColorRef) -> Self {
        match c {
            ColorRef::Rgba(rgba) => Self::Rgba(rgba),
            ColorRef::Role(role) => Self::Legacy(role),
        }
    }
}

impl fmt::Display for ThemeColor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.as_token() {
            Some(tok) => f.write_str(tok),
            None => match self {
                Self::Rgba(c) => write!(f, "{}", c.to_hex()),
                _ => unreachable!(),
            },
        }
    }
}

impl Serialize for ThemeColor {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self.as_token() {
            Some(tok) => serializer.serialize_str(tok),
            None => match self {
                Self::Rgba(c) => c.serialize(serializer),
                _ => unreachable!(),
            },
        }
    }
}

impl<'de> Deserialize<'de> for ThemeColor {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::parse(&text).ok_or_else(|| {
            serde::de::Error::custom(format!(
                "invalid theme colour `{text}`: use #rrggbb(aa) or a semantic colour role"
            ))
        })
    }
}

/// Named surface role in the universal design system.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum SurfaceRole {
    #[default]
    Primary,
    Card,
    Pill,
    Panel,
    Track,
    Fill,
    Transparent,
    Custom(String),
}

impl SurfaceRole {
    pub fn parse(raw: &str) -> Result<Self, String> {
        let trimmed = raw.trim();
        match trimmed {
            "primary" => Ok(Self::Primary),
            "card" => Ok(Self::Card),
            "pill" => Ok(Self::Pill),
            "panel" => Ok(Self::Panel),
            "track" => Ok(Self::Track),
            "fill" => Ok(Self::Fill),
            "transparent" => Ok(Self::Transparent),
            _ => {
                let id = trimmed
                    .strip_prefix("custom:")
                    .ok_or_else(|| format!("unknown surface role `{raw}`"))?;
                if !valid_role_id(id) {
                    return Err(format!("invalid custom surface role id `{id}`"));
                }
                Ok(Self::Custom(id.to_owned()))
            }
        }
    }

    pub fn as_str(&self) -> String {
        match self {
            Self::Primary => "primary".into(),
            Self::Card => "card".into(),
            Self::Pill => "pill".into(),
            Self::Panel => "panel".into(),
            Self::Track => "track".into(),
            Self::Fill => "fill".into(),
            Self::Transparent => "transparent".into(),
            Self::Custom(id) => format!("custom:{id}"),
        }
    }
}

impl Serialize for SurfaceRole {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.as_str())
    }
}

impl<'de> Deserialize<'de> for SurfaceRole {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::parse(&text).map_err(serde::de::Error::custom)
    }
}

/// Named typography role in the universal design system.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum TextRole {
    #[default]
    Body,
    Heading,
    Caption,
    Meta,
    Custom(String),
}

impl TextRole {
    pub fn parse(raw: &str) -> Result<Self, String> {
        let trimmed = raw.trim();
        match trimmed {
            "body" => Ok(Self::Body),
            "heading" => Ok(Self::Heading),
            "caption" => Ok(Self::Caption),
            "meta" => Ok(Self::Meta),
            _ => {
                let id = trimmed
                    .strip_prefix("custom:")
                    .ok_or_else(|| format!("unknown text role `{raw}`"))?;
                if !valid_role_id(id) {
                    return Err(format!("invalid custom text role id `{id}`"));
                }
                Ok(Self::Custom(id.to_owned()))
            }
        }
    }

    pub fn as_str(&self) -> String {
        match self {
            Self::Body => "body".into(),
            Self::Heading => "heading".into(),
            Self::Caption => "caption".into(),
            Self::Meta => "meta".into(),
            Self::Custom(id) => format!("custom:{id}"),
        }
    }
}

impl Serialize for TextRole {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.as_str())
    }
}

impl<'de> Deserialize<'de> for TextRole {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::parse(&text).map_err(serde::de::Error::custom)
    }
}

pub fn valid_role_id(id: &str) -> bool {
    (1..=32).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
}

/// Core semantic palette tokens.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PaletteSpec {
    pub appearance: Appearance,
    pub accent: Rgba8,
    pub surface: Rgba8,
    pub surface_alt: Rgba8,
    pub surface_subtle: Rgba8,
    pub border: Rgba8,
    pub text: Rgba8,
    pub text_muted: Rgba8,
    pub text_on_accent: Rgba8,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub success: Option<Rgba8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warning: Option<Rgba8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub danger: Option<Rgba8>,
}

impl Default for PaletteSpec {
    fn default() -> Self {
        Self {
            appearance: Appearance::Light,
            accent: Rgba8::rgb(64, 158, 255),
            surface: Rgba8::rgba(255, 255, 255, 240),
            surface_alt: Rgba8::rgba(245, 247, 250, 235),
            surface_subtle: Rgba8::rgba(235, 238, 245, 200),
            border: Rgba8::rgba(210, 218, 230, 220),
            text: Rgba8::rgb(24, 28, 36),
            text_muted: Rgba8::rgb(104, 112, 126),
            text_on_accent: Rgba8::WHITE,
            success: None,
            warning: None,
            danger: None,
        }
    }
}

/// Reusable text styling token.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TextStyleSpec {
    pub font: FontRole,
    pub color: ThemeColor,
    pub size: f32,
    pub line_height: f32,
    pub letter_spacing: f32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub align: Option<TextAlign>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stroke: Option<TextStrokeSpec>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shadow: Option<TextShadowSpec>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub material: Option<String>,
    pub opacity: f32,
}

impl Default for TextStyleSpec {
    fn default() -> Self {
        Self {
            font: FontRole::Body,
            color: ThemeColor::Legacy(ColorRole::Text),
            size: 18.0,
            line_height: 1.4,
            letter_spacing: 0.0,
            align: None,
            stroke: None,
            shadow: None,
            material: None,
            opacity: 1.0,
        }
    }
}

/// Reusable surface styling token (fill, borders, shadows, nine-slice, shaders,
/// and decorations).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SurfaceSpec {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inherits: Option<SurfaceRole>,
    pub color: ThemeColor,
    pub border_color: ThemeColor,
    pub border_width: f32,
    pub radius: f32,
    pub padding: [f32; 4],
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inner_border_color: Option<ThemeColor>,
    pub inner_border_width: f32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub glow: Option<ThemeColor>,
    pub glow_blur: f32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shadow: Option<TextShadowSpec>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub frame: Option<NineSlice>,
    #[serde(flatten)]
    pub shape: ShapeSpec,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub shader_effects: Vec<ShaderEffect>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub decor: Vec<DecorSpec>,
}

impl Default for SurfaceSpec {
    fn default() -> Self {
        Self {
            inherits: None,
            color: ThemeColor::Surface,
            border_color: ThemeColor::Legacy(ColorRole::Border),
            border_width: 0.0,
            radius: 12.0,
            padding: [16.0, 12.0, 16.0, 12.0],
            inner_border_color: None,
            inner_border_width: 0.0,
            glow: None,
            glow_blur: 12.0,
            shadow: None,
            frame: None,
            shape: ShapeSpec::default(),
            shader_effects: Vec::new(),
            decor: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TypographyRoles {
    pub body: TextStyleSpec,
    pub heading: TextStyleSpec,
    pub caption: TextStyleSpec,
    pub meta: TextStyleSpec,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub custom: BTreeMap<String, TextStyleSpec>,
}

impl Default for TypographyRoles {
    fn default() -> Self {
        Self {
            body: TextStyleSpec {
                font: FontRole::Body,
                color: ThemeColor::Legacy(ColorRole::Text),
                size: 24.0,
                line_height: 1.4,
                ..TextStyleSpec::default()
            },
            heading: TextStyleSpec {
                font: FontRole::Name,
                color: ThemeColor::Legacy(ColorRole::Text),
                size: 18.0,
                line_height: 1.3,
                ..TextStyleSpec::default()
            },
            caption: TextStyleSpec {
                font: FontRole::Body,
                color: ThemeColor::TextMuted,
                size: 14.0,
                line_height: 1.35,
                ..TextStyleSpec::default()
            },
            meta: TextStyleSpec {
                font: FontRole::Accent,
                color: ThemeColor::TextMuted,
                size: 12.0,
                line_height: 1.25,
                ..TextStyleSpec::default()
            },
            custom: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SurfaceRoles {
    pub primary: SurfaceSpec,
    pub card: SurfaceSpec,
    pub pill: SurfaceSpec,
    pub panel: SurfaceSpec,
    pub track: SurfaceSpec,
    pub fill: SurfaceSpec,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub custom: BTreeMap<String, SurfaceSpec>,
}

impl Default for SurfaceRoles {
    fn default() -> Self {
        Self {
            primary: SurfaceSpec::default(),
            card: SurfaceSpec {
                color: ThemeColor::SurfaceAlt,
                radius: 10.0,
                padding: [12.0, 10.0, 12.0, 10.0],
                ..SurfaceSpec::default()
            },
            pill: SurfaceSpec {
                color: ThemeColor::Legacy(ColorRole::Name),
                radius: 999.0,
                padding: [10.0, 4.0, 10.0, 4.0],
                ..SurfaceSpec::default()
            },
            panel: SurfaceSpec {
                color: ThemeColor::SurfaceAlt,
                radius: 14.0,
                padding: [14.0, 14.0, 14.0, 14.0],
                ..SurfaceSpec::default()
            },
            track: SurfaceSpec {
                color: ThemeColor::SurfaceSubtle,
                border_width: 0.0,
                radius: 999.0,
                padding: [0.0; 4],
                ..SurfaceSpec::default()
            },
            fill: SurfaceSpec {
                color: ThemeColor::Legacy(ColorRole::Accent),
                border_width: 0.0,
                radius: 999.0,
                padding: [0.0; 4],
                ..SurfaceSpec::default()
            },
            custom: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SpacingTokens {
    pub xs: f32,
    pub sm: f32,
    pub md: f32,
    pub lg: f32,
    pub xl: f32,
    pub radius_sm: f32,
    pub radius_md: f32,
    pub radius_lg: f32,
}

impl Default for SpacingTokens {
    fn default() -> Self {
        Self {
            xs: 4.0,
            sm: 8.0,
            md: 12.0,
            lg: 16.0,
            xl: 24.0,
            radius_sm: 6.0,
            radius_md: 12.0,
            radius_lg: 18.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MotionTokens {
    pub entrance: EntranceKind,
    pub entrance_ms: u32,
    pub transition_ms: u32,
}

impl Default for MotionTokens {
    fn default() -> Self {
        Self {
            entrance: EntranceKind::Fade,
            entrance_ms: 180,
            transition_ms: 220,
        }
    }
}

/// Complete universal visual design system for a skin.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct DesignSystem {
    pub palette: PaletteSpec,
    pub typography: TypographyRoles,
    pub surfaces: SurfaceRoles,
    pub spacing: SpacingTokens,
    pub motion: MotionTokens,
}

impl DesignSystem {
    pub fn resolve_color(&self, c: ThemeColor) -> Rgba8 {
        self.resolve_color_with_dynamic(c, None, None)
    }

    pub fn resolve_color_with_dynamic(
        &self,
        c: ThemeColor,
        dynamic_accent: Option<Rgba8>,
        nameplate_fallback: Option<(Rgba8, Rgba8)>,
    ) -> Rgba8 {
        match c {
            ThemeColor::Rgba(rgba) => rgba,
            ThemeColor::Legacy(role) => match role {
                ColorRole::Box => self.palette.surface,
                ColorRole::Border => self.palette.border,
                ColorRole::Accent => self.palette.accent,
                ColorRole::Text => self.palette.text,
                ColorRole::Name => nameplate_fallback
                    .map(|(color, _)| color)
                    .unwrap_or(self.palette.accent),
                ColorRole::NameText => nameplate_fallback
                    .map(|(_, text_color)| text_color)
                    .unwrap_or(self.palette.text_on_accent),
            },
            ThemeColor::Surface => self.palette.surface,
            ThemeColor::SurfaceAlt => self.palette.surface_alt,
            ThemeColor::SurfaceSubtle => self.palette.surface_subtle,
            ThemeColor::TextMuted => self.palette.text_muted,
            ThemeColor::TextOnAccent => self.palette.text_on_accent,
            ThemeColor::Success => self.palette.success.unwrap_or(Rgba8::rgb(46, 174, 96)),
            ThemeColor::Warning => self.palette.warning.unwrap_or(Rgba8::rgb(230, 162, 60)),
            ThemeColor::Danger => self.palette.danger.unwrap_or(Rgba8::rgb(220, 76, 76)),
            ThemeColor::DynamicCoverAccent => dynamic_accent.unwrap_or(self.palette.accent),
        }
    }

    pub fn resolve_surface(&self, role: &SurfaceRole) -> Option<&SurfaceSpec> {
        match role {
            SurfaceRole::Primary => Some(&self.surfaces.primary),
            SurfaceRole::Card => Some(&self.surfaces.card),
            SurfaceRole::Pill => Some(&self.surfaces.pill),
            SurfaceRole::Panel => Some(&self.surfaces.panel),
            SurfaceRole::Track => Some(&self.surfaces.track),
            SurfaceRole::Fill => Some(&self.surfaces.fill),
            SurfaceRole::Transparent => None,
            SurfaceRole::Custom(id) => self.surfaces.custom.get(id),
        }
    }

    pub fn resolve_text_style(&self, role: &TextRole) -> Option<&TextStyleSpec> {
        match role {
            TextRole::Body => Some(&self.typography.body),
            TextRole::Heading => Some(&self.typography.heading),
            TextRole::Caption => Some(&self.typography.caption),
            TextRole::Meta => Some(&self.typography.meta),
            TextRole::Custom(id) => self.typography.custom.get(id),
        }
    }

    pub fn all_surfaces(&self) -> impl Iterator<Item = (&str, &SurfaceSpec)> {
        [
            ("primary", &self.surfaces.primary),
            ("card", &self.surfaces.card),
            ("pill", &self.surfaces.pill),
            ("panel", &self.surfaces.panel),
            ("track", &self.surfaces.track),
            ("fill", &self.surfaces.fill),
        ]
        .into_iter()
        .chain(self.surfaces.custom.iter().map(|(k, v)| (k.as_str(), v)))
    }

    pub fn all_text_styles(&self) -> impl Iterator<Item = (&str, &TextStyleSpec)> {
        [
            ("body", &self.typography.body),
            ("heading", &self.typography.heading),
            ("caption", &self.typography.caption),
            ("meta", &self.typography.meta),
        ]
        .into_iter()
        .chain(self.typography.custom.iter().map(|(k, v)| (k.as_str(), v)))
    }

    pub fn referenced_files(&self) -> Vec<(&'static str, &str, FileKind)> {
        let mut out = Vec::new();
        for (_, surf) in self.all_surfaces() {
            if let Some(frame) = &surf.frame {
                out.push((
                    "design_system.surfaces.frame",
                    frame.image.as_str(),
                    FileKind::NineSlice(frame.slice),
                ));
            }
            for dec in &surf.decor {
                if let Some(image) = &dec.image {
                    out.push((
                        "design_system.surfaces.decor.image",
                        image.as_str(),
                        FileKind::Image,
                    ));
                }
            }
        }
        out
    }

    pub fn material_references(&self) -> Vec<(&'static str, &str)> {
        let mut refs = Vec::new();
        for (_, ts) in self.all_text_styles() {
            if let Some(m) = &ts.material {
                refs.push(("design_system.typography.material", m.as_str()));
            }
        }
        for (_, surf) in self.all_surfaces() {
            if let Some(m) = &surf.shape.material {
                refs.push(("design_system.surfaces.material", m.as_str()));
            }
            if let Some(m) = &surf.shape.border_material {
                refs.push(("design_system.surfaces.border_material", m.as_str()));
            }
            for dec in &surf.decor {
                if let Some(m) = &dec.shape.material {
                    refs.push(("design_system.surfaces.decor.material", m.as_str()));
                }
                if let Some(m) = &dec.shape.border_material {
                    refs.push(("design_system.surfaces.decor.border_material", m.as_str()));
                }
            }
        }
        refs
    }

    pub fn validate(&self, out: &mut Vec<SkinDiagnostic>) {
        if self.typography.custom.len() > MAX_CUSTOM_TEXT_STYLES {
            out.push(SkinDiagnostic::error(
                "design_system.typography.custom",
                format!("at most {MAX_CUSTOM_TEXT_STYLES} custom text styles"),
            ));
        }
        if self.surfaces.custom.len() > MAX_CUSTOM_SURFACES {
            out.push(SkinDiagnostic::error(
                "design_system.surfaces.custom",
                format!("at most {MAX_CUSTOM_SURFACES} custom surfaces"),
            ));
        }
        for (name, ts) in self.all_text_styles() {
            let prefix = format!("design_system.typography.{name}");
            if !valid_role_id(name) {
                out.push(SkinDiagnostic::error(
                    &prefix,
                    "text role id must be 1–32 chars of a-z, 0-9, `_`, `-`",
                ));
            }
            if !in_range(ts.size, 4.0, 400.0) {
                out.push(SkinDiagnostic::error(
                    format!("{prefix}.size"),
                    "font size must be 4–400",
                ));
            }
            if !in_range(ts.line_height, 0.8, 4.0) {
                out.push(SkinDiagnostic::error(
                    format!("{prefix}.line_height"),
                    "must be 0.8–4",
                ));
            }
            if !in_range(ts.opacity, 0.0, 1.0) {
                out.push(SkinDiagnostic::error(
                    format!("{prefix}.opacity"),
                    "must be 0–1",
                ));
            }
        }
        for (name, surf) in self.all_surfaces() {
            let prefix = format!("design_system.surfaces.{name}");
            if let Some(parent) = &surf.inherits {
                self.validate_surface_inherits(&prefix, name, parent, out);
            }
            if !valid_role_id(name) {
                out.push(SkinDiagnostic::error(
                    &prefix,
                    "surface role id must be 1–32 chars of a-z, 0-9, `_`, `-`",
                ));
            }
            if !surf.padding.iter().all(|v| in_range(*v, 0.0, 1024.0)) {
                out.push(SkinDiagnostic::error(
                    format!("{prefix}.padding"),
                    "must be 0–1024",
                ));
            }
            if !in_range(surf.glow_blur, 0.0, 200.0) {
                out.push(SkinDiagnostic::error(
                    format!("{prefix}.glow_blur"),
                    "must be 0–200",
                ));
            }
            check_shape(
                &prefix,
                &surf.shape,
                surf.radius,
                surf.border_width,
                &surf.shape.shadows,
                out,
            );
            check_borders(
                &format!("{prefix}.inner_border_width"),
                [surf.inner_border_width; 4],
                out,
            );
            check_decor(&format!("{prefix}.decor"), &surf.decor, out);
        }
        for (name, v) in [
            ("xs", self.spacing.xs),
            ("sm", self.spacing.sm),
            ("md", self.spacing.md),
            ("lg", self.spacing.lg),
            ("xl", self.spacing.xl),
            ("radius_sm", self.spacing.radius_sm),
            ("radius_md", self.spacing.radius_md),
            ("radius_lg", self.spacing.radius_lg),
        ] {
            if !in_range(v, 0.0, 1024.0) {
                out.push(SkinDiagnostic::error(
                    format!("design_system.spacing.{name}"),
                    "must be 0–1024",
                ));
            }
        }
        if self.motion.entrance_ms > 2000 || self.motion.transition_ms > 2000 {
            out.push(SkinDiagnostic::error(
                "design_system.motion",
                "motion durations must be 0–2000 ms",
            ));
        }
    }

    fn validate_surface_inherits(
        &self,
        prefix: &str,
        start_name: &str,
        parent: &SurfaceRole,
        out: &mut Vec<SkinDiagnostic>,
    ) {
        if *parent == SurfaceRole::Transparent {
            out.push(SkinDiagnostic::error(
                format!("{prefix}.inherits"),
                "surface cannot inherit from `transparent`",
            ));
            return;
        }
        let Some(mut cur_spec) = self.resolve_surface(parent) else {
            out.push(SkinDiagnostic::error(
                format!("{prefix}.inherits"),
                format!("unknown surface role `{}`", parent.as_str()),
            ));
            return;
        };
        let mut visited = std::collections::BTreeSet::new();
        visited.insert(start_name.to_owned());
        let mut cur_name = surface_role_key(parent);
        loop {
            if !visited.insert(cur_name.clone()) {
                out.push(SkinDiagnostic::error(
                    format!("{prefix}.inherits"),
                    format!("surface inheritance cycle involving `{cur_name}`"),
                ));
                return;
            }
            let Some(next) = &cur_spec.inherits else {
                return;
            };
            if *next == SurfaceRole::Transparent {
                return;
            }
            let Some(next_spec) = self.resolve_surface(next) else {
                return;
            };
            cur_name = surface_role_key(next);
            cur_spec = next_spec;
        }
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

/// Typed partial `[design_system]` patch deserialized directly from TOML without
/// a `DesignSystem -> toml::Table -> DesignSystem` round-trip.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DesignSystemPatch {
    pub palette: Option<PalettePatch>,
    pub typography: Option<TypographyPatch>,
    pub surfaces: Option<SurfaceRolesPatch>,
    pub spacing: Option<SpacingPatch>,
    pub motion: Option<MotionPatch>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PalettePatch {
    pub appearance: Option<Appearance>,
    pub accent: Option<Rgba8>,
    pub surface: Option<Rgba8>,
    pub surface_alt: Option<Rgba8>,
    pub surface_subtle: Option<Rgba8>,
    pub border: Option<Rgba8>,
    pub text: Option<Rgba8>,
    pub text_muted: Option<Rgba8>,
    pub text_on_accent: Option<Rgba8>,
    pub success: Option<Rgba8>,
    pub warning: Option<Rgba8>,
    pub danger: Option<Rgba8>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TextStylePatch {
    pub font: Option<FontRole>,
    pub color: Option<ThemeColor>,
    pub size: Option<f32>,
    pub line_height: Option<f32>,
    pub letter_spacing: Option<f32>,
    pub align: Option<TextAlign>,
    pub stroke: Option<TextStrokeSpec>,
    pub shadow: Option<TextShadowSpec>,
    pub material: Option<String>,
    pub opacity: Option<f32>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ShapePatch {
    pub material: Option<String>,
    pub border_material: Option<String>,
    pub contour: Option<ContourPreset>,
    pub gradient: Option<GradientSpec>,
    pub radii: Option<[f32; 4]>,
    pub border_widths: Option<[f32; 4]>,
    pub border_style: Option<BorderStyleSpec>,
    pub shadows: Option<Vec<ShadowSpec>>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SurfacePatch {
    pub inherits: Option<SurfaceRole>,
    pub color: Option<ThemeColor>,
    pub border_color: Option<ThemeColor>,
    pub border_width: Option<f32>,
    pub radius: Option<f32>,
    pub padding: Option<[f32; 4]>,
    pub inner_border_color: Option<ThemeColor>,
    pub inner_border_width: Option<f32>,
    pub glow: Option<ThemeColor>,
    pub glow_blur: Option<f32>,
    pub shadow: Option<TextShadowSpec>,
    pub frame: Option<NineSlice>,
    #[serde(flatten)]
    pub shape: ShapePatch,
    pub shader_effects: Option<Vec<ShaderEffect>>,
    pub decor: Option<Vec<DecorSpec>>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TypographyPatch {
    pub body: Option<TextStylePatch>,
    pub heading: Option<TextStylePatch>,
    pub caption: Option<TextStylePatch>,
    pub meta: Option<TextStylePatch>,
    pub custom: BTreeMap<String, TextStylePatch>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SurfaceRolesPatch {
    pub primary: Option<SurfacePatch>,
    pub card: Option<SurfacePatch>,
    pub pill: Option<SurfacePatch>,
    pub panel: Option<SurfacePatch>,
    pub track: Option<SurfacePatch>,
    pub fill: Option<SurfacePatch>,
    pub custom: BTreeMap<String, SurfacePatch>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SpacingPatch {
    pub xs: Option<f32>,
    pub sm: Option<f32>,
    pub md: Option<f32>,
    pub lg: Option<f32>,
    pub xl: Option<f32>,
    pub radius_sm: Option<f32>,
    pub radius_md: Option<f32>,
    pub radius_lg: Option<f32>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MotionPatch {
    pub entrance: Option<EntranceKind>,
    pub entrance_ms: Option<u32>,
    pub transition_ms: Option<u32>,
}

impl TextStylePatch {
    pub fn apply_to(&self, dst: &mut TextStyleSpec) {
        if let Some(v) = self.font {
            dst.font = v;
        }
        if let Some(v) = self.color {
            dst.color = v;
        }
        if let Some(v) = self.size {
            dst.size = v;
        }
        if let Some(v) = self.line_height {
            dst.line_height = v;
        }
        if let Some(v) = self.letter_spacing {
            dst.letter_spacing = v;
        }
        if let Some(v) = self.align {
            dst.align = Some(v);
        }
        if let Some(v) = &self.stroke {
            dst.stroke = Some(v.clone());
        }
        if let Some(v) = &self.shadow {
            dst.shadow = Some(v.clone());
        }
        if let Some(v) = &self.material {
            dst.material = Some(v.clone());
        }
        if let Some(v) = self.opacity {
            dst.opacity = v;
        }
    }
}

impl ShapePatch {
    pub fn apply_to(&self, dst: &mut ShapeSpec) {
        if let Some(v) = &self.material {
            dst.material = Some(v.clone());
        }
        if let Some(v) = &self.border_material {
            dst.border_material = Some(v.clone());
        }
        if let Some(v) = self.contour {
            dst.contour = Some(v);
        }
        if let Some(v) = &self.gradient {
            dst.gradient = Some(v.clone());
        }
        if let Some(v) = self.radii {
            dst.radii = Some(v);
        }
        if let Some(v) = self.border_widths {
            dst.border_widths = Some(v);
        }
        if let Some(v) = self.border_style {
            dst.border_style = v;
        }
        if let Some(v) = &self.shadows {
            dst.shadows = v.clone();
        }
    }
}

impl SurfacePatch {
    pub fn apply_to(&self, dst: &mut SurfaceSpec) {
        if let Some(v) = &self.inherits {
            dst.inherits = Some(v.clone());
        }
        if let Some(v) = self.color {
            dst.color = v;
        }
        if let Some(v) = self.border_color {
            dst.border_color = v;
        }
        if let Some(v) = self.border_width {
            dst.border_width = v;
        }
        if let Some(v) = self.radius {
            dst.radius = v;
        }
        if let Some(v) = self.padding {
            dst.padding = v;
        }
        if let Some(v) = self.inner_border_color {
            dst.inner_border_color = Some(v);
        }
        if let Some(v) = self.inner_border_width {
            dst.inner_border_width = v;
        }
        if let Some(v) = self.glow {
            dst.glow = Some(v);
        }
        if let Some(v) = self.glow_blur {
            dst.glow_blur = v;
        }
        if let Some(v) = &self.shadow {
            dst.shadow = Some(v.clone());
        }
        if let Some(v) = &self.frame {
            dst.frame = Some(v.clone());
        }
        self.shape.apply_to(&mut dst.shape);
        if let Some(v) = &self.shader_effects {
            dst.shader_effects = v.clone();
        }
        if let Some(v) = &self.decor {
            dst.decor = v.clone();
        }
    }
}

impl DesignSystemPatch {
    /// Applies explicit `[design_system]` tokens onto a base `DesignSystem`,
    /// expanding `[design_system.surfaces.*].inherits` acyclically and reporting
    /// any cycle or unknown target as `SkinDiagnostic::error`.
    pub fn apply_to(&self, ds: &mut DesignSystem, out: &mut Vec<SkinDiagnostic>) {
        if let Some(p) = &self.palette {
            if let Some(v) = p.appearance {
                ds.palette.appearance = v;
            }
            if let Some(v) = p.accent {
                ds.palette.accent = v;
            }
            if let Some(v) = p.surface {
                ds.palette.surface = v;
            }
            if let Some(v) = p.surface_alt {
                ds.palette.surface_alt = v;
            }
            if let Some(v) = p.surface_subtle {
                ds.palette.surface_subtle = v;
            }
            if let Some(v) = p.border {
                ds.palette.border = v;
            }
            if let Some(v) = p.text {
                ds.palette.text = v;
            }
            if let Some(v) = p.text_muted {
                ds.palette.text_muted = v;
            }
            if let Some(v) = p.text_on_accent {
                ds.palette.text_on_accent = v;
            }
            if let Some(v) = p.success {
                ds.palette.success = Some(v);
            }
            if let Some(v) = p.warning {
                ds.palette.warning = Some(v);
            }
            if let Some(v) = p.danger {
                ds.palette.danger = Some(v);
            }
        }
        if let Some(t) = &self.typography {
            if let Some(p) = &t.body {
                p.apply_to(&mut ds.typography.body);
            }
            if let Some(p) = &t.heading {
                p.apply_to(&mut ds.typography.heading);
            }
            if let Some(p) = &t.caption {
                p.apply_to(&mut ds.typography.caption);
            }
            if let Some(p) = &t.meta {
                p.apply_to(&mut ds.typography.meta);
            }
            for (name, patch) in &t.custom {
                let entry = ds.typography.custom.entry(name.clone()).or_default();
                patch.apply_to(entry);
            }
        }
        if let Some(s) = &self.spacing {
            if let Some(v) = s.xs {
                ds.spacing.xs = v;
            }
            if let Some(v) = s.sm {
                ds.spacing.sm = v;
            }
            if let Some(v) = s.md {
                ds.spacing.md = v;
            }
            if let Some(v) = s.lg {
                ds.spacing.lg = v;
            }
            if let Some(v) = s.xl {
                ds.spacing.xl = v;
            }
            if let Some(v) = s.radius_sm {
                ds.spacing.radius_sm = v;
            }
            if let Some(v) = s.radius_md {
                ds.spacing.radius_md = v;
            }
            if let Some(v) = s.radius_lg {
                ds.spacing.radius_lg = v;
            }
        }
        if let Some(m) = &self.motion {
            if let Some(v) = m.entrance {
                ds.motion.entrance = v;
            }
            if let Some(v) = m.entrance_ms {
                ds.motion.entrance_ms = v;
            }
            if let Some(v) = m.transition_ms {
                ds.motion.transition_ms = v;
            }
        }
        if let Some(surfaces) = &self.surfaces {
            let mut roles = vec![
                SurfaceRole::Primary,
                SurfaceRole::Card,
                SurfaceRole::Pill,
                SurfaceRole::Panel,
                SurfaceRole::Track,
                SurfaceRole::Fill,
            ];
            for name in ds.surfaces.custom.keys() {
                roles.push(SurfaceRole::Custom(name.clone()));
            }
            for name in surfaces.custom.keys() {
                let role = SurfaceRole::Custom(name.clone());
                if !roles.contains(&role) {
                    roles.push(role);
                }
            }

            #[derive(Clone)]
            enum State {
                Visiting,
                Done(Box<SurfaceSpec>),
            }
            let mut memo: BTreeMap<SurfaceRole, State> = BTreeMap::new();

            fn patch_for<'a>(
                surfaces: &'a SurfaceRolesPatch,
                role: &SurfaceRole,
            ) -> Option<&'a SurfacePatch> {
                match role {
                    SurfaceRole::Primary => surfaces.primary.as_ref(),
                    SurfaceRole::Card => surfaces.card.as_ref(),
                    SurfaceRole::Pill => surfaces.pill.as_ref(),
                    SurfaceRole::Panel => surfaces.panel.as_ref(),
                    SurfaceRole::Track => surfaces.track.as_ref(),
                    SurfaceRole::Fill => surfaces.fill.as_ref(),
                    SurfaceRole::Custom(id) => surfaces.custom.get(id),
                    SurfaceRole::Transparent => None,
                }
            }

            fn base_for(ds: &DesignSystem, role: &SurfaceRole) -> Option<SurfaceSpec> {
                match role {
                    SurfaceRole::Primary => Some(ds.surfaces.primary.clone()),
                    SurfaceRole::Card => Some(ds.surfaces.card.clone()),
                    SurfaceRole::Pill => Some(ds.surfaces.pill.clone()),
                    SurfaceRole::Panel => Some(ds.surfaces.panel.clone()),
                    SurfaceRole::Track => Some(ds.surfaces.track.clone()),
                    SurfaceRole::Fill => Some(ds.surfaces.fill.clone()),
                    SurfaceRole::Custom(id) => ds.surfaces.custom.get(id).cloned(),
                    SurfaceRole::Transparent => None,
                }
            }

            fn resolve_role(
                role: &SurfaceRole,
                ds: &DesignSystem,
                surfaces: &SurfaceRolesPatch,
                memo: &mut BTreeMap<SurfaceRole, State>,
                out: &mut Vec<SkinDiagnostic>,
            ) -> SurfaceSpec {
                if let Some(state) = memo.get(role) {
                    return match state {
                        State::Done(spec) => (**spec).clone(),
                        State::Visiting => SurfaceSpec::default(),
                    };
                }
                memo.insert(role.clone(), State::Visiting);
                let patch = patch_for(surfaces, role);
                let inherits = patch
                    .and_then(|p| p.inherits.as_ref())
                    .or_else(|| match role {
                        SurfaceRole::Primary => ds.surfaces.primary.inherits.as_ref(),
                        SurfaceRole::Card => ds.surfaces.card.inherits.as_ref(),
                        SurfaceRole::Pill => ds.surfaces.pill.inherits.as_ref(),
                        SurfaceRole::Panel => ds.surfaces.panel.inherits.as_ref(),
                        SurfaceRole::Track => ds.surfaces.track.inherits.as_ref(),
                        SurfaceRole::Fill => ds.surfaces.fill.inherits.as_ref(),
                        SurfaceRole::Custom(id) => {
                            ds.surfaces.custom.get(id).and_then(|s| s.inherits.as_ref())
                        }
                        SurfaceRole::Transparent => None,
                    });

                let mut spec = if let Some(parent_role) = inherits {
                    let field =
                        format!("design_system.surfaces.{}.inherits", surface_role_key(role));
                    if *parent_role == SurfaceRole::Transparent {
                        out.push(SkinDiagnostic::error(
                            field,
                            "surface cannot inherit from `transparent`",
                        ));
                        base_for(ds, role).unwrap_or_default()
                    } else if matches!(memo.get(parent_role), Some(State::Visiting)) {
                        out.push(SkinDiagnostic::error(
                            field,
                            format!(
                                "surface inheritance cycle involving `{}`",
                                parent_role.as_str()
                            ),
                        ));
                        base_for(ds, role).unwrap_or_default()
                    } else if base_for(ds, parent_role).is_none()
                        && patch_for(surfaces, parent_role).is_none()
                    {
                        out.push(SkinDiagnostic::error(
                            field,
                            format!("unknown surface role `{}`", parent_role.as_str()),
                        ));
                        base_for(ds, role).unwrap_or_default()
                    } else {
                        let mut parent_spec = resolve_role(parent_role, ds, surfaces, memo, out);
                        parent_spec.inherits = Some(parent_role.clone());
                        parent_spec
                    }
                } else {
                    base_for(ds, role).unwrap_or_default()
                };

                if let Some(p) = patch {
                    p.apply_to(&mut spec);
                }
                memo.insert(role.clone(), State::Done(Box::new(spec.clone())));
                spec
            }

            for role in roles {
                let resolved = resolve_role(&role, ds, surfaces, &mut memo, out);
                match role {
                    SurfaceRole::Primary => ds.surfaces.primary = resolved,
                    SurfaceRole::Card => ds.surfaces.card = resolved,
                    SurfaceRole::Pill => ds.surfaces.pill = resolved,
                    SurfaceRole::Panel => ds.surfaces.panel = resolved,
                    SurfaceRole::Track => ds.surfaces.track = resolved,
                    SurfaceRole::Fill => ds.surfaces.fill = resolved,
                    SurfaceRole::Custom(id) => {
                        ds.surfaces.custom.insert(id, resolved);
                    }
                    SurfaceRole::Transparent => {}
                }
            }
        }
    }
}

fn in_range(v: f32, lo: f32, hi: f32) -> bool {
    v.is_finite() && (lo..=hi).contains(&v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theme_color_parses_all_roles_and_hex() {
        assert_eq!(ThemeColor::parse("surface"), Some(ThemeColor::Surface));
        assert_eq!(
            ThemeColor::parse("dynamic_cover_accent"),
            Some(ThemeColor::DynamicCoverAccent)
        );
        assert_eq!(
            ThemeColor::parse("accent"),
            Some(ThemeColor::Legacy(ColorRole::Accent))
        );
        assert_eq!(
            ThemeColor::parse("#ff8800"),
            Some(ThemeColor::Rgba(Rgba8::rgb(255, 136, 0)))
        );
        assert_eq!(ThemeColor::parse("unknown_token"), None);
    }

    #[test]
    fn design_system_toml_roundtrip_and_resolution() {
        let raw = r##"
[palette]
appearance = "dark"
accent = "#ff6699"
surface = "#1e1e2ecc"
text = "#f8f8f2"
text_muted = "#a6adc8"
text_on_accent = "#ffffff"

[typography.heading]
font = "name"
color = "text"
size = 20
line_height = 1.25

[surfaces.primary]
color = "surface"
border_color = "accent"
border_width = 2
radius = 16

[surfaces.custom.vinyl]
color = "surface_alt"
radius = 999
"##;
        let ds: DesignSystem = toml::from_str(raw).unwrap();
        let mut diags = Vec::new();
        ds.validate(&mut diags);
        assert!(diags.is_empty(), "unexpected diagnostics: {diags:?}");
        assert_eq!(ds.palette.appearance, Appearance::Dark);
        assert_eq!(
            ds.resolve_color(ThemeColor::DynamicCoverAccent),
            ds.palette.accent
        );
        assert_eq!(
            ds.resolve_color_with_dynamic(
                ThemeColor::DynamicCoverAccent,
                Some(Rgba8::rgb(12, 34, 56)),
                None
            ),
            Rgba8::rgb(12, 34, 56)
        );
        assert!(
            ds.resolve_surface(&SurfaceRole::Custom("vinyl".into()))
                .is_some()
        );

        let encoded = toml::to_string(&ds).unwrap();
        let decoded: DesignSystem = toml::from_str(&encoded).unwrap();
        assert_eq!(ds, decoded);
    }

    #[test]
    fn surface_inherits_expands_acyclically_and_rejects_cycles() {
        let patch: DesignSystemPatch = toml::from_str(
            r##"
[surfaces.primary]
color = "#101828ee"
border_color = "#7c8fff88"
border_width = 2
radius = 16
padding = [20, 24, 18, 24]

[surfaces.panel]
inherits = "primary"
radius = 12

[surfaces.custom.elevated]
inherits = "panel"
border_width = 3
"##,
        )
        .unwrap();
        let mut ds = DesignSystem::default();
        let mut diags = Vec::new();
        patch.apply_to(&mut ds, &mut diags);
        assert!(diags.is_empty(), "unexpected diagnostics: {diags:?}");
        assert_eq!(ds.surfaces.panel.color, ds.surfaces.primary.color);
        assert_eq!(ds.surfaces.panel.border_width, 2.0);
        assert_eq!(ds.surfaces.panel.radius, 12.0);
        assert_eq!(ds.surfaces.panel.padding, [20.0, 24.0, 18.0, 24.0]);
        let elevated = ds.surfaces.custom.get("elevated").unwrap();
        assert_eq!(elevated.color, ds.surfaces.primary.color);
        assert_eq!(elevated.radius, 12.0);
        assert_eq!(elevated.border_width, 3.0);

        let cycle_patch: DesignSystemPatch = toml::from_str(
            r##"
[surfaces.primary]
inherits = "panel"

[surfaces.panel]
inherits = "primary"
"##,
        )
        .unwrap();
        let mut cycle_ds = DesignSystem::default();
        let mut cycle_diags = Vec::new();
        cycle_patch.apply_to(&mut cycle_ds, &mut cycle_diags);
        assert!(
            cycle_diags
                .iter()
                .any(|d| d.severity == nanatype_pkg::Severity::Error && d.message.contains("cycle")),
            "expected cycle diagnostic, got {cycle_diags:?}"
        );
    }
}
