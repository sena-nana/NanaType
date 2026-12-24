//! Shared visual style primitives (`NineSlice`, `ThemeColor`, `Edges`, `Len`,
//! `GradientSpec`, `ShadowSpec`, `ShapeSpec`, `ContourPreset`, `MotifPreset`).

use std::fmt;

use nanatype_model::Rgba8;
use nanatype_pkg::SkinDiagnostic;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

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

/// Semantic or literal colour reference used throughout Schema 6 skins,
/// the universal design system, and scene templates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemeColor {
    Rgba(Rgba8),
    Surface,
    SurfaceAlt,
    SurfaceSubtle,
    Border,
    Accent,
    #[default]
    Text,
    TextMuted,
    TextOnAccent,
    Name,
    NameText,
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
            "border" => Some(Self::Border),
            "accent" => Some(Self::Accent),
            "text" => Some(Self::Text),
            "text_muted" => Some(Self::TextMuted),
            "text_on_accent" => Some(Self::TextOnAccent),
            "name" => Some(Self::Name),
            "name_text" => Some(Self::NameText),
            "success" => Some(Self::Success),
            "warning" => Some(Self::Warning),
            "danger" => Some(Self::Danger),
            "dynamic_cover_accent" => Some(Self::DynamicCoverAccent),
            _ => trimmed.parse::<Rgba8>().ok().map(Self::Rgba),
        }
    }

    pub fn as_token(&self) -> Option<&'static str> {
        match self {
            Self::Rgba(_) => None,
            Self::Surface => Some("surface"),
            Self::SurfaceAlt => Some("surface_alt"),
            Self::SurfaceSubtle => Some("surface_subtle"),
            Self::Border => Some("border"),
            Self::Accent => Some("accent"),
            Self::Text => Some("text"),
            Self::TextMuted => Some("text_muted"),
            Self::TextOnAccent => Some("text_on_accent"),
            Self::Name => Some("name"),
            Self::NameText => Some("name_text"),
            Self::Success => Some("success"),
            Self::Warning => Some("warning"),
            Self::Danger => Some("danger"),
            Self::DynamicCoverAccent => Some("dynamic_cover_accent"),
        }
    }
}

impl From<Rgba8> for ThemeColor {
    fn from(c: Rgba8) -> Self {
        Self::Rgba(c)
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

/// Four-sided spacing/inset specification (`top`, `right`, `bottom`, `left`).
///
/// Accepts a scalar `v`, a two-element `[vertical, horizontal]` array,
/// a four-element `[top, right, bottom, left]` array, or a `{ top, right, bottom, left }` table.
/// Serializes canonically as `[top, right, bottom, left]`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Edges {
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub left: f32,
}

impl Edges {
    pub const ZERO: Self = Self {
        top: 0.0,
        right: 0.0,
        bottom: 0.0,
        left: 0.0,
    };

    pub const fn all(v: f32) -> Self {
        Self {
            top: v,
            right: v,
            bottom: v,
            left: v,
        }
    }

    pub const fn vh(vertical: f32, horizontal: f32) -> Self {
        Self {
            top: vertical,
            right: horizontal,
            bottom: vertical,
            left: horizontal,
        }
    }

    pub const fn trbl(top: f32, right: f32, bottom: f32, left: f32) -> Self {
        Self {
            top,
            right,
            bottom,
            left,
        }
    }

    pub const fn ltrb(left: f32, top: f32, right: f32, bottom: f32) -> Self {
        Self {
            top,
            right,
            bottom,
            left,
        }
    }

    pub const fn to_trbl(self) -> [f32; 4] {
        [self.top, self.right, self.bottom, self.left]
    }

    pub const fn to_ltrb(self) -> [f32; 4] {
        [self.left, self.top, self.right, self.bottom]
    }

    pub const fn horizontal(self) -> f32 {
        self.left + self.right
    }

    pub const fn vertical(self) -> f32 {
        self.top + self.bottom
    }

    pub fn map(self, mut f: impl FnMut(f32) -> f32) -> Self {
        Self {
            top: f(self.top),
            right: f(self.right),
            bottom: f(self.bottom),
            left: f(self.left),
        }
    }

    pub fn all_in_range(self, lo: f32, hi: f32) -> bool {
        self.to_trbl().iter().all(|v| in_range(*v, lo, hi))
    }
}

/// Box sides that are written independently. A side nobody wrote is `None`,
/// which is not the same as `0`: it keeps whatever applies without it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sides<T> {
    pub top: Option<T>,
    pub right: Option<T>,
    pub bottom: Option<T>,
    pub left: Option<T>,
}

/// `margin` or `padding` of a node, in pixels.
pub type Spacing = Sides<f32>;

/// `top` / `right` / `bottom` / `left` of an absolutely positioned node.
/// An unwritten side leaves the box unpinned there.
pub type Insets = Sides<InsetSide>;

/// One written side of [`Insets`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum InsetSide {
    /// `auto`: the side does not pin the box, and overrides an earlier length.
    Auto,
    Px(f32),
}

impl InsetSide {
    pub const fn px(self) -> Option<f32> {
        match self {
            Self::Auto => None,
            Self::Px(v) => Some(v),
        }
    }
}

impl<T> Default for Sides<T> {
    fn default() -> Self {
        Self {
            top: None,
            right: None,
            bottom: None,
            left: None,
        }
    }
}

impl<T> Sides<T> {
    pub fn sides(self) -> [Option<T>; 4] {
        [self.top, self.right, self.bottom, self.left]
    }

    pub const fn is_unset(&self) -> bool {
        self.top.is_none() && self.right.is_none() && self.bottom.is_none() && self.left.is_none()
    }

    /// These sides, with the ones nobody wrote taken from `base`.
    pub fn or(self, base: Self) -> Self {
        Self {
            top: self.top.or(base.top),
            right: self.right.or(base.right),
            bottom: self.bottom.or(base.bottom),
            left: self.left.or(base.left),
        }
    }
}

impl Spacing {
    pub fn unwrap_or(self, base: Edges) -> Edges {
        Edges {
            top: self.top.unwrap_or(base.top),
            right: self.right.unwrap_or(base.right),
            bottom: self.bottom.unwrap_or(base.bottom),
            left: self.left.unwrap_or(base.left),
        }
    }

    pub fn all_in_range(self, lo: f32, hi: f32) -> bool {
        self.sides()
            .into_iter()
            .flatten()
            .all(|v| in_range(v, lo, hi))
    }
}

impl Insets {
    pub fn all_in_range(self, lo: f32, hi: f32) -> bool {
        self.sides()
            .into_iter()
            .flatten()
            .filter_map(InsetSide::px)
            .all(|v| in_range(v, lo, hi))
    }
}

impl From<Edges> for Spacing {
    fn from(edges: Edges) -> Self {
        Self {
            top: Some(edges.top),
            right: Some(edges.right),
            bottom: Some(edges.bottom),
            left: Some(edges.left),
        }
    }
}

impl From<Edges> for Insets {
    fn from(edges: Edges) -> Self {
        Self {
            top: Some(InsetSide::Px(edges.top)),
            right: Some(InsetSide::Px(edges.right)),
            bottom: Some(InsetSide::Px(edges.bottom)),
            left: Some(InsetSide::Px(edges.left)),
        }
    }
}

impl Serialize for Edges {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.to_trbl().serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Edges {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> serde::de::Visitor<'de> for V {
            type Value = Edges;

            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a number, [v, h], [t, r, b, l], or { top, right, bottom, left } table")
            }

            fn visit_i64<E: serde::de::Error>(self, v: i64) -> Result<Edges, E> {
                Ok(Edges::all(v as f32))
            }

            fn visit_u64<E: serde::de::Error>(self, v: u64) -> Result<Edges, E> {
                Ok(Edges::all(v as f32))
            }

            fn visit_f64<E: serde::de::Error>(self, v: f64) -> Result<Edges, E> {
                Ok(Edges::all(v as f32))
            }

            fn visit_seq<A: serde::de::SeqAccess<'de>>(
                self,
                mut seq: A,
            ) -> Result<Edges, A::Error> {
                let mut vals = Vec::with_capacity(4);
                while let Some(v) = seq.next_element::<f32>()? {
                    vals.push(v);
                    if vals.len() > 4 {
                        return Err(serde::de::Error::invalid_length(
                            vals.len(),
                            &"1, 2, or 4 numbers",
                        ));
                    }
                }
                match vals.as_slice() {
                    [a] => Ok(Edges::all(*a)),
                    [v, h] => Ok(Edges::vh(*v, *h)),
                    [t, r, b, l] => Ok(Edges::trbl(*t, *r, *b, *l)),
                    _ => Err(serde::de::Error::invalid_length(
                        vals.len(),
                        &"1, 2, or 4 numbers",
                    )),
                }
            }

            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut map: A,
            ) -> Result<Edges, A::Error> {
                let mut edges = Edges::ZERO;
                while let Some(key) = map.next_key::<String>()? {
                    match key.as_str() {
                        "top" => edges.top = map.next_value()?,
                        "right" => edges.right = map.next_value()?,
                        "bottom" => edges.bottom = map.next_value()?,
                        "left" => edges.left = map.next_value()?,
                        other => {
                            return Err(serde::de::Error::unknown_field(
                                other,
                                &["top", "right", "bottom", "left"],
                            ));
                        }
                    }
                }
                Ok(edges)
            }
        }
        deserializer.deserialize_any(V)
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
    pub stops: Vec<(f32, ThemeColor)>,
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
    pub color: ThemeColor,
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

impl ContourPreset {
    pub const ALL: [Self; 16] = [
        Self::Rounded,
        Self::Orbit,
        Self::Hud,
        Self::Parchment,
        Self::Cinema,
        Self::Rpg,
        Self::Slant,
        Self::Cloud,
        Self::Chat,
        Self::Comic,
        Self::Terminal,
        Self::Pixel,
        Self::Sakura,
        Self::Ink,
        Self::Ribbon,
        Self::Seal,
    ];
}

impl MotifPreset {
    pub const ALL: [Self; 16] = [
        Self::Rose,
        Self::Moon,
        Self::Leaf,
        Self::Jellyfish,
        Self::Lantern,
        Self::CitrusSlice,
        Self::Orbit,
        Self::Sparkle,
        Self::Blossom,
        Self::Petal,
        Self::Flourish,
        Self::Rays,
        Self::Halftone,
        Self::Fold,
        Self::Circuit,
        Self::Paper,
    ];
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

// --- Appearance, Anchor, FileKind ---
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Appearance {
    #[default]
    Light,
    Dark,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Anchor {
    #[default]
    TopLeft,
    Top,
    TopRight,
    Left,
    Center,
    Right,
    BottomLeft,
    Bottom,
    BottomRight,
}

impl Anchor {
    /// The anchor as a stylesheet's `data-anchor` spells it.
    pub fn token(self) -> &'static str {
        match self {
            Self::TopLeft => "top_left",
            Self::Top => "top",
            Self::TopRight => "top_right",
            Self::Left => "left",
            Self::Center => "center",
            Self::Right => "right",
            Self::BottomLeft => "bottom_left",
            Self::Bottom => "bottom",
            Self::BottomRight => "bottom_right",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileKind {
    Shader,
    Image,
    NineSlice([u32; 4]),
    Font,
    Sound,
}

// --- FontRole, TextAlign, DecorSpec ---
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextAlign {
    #[default]
    Start,
    Center,
    End,
}

impl TextAlign {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim() {
            "start" | "left" => Some(Self::Start),
            "center" => Some(Self::Center),
            "end" | "right" => Some(Self::End),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DecorLayer {
    /// Drawn before the box, so the box covers it.
    Below,
    #[default]
    Above,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DecorWhen {
    #[default]
    Always,
    /// Only while the name plate shows.
    Speaker,
    /// Only on the display box (and the skin picker's preview), never in the
    /// input window: chrome that would look like real controls there.
    Display,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FontRole {
    Body,
    Name,
    #[default]
    Accent,
}

/// Small, paint-only loops. Only live dialogue boxes run these; editors,
/// history and previews use the decoration's original pose.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DecorMotionKind {
    Float,
    Breathe,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DecorMotionSpec {
    pub kind: DecorMotionKind,
    pub period_s: f32,
    /// Float: vertical pixels either side of rest. Breathe: opacity lost
    /// at the dimmest point, multiplied by the decoration's own opacity.
    pub amplitude: f32,
    /// Fraction of a cycle, 0–1.
    pub phase: f32,
}

impl Default for DecorMotionSpec {
    fn default() -> Self {
        Self {
            kind: DecorMotionKind::Float,
            period_s: 6.0,
            amplitude: 0.1,
            phase: 0.0,
        }
    }
}

/// A decorative shape placed relative to the dialogue box: accent bars,
/// inner rules, ornaments, seals, title bars.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DecorSpec {
    /// Keep this physical width/height ratio while resolving window constraints.
    pub aspect_ratio: Option<f32>,
    /// Maximum fraction of the window available to this ornament (not a scale-up).
    pub max_fraction: Option<[f32; 2]>,
    /// Hide secondary details below either logical window dimension.
    pub min_window: Option<[f32; 2]>,
    pub shader: Option<String>,
    /// Transparent packaged artwork, fitted without stretching.
    pub image: Option<String>,
    pub motif: Option<MotifPreset>,
    pub layer: DecorLayer,
    /// The decor's own point of this name lands on the box's.
    pub anchor: Anchor,
    pub offset: [f32; 2],
    pub size: [Len; 2],
    /// `[top, right, bottom, left]` from the box edges (negative reaches
    /// outside); stretches the decor and replaces `anchor` and `size`.
    pub inset: Option<Edges>,
    pub color: Option<ThemeColor>,
    pub radius: f32,
    pub border_color: Option<ThemeColor>,
    pub border_width: f32,
    #[serde(flatten)]
    pub shape: ShapeSpec,
    /// Clip to a polygon, points in percent of the decor (3–8 points).
    pub polygon: Vec<[f32; 2]>,
    /// Degrees, clockwise.
    pub rotate: f32,
    pub opacity: f32,
    /// A glyph or two drawn centred in the decor.
    pub text: String,
    pub text_color: ThemeColor,
    pub text_size: f32,
    pub font: FontRole,
    pub when: DecorWhen,
    pub motion: Option<DecorMotionSpec>,
}

impl DecorSpec {
    /// Whether the responsive layout sizes this ornament from the window
    /// (its `inset`) instead of from `size`.
    pub fn fitted_inset(&self) -> bool {
        self.inset.is_some() && (self.aspect_ratio.is_some() || self.max_fraction.is_some())
    }
}

impl Default for DecorSpec {
    fn default() -> Self {
        Self {
            aspect_ratio: None,
            max_fraction: None,
            min_window: None,
            shader: None,
            image: None,
            motif: None,
            layer: DecorLayer::Above,
            anchor: Anchor::TopLeft,
            offset: [0.0, 0.0],
            size: [Len::Px(16.0), Len::Px(16.0)],
            inset: None,
            color: None,
            radius: 0.0,
            border_color: None,
            border_width: 0.0,
            shape: ShapeSpec::default(),
            polygon: Vec::new(),
            rotate: 0.0,
            opacity: 1.0,
            text: String::new(),
            text_color: ThemeColor::Text,
            text_size: 16.0,
            font: FontRole::Accent,
            when: DecorWhen::Always,
            motion: None,
        }
    }
}

// --- Pure shape / border / gradient / decor validation ---
pub const MAX_SHADOWS: usize = 4;
/// Most stops one gradient can have.
pub const MAX_STOPS: usize = 8;
pub const MAX_DECOR: usize = 16;

pub fn in_range(v: f32, lo: f32, hi: f32) -> bool {
    v.is_finite() && (lo..=hi).contains(&v)
}

pub fn check_gradient(field: &str, g: Option<&GradientSpec>, out: &mut Vec<SkinDiagnostic>) {
    let Some(g) = g else { return };
    if !(2..=MAX_STOPS).contains(&g.stops.len()) {
        out.push(SkinDiagnostic::error(
            field,
            format!("a gradient needs 2–{MAX_STOPS} stops"),
        ));
    }
    if g.stops.iter().any(|(p, _)| !in_range(*p, 0.0, 1.0))
        || g.stops.windows(2).any(|w| w[1].0 < w[0].0)
    {
        out.push(SkinDiagnostic::error(
            field,
            "stop positions must be 0–1 and must not decrease",
        ));
    }
    if !g.angle.is_finite() || !g.center.iter().all(|c| in_range(*c, -200.0, 300.0)) {
        out.push(SkinDiagnostic::error(
            field,
            "angle must be finite and center -200–300%",
        ));
    }
}

pub fn check_corners(field: &str, radii: [f32; 4], out: &mut Vec<SkinDiagnostic>) {
    if !radii.iter().all(|v| in_range(*v, 0.0, 2000.0)) {
        out.push(SkinDiagnostic::error(field, "radius must be 0–2000"));
    }
}

pub fn check_borders(field: &str, widths: [f32; 4], out: &mut Vec<SkinDiagnostic>) {
    if !widths.iter().all(|v| in_range(*v, 0.0, 64.0)) {
        out.push(SkinDiagnostic::error(field, "border width must be 0–64"));
    }
}

pub fn check_shadows(field: &str, layers: &[ShadowSpec], out: &mut Vec<SkinDiagnostic>) {
    if layers.len() > MAX_SHADOWS {
        out.push(SkinDiagnostic::error(
            field,
            format!(
                "at most {MAX_SHADOWS} shadow layers (inner border, glow and shadow count too)"
            ),
        ));
    }
    if layers.iter().any(|s| {
        !in_range(s.blur, 0.0, 200.0)
            || !in_range(s.spread, -500.0, 500.0)
            || !in_range(s.dx, -500.0, 500.0)
            || !in_range(s.dy, -500.0, 500.0)
    }) {
        out.push(SkinDiagnostic::error(
            field,
            "blur must be 0–200, spread and offsets -500–500",
        ));
    }
}

/// A part's gradient, corners, borders and shadow layers, reported under
/// `prefix.gradient`, `prefix.radius`, `prefix.border_width` and `prefix.shadows`.
pub fn check_shape(
    prefix: &str,
    shape: &ShapeSpec,
    radius: f32,
    border_width: f32,
    layers: &[ShadowSpec],
    out: &mut Vec<SkinDiagnostic>,
) {
    check_gradient(&format!("{prefix}.gradient"), shape.gradient.as_ref(), out);
    check_corners(&format!("{prefix}.radius"), shape.radii(radius), out);
    check_borders(
        &format!("{prefix}.border_width"),
        shape.border_widths(border_width),
        out,
    );
    check_shadows(&format!("{prefix}.shadows"), layers, out);
}

/// Placement, shape, polygon and glyph ranges of a decoration list.
pub fn check_decor(field: &str, decor: &[DecorSpec], out: &mut Vec<SkinDiagnostic>) {
    if decor.len() > MAX_DECOR {
        out.push(SkinDiagnostic::error(
            field,
            format!("at most {MAX_DECOR} decorations"),
        ));
    }
    for (i, dec) in decor.iter().enumerate() {
        let prefix = format!("{field}.{i}");
        let f = |k: &str| format!("{prefix}.{k}");
        if dec.aspect_ratio.is_some_and(|v| !in_range(v, 0.01, 100.0))
            || dec
                .max_fraction
                .is_some_and(|v| v.iter().any(|v| !in_range(*v, 0.001, 4.0)))
            || dec
                .min_window
                .is_some_and(|v| v.iter().any(|v| !in_range(*v, 0.0, 8192.0)))
        {
            out.push(SkinDiagnostic::error(
                &prefix,
                "invalid responsive ornament constraint",
            ));
        }
        if let Some(m) = dec.motion {
            if !in_range(m.period_s, 0.5, 120.0) {
                out.push(SkinDiagnostic::error(
                    f("motion.period_s"),
                    "must be 0.5–120 seconds",
                ));
            }
            let max = match m.kind {
                DecorMotionKind::Float => 32.0,
                DecorMotionKind::Breathe => 1.0,
            };
            if !in_range(m.amplitude, 0.0, max) {
                out.push(SkinDiagnostic::error(
                    f("motion.amplitude"),
                    format!("must be 0–{max}"),
                ));
            }
            if !in_range(m.phase, 0.0, 1.0) {
                out.push(SkinDiagnostic::error(
                    f("motion.phase"),
                    "must be 0–1 cycles",
                ));
            }
        }
        let size_ok = dec.size.iter().all(|s| match *s {
            Len::Px(v) => in_range(v, 0.0, 4096.0),
            Len::Percent(v) => in_range(v, 0.0, 400.0),
        });
        if !size_ok {
            out.push(SkinDiagnostic::error(
                f("size"),
                "px sizes must be 0–4096 and percentages 0–400",
            ));
        }
        if dec.inset.is_some_and(|i| !i.all_in_range(-4096.0, 4096.0))
            || !dec.offset.iter().all(|v| in_range(*v, -4096.0, 4096.0))
        {
            out.push(SkinDiagnostic::error(
                f("offset"),
                "offsets and insets must be within ±4096",
            ));
        }
        check_shape(
            &prefix,
            &dec.shape,
            dec.radius,
            dec.border_width,
            &dec.shape.shadows,
            out,
        );
        if !(dec.polygon.is_empty() || (3..=8).contains(&dec.polygon.len()))
            || !dec
                .polygon
                .iter()
                .flatten()
                .all(|v| in_range(*v, -100.0, 200.0))
        {
            out.push(SkinDiagnostic::error(
                f("polygon"),
                "a polygon needs 3–8 points within -100–200%",
            ));
        }
        if !in_range(dec.rotate, -360.0, 360.0) {
            out.push(SkinDiagnostic::error(f("rotate"), "must be -360–360"));
        }
        if !in_range(dec.opacity, 0.0, 1.0) {
            out.push(SkinDiagnostic::error(f("opacity"), "must be 0–1"));
        }
        if dec.text.chars().count() > 8 {
            out.push(SkinDiagnostic::error(f("text"), "at most 8 characters"));
        }
        if !in_range(dec.text_size, 4.0, 400.0) {
            out.push(SkinDiagnostic::error(
                f("text_size"),
                "font size must be 4–400",
            ));
        }
    }
}
