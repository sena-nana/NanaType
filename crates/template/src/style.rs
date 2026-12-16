//! Shared visual style primitives (`NineSlice`, `ColorRef`, `Len`,
//! `GradientSpec`, `ShadowSpec`, `ShapeSpec`, `ContourPreset`, `MotifPreset`).

use nanatype_model::Rgba8;
use nanatype_pkg::SkinDiagnostic;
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
    pub inset: Option<[f32; 4]>,
    pub color: Option<ColorRef>,
    pub radius: f32,
    pub border_color: Option<ColorRef>,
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
    pub text_color: ColorRef,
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
            text_color: ColorRef::Role(ColorRole::Text),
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
        if dec
            .inset
            .is_some_and(|i| !i.iter().all(|v| in_range(*v, -4096.0, 4096.0)))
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
