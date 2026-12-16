//! Universal Visual Design System for NanaType Schema 6 skins.
//!
//! Decouples a skin's visual tokens (palette, typography roles, surface roles,
//! spacing, and motion) from any specific scene template (dialogue, history,
//! lyrics, now_playing, or third-party templates).

use std::collections::BTreeMap;

use nanatype_model::{EntranceKind, Rgba8};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

pub use crate::style::ThemeColor;
use crate::style::{
    Appearance, DecorSpec, Edges, FileKind, FontRole, NineSlice, ShapeSpec, TextAlign,
    TextShadowSpec, TextStrokeSpec, check_decor, check_shape,
};
use nanatype_pkg::{ShaderEffect, SkinDiagnostic};

pub const MAX_CUSTOM_SURFACES: usize = 16;
pub const MAX_CUSTOM_TEXT_STYLES: usize = 16;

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
            color: ThemeColor::Text,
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
    pub padding: Edges,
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
            border_color: ThemeColor::Border,
            border_width: 0.0,
            radius: 12.0,
            padding: Edges::vh(12.0, 16.0),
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
                color: ThemeColor::Text,
                size: 24.0,
                line_height: 1.4,
                ..TextStyleSpec::default()
            },
            heading: TextStyleSpec {
                font: FontRole::Name,
                color: ThemeColor::Text,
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
                padding: Edges::vh(10.0, 12.0),
                ..SurfaceSpec::default()
            },
            pill: SurfaceSpec {
                color: ThemeColor::Name,
                radius: 999.0,
                padding: Edges::vh(4.0, 10.0),
                ..SurfaceSpec::default()
            },
            panel: SurfaceSpec {
                color: ThemeColor::SurfaceAlt,
                radius: 14.0,
                padding: Edges::all(14.0),
                ..SurfaceSpec::default()
            },
            track: SurfaceSpec {
                color: ThemeColor::SurfaceSubtle,
                border_width: 0.0,
                radius: 999.0,
                padding: Edges::ZERO,
                ..SurfaceSpec::default()
            },
            fill: SurfaceSpec {
                color: ThemeColor::Accent,
                border_width: 0.0,
                radius: 999.0,
                padding: Edges::ZERO,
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
            ThemeColor::Surface => self.palette.surface,
            ThemeColor::SurfaceAlt => self.palette.surface_alt,
            ThemeColor::SurfaceSubtle => self.palette.surface_subtle,
            ThemeColor::Border => self.palette.border,
            ThemeColor::Accent => self.palette.accent,
            ThemeColor::Text => self.palette.text,
            ThemeColor::TextMuted => self.palette.text_muted,
            ThemeColor::TextOnAccent => self.palette.text_on_accent,
            ThemeColor::Name => nameplate_fallback
                .map(|(color, _)| color)
                .unwrap_or(self.palette.accent),
            ThemeColor::NameText => nameplate_fallback
                .map(|(_, text_color)| text_color)
                .unwrap_or(self.palette.text_on_accent),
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
            if !surf.padding.all_in_range(0.0, 1024.0) {
                out.push(SkinDiagnostic::error(
                    format!("{prefix}.padding"),
                    "must be 0–1024",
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
        assert_eq!(ThemeColor::parse("accent"), Some(ThemeColor::Accent));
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
padding = [12, 16]

[surfaces.custom.vinyl]
color = "surface_alt"
radius = 999
"##;
        let ds: DesignSystem = toml::from_str(raw).unwrap();
        let mut diags = Vec::new();
        ds.validate(&mut diags);
        assert!(diags.is_empty(), "unexpected diagnostics: {diags:?}");
        assert_eq!(ds.palette.appearance, Appearance::Dark);
        assert_eq!(ds.surfaces.primary.padding, Edges::vh(12.0, 16.0));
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
}
