//! Shared visual style primitives (`NineSlice`, `ColorRef`, `Len`,
//! `GradientSpec`, `ShadowSpec`, `ShapeSpec`, `ContourPreset`, `MotifPreset`).

use nanatype_model::Rgba8;
use serde::{Deserialize, Serialize};

/// A nine-slice image: `slice` is `[top, right, bottom, left]` in image pixels.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NineSlice {
    pub image: String,
    pub slice: [u32; 4],
    /// Draw the center too; false leaves a native/material background beneath the edges.
    #[serde(default = "yes")]
    pub fill: bool,
    /// Drawn size of the slice borders as a multiple of `slice`.
    #[serde(default = "one")]
    pub scale: f32,
    #[serde(default)]
    pub repeat: bool,
    /// Reserve the painted slices in layout. False makes a complete plate
    /// preserve its own corner cuts without adding to the authored padding.
    #[serde(default = "yes")]
    pub layout_inset: bool,
}

fn yes() -> bool {
    true
}

fn one() -> f32 {
    1.0
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextShadowSpec {
    pub color: Rgba8,
    #[serde(default)]
    pub dx: f32,
    #[serde(default)]
    pub dy: f32,
    #[serde(default)]
    pub blur: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextStrokeSpec {
    pub color: Rgba8,
    pub width: f32,
}

/// A skin colour a newer field can follow instead of naming a hex value, so
/// decorations and tails track the box colour (and the user's overrides).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorRole {
    /// `dialogue.box.color`
    Box,
    /// `dialogue.box.border_color`
    Border,
    /// `chrome.accent`
    Accent,
    /// `dialogue.text.color`
    Text,
    /// `dialogue.nameplate.color`
    Name,
    /// `dialogue.nameplate.text_color`
    NameText,
}

impl ColorRole {
    const ALL: [(Self, &'static str); 6] = [
        (Self::Box, "box"),
        (Self::Border, "border"),
        (Self::Accent, "accent"),
        (Self::Text, "text"),
        (Self::Name, "name"),
        (Self::NameText, "name_text"),
    ];

    pub fn name(self) -> &'static str {
        Self::ALL
            .iter()
            .find(|(r, _)| *r == self)
            .map_or("", |(_, n)| n)
    }

    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.iter().find(|(_, n)| *n == name).map(|(r, _)| *r)
    }
}

/// `"#rrggbbaa"` or a [`ColorRole`] name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorRef {
    Rgba(Rgba8),
    Role(ColorRole),
}

impl From<Rgba8> for ColorRef {
    fn from(c: Rgba8) -> Self {
        Self::Rgba(c)
    }
}

impl Serialize for ColorRef {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Rgba(c) => c.serialize(serializer),
            Self::Role(r) => serializer.serialize_str(r.name()),
        }
    }
}

impl ColorRef {
    pub fn parse(text: &str) -> Option<Self> {
        let trimmed = text.trim();
        if let Some(role) = ColorRole::parse(trimmed) {
            return Some(Self::Role(role));
        }
        trimmed.parse::<Rgba8>().ok().map(Self::Rgba)
    }
}

impl<'de> Deserialize<'de> for ColorRef {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::parse(&text).ok_or_else(|| {
            serde::de::Error::custom(format!(
                "invalid colour `{text}`: use #rrggbb(aa) or one of box, border, accent, text, name, name_text"
            ))
        })
    }
}

/// A length in px (`24`) or a percentage of the box (`"50%"`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Len {
    Px(f32),
    Percent(f32),
}

impl Default for Len {
    fn default() -> Self {
        Self::Px(0.0)
    }
}

impl Serialize for Len {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Px(v) => serializer.serialize_f64(f64::from(*v)),
            Self::Percent(v) => serializer.serialize_str(&format!("{v}%")),
        }
    }
}

impl Len {
    pub fn parse_percent(text: &str) -> Option<Self> {
        text.trim()
            .strip_suffix('%')
            .and_then(|n| n.trim().parse::<f32>().ok())
            .filter(|n| n.is_finite())
            .map(Self::Percent)
    }
}

impl<'de> Deserialize<'de> for Len {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct V;
        impl serde::de::Visitor<'_> for V {
            type Value = Len;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a number of px or a percentage like \"50%\"")
            }
            fn visit_i64<E: serde::de::Error>(self, v: i64) -> Result<Len, E> {
                Ok(Len::Px(v as f32))
            }
            fn visit_u64<E: serde::de::Error>(self, v: u64) -> Result<Len, E> {
                Ok(Len::Px(v as f32))
            }
            fn visit_f64<E: serde::de::Error>(self, v: f64) -> Result<Len, E> {
                Ok(Len::Px(v as f32))
            }
            fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<Len, E> {
                Len::parse_percent(v)
                    .ok_or_else(|| E::custom(format!("`{v}` is not a percentage like \"50%\"")))
            }
        }
        deserializer.deserialize_any(V)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GradientKind {
    #[default]
    Linear,
    Radial,
}

/// A CSS-like gradient painted over a fill colour.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GradientSpec {
    pub kind: GradientKind,
    /// Linear direction in degrees, CSS style: 0 = to top, 90 = to right.
    pub angle: f32,
    /// Radial centre in percent of the box.
    pub center: [f32; 2],
    /// Radial: a circle rather than an ellipse.
    pub circle: bool,
    /// `[[position 0–1, colour], …]`, 2–8 stops.
    pub stops: Vec<(f32, ColorRef)>,
}

impl Default for GradientSpec {
    fn default() -> Self {
        Self {
            kind: GradientKind::Linear,
            angle: 180.0,
            center: [50.0, 50.0],
            circle: false,
            stops: Vec::new(),
        }
    }
}

/// A box shadow layer (outer, or inset for inner glows and rules).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShadowSpec {
    pub color: ColorRef,
    #[serde(default)]
    pub dx: f32,
    #[serde(default)]
    pub dy: f32,
    #[serde(default)]
    pub blur: f32,
    #[serde(default)]
    pub spread: f32,
    #[serde(default)]
    pub inset: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BorderStyleSpec {
    #[default]
    Solid,
    Dashed,
    Dotted,
}

/// What every drawn part can add to its fill colour: a gradient, per-corner
/// radii, per-side borders and shadow layers. Flattened, so the keys sit
/// directly in the part's table.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ShapeSpec {
    pub material: Option<String>,
    pub border_material: Option<String>,
    /// Opt-in vector outline; absent keeps the original box or image frame.
    pub contour: Option<ContourPreset>,
    /// Painted over the fill colour.
    pub gradient: Option<GradientSpec>,
    /// `[top_left, top_right, bottom_right, bottom_left]`; replaces `radius`.
    pub radii: Option<[f32; 4]>,
    /// `[top, right, bottom, left]`; replaces `border_width`.
    pub border_widths: Option<[f32; 4]>,
    pub border_style: BorderStyleSpec,
    pub shadows: Vec<ShadowSpec>,
}

/// Bounded vector outlines. Paint changes without moving the text viewport.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContourPreset {
    Rounded,
    Orbit,
    Hud,
    Parchment,
    Cinema,
    Rpg,
    Slant,
    Cloud,
    Chat,
    Comic,
    Terminal,
    Pixel,
    Sakura,
    Ink,
    Ribbon,
    Seal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MotifPreset {
    Rose,
    Moon,
    Leaf,
    Jellyfish,
    Lantern,
    CitrusSlice,
    Orbit,
    Sparkle,
    Blossom,
    Petal,
    Flourish,
    Rays,
    Halftone,
    Fold,
    Circuit,
    Paper,
}

impl ShapeSpec {
    pub fn radii(&self, radius: f32) -> [f32; 4] {
        self.radii.unwrap_or([radius; 4])
    }

    pub fn border_widths(&self, width: f32) -> [f32; 4] {
        self.border_widths.unwrap_or([width; 4])
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Edge {
    Top,
    Right,
    #[default]
    Bottom,
    Left,
}

impl Edge {
    /// Index into `[top, right, bottom, left]` arrays.
    pub fn index(self) -> usize {
        self as usize
    }
}
