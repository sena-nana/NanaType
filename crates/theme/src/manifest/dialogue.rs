//! Dialogue manifest specs (`Dialogue`, `BoxSpec`, `TextSpec`, `NameplateSpec`,
//! `PortraitSpec`, `ContinueSpec`, `DecorSpec`, `TailSpec`, reveal/transition specs).

use super::style::{
    ColorRef, Len, MotifPreset, NineSlice, ShadowSpec, ShapeSpec, TextShadowSpec, TextStrokeSpec,
};
use super::{Anchor, ColorRole, Edge, Rgba8};
use nanatype_model::{EntranceKind, Overflow, PacingParams, PunctPauses};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TailSpec {
    pub side: Edge,
    /// Where the tail's base starts along the side, 0–1 from the left/top.
    pub at: f32,
    /// Base width in px.
    pub width: f32,
    /// How far the tip reaches past the box edge, px.
    pub length: f32,
    /// Shift of the tip along the side, px.
    pub lean: f32,
    /// Fill; the box colour when unset.
    pub color: Option<ColorRef>,
    /// Repeat the box's hard (unblurred, outer) shadows under the tail.
    pub shadow: bool,
}

impl Default for TailSpec {
    fn default() -> Self {
        Self {
            side: Edge::Bottom,
            at: 0.2,
            width: 32.0,
            length: 22.0,
            lean: 0.0,
            color: None,
            shadow: true,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContinueMotion {
    #[default]
    Bob,
    Blink,
    Pulse,
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextAlign {
    #[default]
    Start,
    Center,
    End,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BoxSpec {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub surface: Option<crate::SurfaceRole>,
    pub color: Rgba8,
    pub border_color: Rgba8,
    pub border_width: f32,
    /// A second border inside the first (RPG windows).
    pub inner_border_color: Option<Rgba8>,
    pub inner_border_width: f32,
    pub radius: f32,
    pub glow: Option<Rgba8>,
    pub glow_blur: f32,
    pub shadow: Option<TextShadowSpec>,
    /// Replaces the drawn box when present.
    pub frame: Option<NineSlice>,
    /// Box width as a fraction of the region (ADV boxes span the screen).
    pub width_fraction: f32,
    /// Its `shadows` paint after `inner_border_color`, `glow` and `shadow`.
    #[serde(flatten)]
    pub shape: ShapeSpec,
    /// Room kept free inside the region `[top, right, bottom, left]`, for tails
    /// and ornaments that reach past the box.
    pub margin: [f32; 4],
}

impl Default for BoxSpec {
    fn default() -> Self {
        Self {
            surface: None,
            color: Rgba8::rgba(0, 0, 0, 0),
            border_color: Rgba8::rgba(0, 0, 0, 0),
            border_width: 0.0,
            inner_border_color: None,
            inner_border_width: 0.0,
            radius: 0.0,
            glow: None,
            glow_blur: 12.0,
            shadow: None,
            frame: None,
            width_fraction: 1.0,
            shape: ShapeSpec::default(),
            margin: [0.0; 4],
        }
    }
}

fn layer(color: ColorRef, dx: f32, dy: f32, blur: f32, spread: f32, inset: bool) -> ShadowSpec {
    ShadowSpec {
        color,
        dx,
        dy,
        blur,
        spread,
        inset,
    }
}

impl BoxSpec {
    /// Every shadow layer in paint order: the inner border, glow and shadow
    /// fields as layers, then `shadows`.
    pub fn shadow_layers(&self) -> Vec<ShadowSpec> {
        let mut out = Vec::new();
        if let Some(c) = self.inner_border_color {
            // A second border drawn just inside the first.
            let spread = self.inner_border_width.max(1.0);
            out.push(layer(c.into(), 0.0, 0.0, 0.0, spread, true));
        }
        if let Some(c) = self.glow {
            out.push(layer(c.into(), 0.0, 0.0, self.glow_blur, 0.0, false));
        }
        if let Some(s) = &self.shadow {
            out.push(layer(s.color.into(), s.dx, s.dy, s.blur, 0.0, false));
        }
        out.extend(self.shape.shadows.iter().cloned());
        out
    }

    /// `[top, right, bottom, left]` border widths; none under a frame image.
    pub fn border_widths(&self) -> [f32; 4] {
        if self.frame.is_some() {
            [0.0; 4]
        } else {
            self.shape.border_widths(self.border_width)
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TextSpec {
    /// Optional body-only font override; name and accent roles are unchanged.
    pub font_family: Option<String>,
    pub material: Option<String>,
    pub color: Rgba8,
    pub size: f32,
    pub line_height: f32,
    pub letter_spacing: f32,
    pub stroke: Option<TextStrokeSpec>,
    pub shadow: Option<TextShadowSpec>,
    pub align: TextAlign,
}

impl Default for TextSpec {
    fn default() -> Self {
        Self {
            font_family: None,
            material: None,
            color: Rgba8::rgb(0, 0, 0),
            size: 28.0,
            line_height: 1.4,
            letter_spacing: 0.0,
            stroke: None,
            shadow: None,
            align: TextAlign::Start,
        }
    }
}

/// Per-grapheme nameplate styling: oversized tinted initial glyph and stepped
/// character scaling along the baseline.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct NameplateTypographySpec {
    /// Font-size multiplier (`em`) for the first grapheme of the speaker name.
    pub initial_scale: f32,
    /// Optional colour override for the first grapheme.
    pub initial_color: Option<ColorRef>,
    /// When true, a per-speaker colour tints only the initial grapheme while the
    /// remaining characters stay `nameplate.text_color`.
    pub speaker_color_on_initial: bool,
    /// Optional CSS font weight (`100`–`900`) for the first grapheme.
    pub initial_weight: Option<u16>,
    /// Repeating `em` scale pattern applied to graphemes from index `1` onward.
    pub glyph_scales: Vec<f32>,
    /// Extra tracking in logical px between nameplate graphemes.
    pub letter_spacing: f32,
}

impl Default for NameplateTypographySpec {
    fn default() -> Self {
        Self {
            initial_scale: 1.0,
            initial_color: None,
            speaker_color_on_initial: false,
            initial_weight: None,
            glyph_scales: Vec::new(),
            letter_spacing: 0.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct NameplateSpec {
    pub visible: bool,
    pub color: Rgba8,
    pub text_color: Rgba8,
    pub size: f32,
    pub radius: f32,
    pub padding: [f32; 2],
    /// Offset of the plate from the box's top-left corner; negative `y`
    /// lifts it onto the border like most ADV skins.
    pub offset: [f32; 2],
    pub frame: Option<NineSlice>,
    pub stroke: Option<TextStrokeSpec>,
    pub border_color: Option<ColorRef>,
    pub border_width: f32,
    #[serde(flatten)]
    pub shape: ShapeSpec,
    pub text_shadow: Option<TextShadowSpec>,
    /// Optional per-grapheme sizing and initial-glyph styling.
    pub typography: Option<NameplateTypographySpec>,
    /// The plate's own point of this name is placed at the box's, then moved
    /// by `offset`.
    pub anchor: Anchor,
    /// Degrees, clockwise.
    pub rotate: f32,
}

impl Default for NameplateSpec {
    fn default() -> Self {
        Self {
            visible: true,
            color: Rgba8::rgba(0, 0, 0, 0),
            text_color: Rgba8::rgb(0, 0, 0),
            size: 18.0,
            radius: 0.0,
            padding: [10.0, 4.0],
            offset: [0.0, 0.0],
            frame: None,
            stroke: None,
            border_color: None,
            border_width: 0.0,
            shape: ShapeSpec::default(),
            text_shadow: None,
            typography: None,
            anchor: Anchor::TopLeft,
            rotate: 0.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    #[default]
    Left,
    Right,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PortraitSpec {
    pub visible: bool,
    pub side: Side,
    pub size: [f32; 2],
    pub offset: [f32; 2],
    /// Image used when no variant is active, or when the active one is missing.
    pub image: Option<String>,
    /// Variant name → image. Expression markers switch to the variant of the
    /// same name.
    pub variants: BTreeMap<String, String>,
    pub radius: f32,
}

impl Default for PortraitSpec {
    fn default() -> Self {
        Self {
            visible: false,
            side: Side::Left,
            size: [160.0, 200.0],
            offset: [0.0, 0.0],
            image: None,
            variants: BTreeMap::new(),
            radius: 12.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ContinueSpec {
    /// A glyph drawn when no image is given.
    pub glyph: String,
    pub color: Rgba8,
    pub size: f32,
    /// Sprite sheet laid out horizontally.
    pub image: Option<String>,
    pub frames: u32,
    pub fps: f32,
    pub anchor: Anchor,
    pub bob_px: f32,
    /// From the anchor point of the box's border edge, px.
    pub offset: [f32; 2],
    pub motion: ContinueMotion,
    /// One bob, blink or pulse cycle, seconds.
    pub period_s: f32,
    /// Drawn size of `image` (one frame); `size × 1.4` square when unset.
    pub image_size: Option<[f32; 2]>,
}

impl Default for ContinueSpec {
    fn default() -> Self {
        Self {
            glyph: String::new(),
            color: Rgba8::rgb(0, 0, 0),
            size: 16.0,
            image: None,
            frames: 1,
            fps: 8.0,
            anchor: Anchor::BottomRight,
            bob_px: 0.0,
            offset: [-14.0, -8.0],
            motion: ContinueMotion::None,
            period_s: 0.83,
            image_size: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EntranceSpec {
    pub material: Option<String>,
    pub scope: TransitionScope,
    pub kind: EntranceKind,
    pub ms: u16,
}

impl Default for EntranceSpec {
    fn default() -> Self {
        Self {
            material: None,
            scope: TransitionScope::Glyph,
            kind: EntranceKind::None,
            ms: 0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransitionScope {
    #[default]
    Glyph,
    Text,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ExitSpec {
    pub material: Option<String>,
    pub scope: TransitionScope,
    pub ms: u16,
}
impl Default for ExitSpec {
    fn default() -> Self {
        Self {
            material: None,
            scope: TransitionScope::Text,
            ms: 320,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RevealSpec {
    pub base_ms: u16,
    pub cjk_factor: f32,
    pub space_ms: u16,
    pub punct: PunctPauses,
    pub entrance: EntranceSpec,
    pub exit: Option<ExitSpec>,
    pub light: Option<TextLightSpec>,
    /// Presentation-only character substitution; the source document stays intact.
    pub scramble: Option<ScrambleSpec>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScrambleSpec {
    pub alphabet: String,
    pub interval_ms: u16,
    pub entrance_ms: u16,
    pub exit_hold_ms: u16,
    pub exit_ms: u16,
}

impl Default for ScrambleSpec {
    fn default() -> Self {
        Self {
            alphabet: "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789+-=<>[]{}()/".into(),
            interval_ms: 25,
            entrance_ms: 140,
            exit_hold_ms: 80,
            exit_ms: 400,
        }
    }
}

/// Finite glyph-attached light, rendered separately from the coverage mask.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TextLightSpec {
    pub color: Rgba8,
    pub intensity: f32,
    pub radius: f32,
}

impl Default for TextLightSpec {
    fn default() -> Self {
        Self {
            color: Rgba8::rgba(255, 213, 147, 255),
            intensity: 1.0,
            radius: 12.0,
        }
    }
}

impl Default for RevealSpec {
    fn default() -> Self {
        let p = PacingParams::default();
        Self {
            base_ms: p.base_ms,
            cjk_factor: p.cjk_factor,
            space_ms: p.space_ms,
            punct: p.punct,
            entrance: EntranceSpec::default(),
            exit: None,
            light: None,
            scramble: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Dialogue {
    pub responsive: Option<crate::ResponsiveDialogue>,
    pub shader_effects: Vec<crate::ShaderEffect>,
    /// Logical size of the dialogue region; the display window and the input
    /// stage are this size (plus `overscan` on every side).
    pub region: [f32; 2],
    /// Transparent margin so jumping, shaking and glowing text is not clipped.
    pub overscan: f32,
    /// Text inset inside the box: `[left, top, right, bottom]`.
    pub padding: [f32; 4],
    #[serde(rename = "box")]
    pub box_: BoxSpec,
    pub text: TextSpec,
    pub nameplate: NameplateSpec,
    pub portrait: PortraitSpec,
    #[serde(rename = "continue")]
    pub continue_: ContinueSpec,
    pub reveal: RevealSpec,
    /// Text taller than the box: clip, scroll along, or page.
    pub overflow: Overflow,
    /// In page mode, turn a full page on its own after this long; `None`
    /// waits for the continue key like `[page]`.
    pub overflow_auto_ms: Option<u32>,
    /// Background drawn behind the box inside the region (rarely used).
    pub background: Option<String>,
    pub tail: Option<TailSpec>,
    pub decor: Vec<DecorSpec>,
    /// The quoted chat message above a line that answers one.
    pub reply: ReplySpec,
    pub sweep: SweepSpec,
}

impl Dialogue {
    /// Full authored dialogue artwork, either a static plate or a live effect.
    pub fn has_artwork(&self) -> bool {
        self.box_.frame.as_ref().is_some_and(|f| !f.layout_inset) || self.has_shader_artwork()
    }

    pub fn has_shader_artwork(&self) -> bool {
        self.shader_effects
            .iter()
            .any(|e| e.target == crate::ShaderTarget::Artwork)
    }
}

impl Default for Dialogue {
    fn default() -> Self {
        Self {
            responsive: None,
            shader_effects: Vec::new(),
            region: [760.0, 150.0],
            overscan: 18.0,
            padding: [20.0, 22.0, 20.0, 14.0],
            box_: BoxSpec::default(),
            text: TextSpec::default(),
            nameplate: NameplateSpec::default(),
            portrait: PortraitSpec::default(),
            continue_: ContinueSpec::default(),
            reveal: RevealSpec::default(),
            overflow: Overflow::default(),
            overflow_auto_ms: None,
            background: None,
            tail: None,
            decor: Vec::new(),
            reply: ReplySpec::default(),
            sweep: SweepSpec::default(),
        }
    }
}

/// Optional light passing across the dialogue surface, beneath its text.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SweepSpec {
    pub enabled: bool,
    pub color: Rgba8,
    pub intensity: f32,
    pub period_s: f32,
}
impl Default for SweepSpec {
    fn default() -> Self {
        Self {
            enabled: false,
            color: Rgba8::WHITE,
            intensity: 0.18,
            period_s: 4.0,
        }
    }
}

/// A chat message a line answers, quoted in one small line above it:
/// avatar · name: text.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ReplySpec {
    pub visible: bool,
    /// Text size; `None` is 62% of the line's text.
    pub size: Option<f32>,
    /// Defaults to the text colour; the name takes the accent colour.
    pub color: Option<ColorRef>,
    /// How strongly the quote's accent rule and avatar are drawn; its name
    /// and text stay at full strength, so they keep their contrast.
    pub opacity: f32,
}

impl Default for ReplySpec {
    fn default() -> Self {
        Self {
            visible: true,
            size: None,
            color: None,
            opacity: 0.8,
        }
    }
}

/// A live-chat viewer named in a line (`[at=…]`): a pill with their avatar
/// and name, drawn the same in the editor, on the dialogue box and in
/// history.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MentionSpec {
    pub fill: ColorRef,
    pub text_color: ColorRef,
    /// Size relative to the text around it.
    pub scale: f32,
    pub avatar: bool,
}

impl Default for MentionSpec {
    fn default() -> Self {
        Self {
            fill: ColorRef::Role(ColorRole::Accent),
            text_color: ColorRef::Rgba(Rgba8::rgb(255, 255, 255)),
            scale: 0.82,
            avatar: true,
        }
    }
}
