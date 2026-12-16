//! History / chat-log manifest specs (`History`, `HistoryPanel`, `HistoryBubble`,
//! `HistoryTitle`, `HistoryEvents`, `HistoryAvatar`, etc.).

use super::dialogue::{DecorSpec, ReplySpec, TextSpec};
use super::style::{
    BorderStyleSpec, ColorRef, ColorRole, ContourPreset, GradientSpec, NineSlice, ShadowSpec,
    ShapeSpec, TextStrokeSpec,
};
use super::Rgba8;
use serde::{Deserialize, Serialize};

/// How history shows live-chat rows next to the streamer's own lines.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HistoryChatSpec {
    /// Chat text size relative to the history text.
    pub text_scale: f32,
    /// Opacity of the complete chat bubble artwork, independent of its text.
    pub bubble_opacity: f32,
}

impl Default for HistoryChatSpec {
    fn default() -> Self {
        Self {
            text_scale: 0.88,
            bubble_opacity: 0.7,
        }
    }
}

/// Where an event row sits in the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HistoryEventLayout {
    /// Laid out like a message: avatar, name, then the bubble.
    #[default]
    Bubble,
    /// One card across the row, with the avatar, name and amount inside it.
    Card,
    /// A strip across the row without an avatar: name and text on one line.
    Notice,
}

/// Where the platform's colour for an amount (a Super Chat's price band)
/// goes on an event row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EventPriceColor {
    /// Nowhere: the skin's own colours only.
    #[default]
    None,
    /// The row's fill; its text turns black or white to stay readable.
    Fill,
    Border,
    /// The amount badge only.
    Badge,
}

/// The pill around an event's amount (`¥30`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HistoryEventBadge {
    pub color: ColorRef,
    pub text_color: ColorRef,
    pub radius: f32,
    pub border_color: Option<ColorRef>,
    pub border_width: f32,
}

impl Default for HistoryEventBadge {
    fn default() -> Self {
        Self {
            color: ColorRef::Role(ColorRole::Accent),
            text_color: ColorRef::Rgba(Rgba8::rgb(255, 255, 255)),
            radius: 999.0,
            border_color: None,
            border_width: 0.0,
        }
    }
}

/// How one kind of event row looks. A field left out falls back: from a
/// kind's own table to `[history.event]`, and from there to the message row.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct HistoryEventStyle {
    pub layout: Option<HistoryEventLayout>,
    pub color: Option<ColorRef>,
    pub border_color: Option<ColorRef>,
    pub border_width: Option<f32>,
    pub radius: Option<f32>,
    /// Horizontal, vertical.
    pub padding: Option<[f32; 2]>,
    pub text_color: Option<ColorRef>,
    pub name_color: Option<ColorRef>,
    /// A mark before the text.
    pub icon: Option<String>,
    pub icon_color: Option<ColorRef>,
    pub price_color: Option<EventPriceColor>,
    /// Opacity of the artwork behind the text.
    pub opacity: Option<f32>,
    /// Text size relative to the history text.
    pub text_scale: Option<f32>,
    pub badge: Option<HistoryEventBadge>,
    #[serde(flatten)]
    pub shape: ShapeSpec,
}

impl HistoryEventStyle {
    /// Whether the row paints a surface of its own instead of the bubble's.
    pub fn has_surface(&self) -> bool {
        self.color.is_some()
            || self.border_color.is_some()
            || self.border_width.is_some()
            || self.radius.is_some()
            || self.shape != ShapeSpec::default()
    }

    /// `self` with the fields `over` sets replaced.
    fn overlaid(&self, over: &Self) -> Self {
        let base = &self.shape;
        let top = &over.shape;
        Self {
            layout: over.layout.or(self.layout),
            color: over.color.or(self.color),
            border_color: over.border_color.or(self.border_color),
            border_width: over.border_width.or(self.border_width),
            radius: over.radius.or(self.radius),
            padding: over.padding.or(self.padding),
            text_color: over.text_color.or(self.text_color),
            name_color: over.name_color.or(self.name_color),
            icon: over.icon.clone().or_else(|| self.icon.clone()),
            icon_color: over.icon_color.or(self.icon_color),
            price_color: over.price_color.or(self.price_color),
            opacity: over.opacity.or(self.opacity),
            text_scale: over.text_scale.or(self.text_scale),
            badge: over.badge.clone().or_else(|| self.badge.clone()),
            shape: ShapeSpec {
                material: top.material.clone().or_else(|| base.material.clone()),
                border_material: top
                    .border_material
                    .clone()
                    .or_else(|| base.border_material.clone()),
                contour: top.contour.or(base.contour),
                // A kind that recolours its fill does not keep the gradient
                // painted over the shared one.
                gradient: top
                    .gradient
                    .clone()
                    .or_else(|| base.gradient.clone().filter(|_| over.color.is_none())),
                radii: top.radii.or(base.radii.filter(|_| over.radius.is_none())),
                border_widths: top
                    .border_widths
                    .or(base.border_widths.filter(|_| over.border_width.is_none())),
                border_style: if top.border_style == BorderStyleSpec::default() {
                    base.border_style
                } else {
                    top.border_style
                },
                shadows: if top.shadows.is_empty() {
                    base.shadows.clone()
                } else {
                    top.shadows.clone()
                },
            },
        }
    }
}

/// `[history.event]`: gifts, paid messages and memberships in the list. Its
/// own fields dress every event; `gift`, `super_chat` and `member` override
/// them field by field.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct HistoryEvents {
    #[serde(flatten)]
    pub style: HistoryEventStyle,
    pub gift: Option<Box<HistoryEventStyle>>,
    pub super_chat: Option<Box<HistoryEventStyle>>,
    pub member: Option<Box<HistoryEventStyle>>,
}

impl HistoryEvents {
    /// The tables a skin wrote, with their field prefixes.
    pub fn styles(&self) -> impl Iterator<Item = (&'static str, &HistoryEventStyle)> {
        [
            ("history.event", Some(&self.style)),
            ("history.event.gift", self.gift.as_deref()),
            ("history.event.super_chat", self.super_chat.as_deref()),
            ("history.event.member", self.member.as_deref()),
        ]
        .into_iter()
        .filter_map(|(field, style)| Some((field, style?)))
    }

    /// The style of one kind of event, its fallbacks to `[history.event]`
    /// applied.
    pub fn resolve(&self, kind: nanatype_model::EventKind) -> HistoryEventStyle {
        use nanatype_model::EventKind;
        let over = match kind {
            EventKind::Gift => &self.gift,
            EventKind::SuperChat => &self.super_chat,
            EventKind::Member => &self.member,
            EventKind::Notice => &None,
        };
        match over {
            Some(over) => self.style.overlaid(over),
            None => self.style.clone(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AvatarShape {
    #[default]
    Circle,
    Square,
    None,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HistoryAvatar {
    pub shape: AvatarShape,
    pub size: f32,
    pub ring_color: Option<ColorRef>,
    pub ring_width: f32,
    /// A speaker's fallback avatar (no picture): a flat fill instead of
    /// the accent gradient.
    pub color: Option<ColorRef>,
    /// Corner radius of a square avatar; default 18% of the size.
    pub radius: Option<f32>,
}

impl Default for HistoryAvatar {
    fn default() -> Self {
        Self {
            shape: AvatarShape::Circle,
            size: 40.0,
            ring_color: None,
            ring_width: 0.0,
            color: None,
            radius: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HistoryEntrance {
    None,
    #[default]
    SlideUp,
    Fade,
    /// In from the left edge.
    SlideLeft,
    /// In from the right edge.
    SlideRight,
    /// Down from above, like something let go.
    Drop,
    /// Grows out of its lower corner.
    Pop,
    /// Lands from slightly larger, like a stamp.
    Stamp,
    /// Opens downwards from its top edge, like a folded sheet.
    Unfold,
    /// Set down at a slight angle and straightened.
    Tilt,
}

/// The curve a new row settles on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HistoryEase {
    /// Quick out, soft landing.
    #[default]
    Smooth,
    /// Slow at both ends.
    Gentle,
    /// Runs a little past its place and settles back.
    Overshoot,
    Linear,
}

/// Where rows sit across the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HistoryAlign {
    #[default]
    Start,
    /// Name and line centred, like subtitles or verse.
    Center,
}

/// A rule in the gap between two speakers' rows.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HistorySeparator {
    pub color: ColorRef,
    pub width: f32,
    /// Space kept clear at both ends.
    pub inset: f32,
    /// Fade out towards both ends instead of ending square.
    pub fade: bool,
}

impl Default for HistorySeparator {
    fn default() -> Self {
        Self {
            color: ColorRef::Role(ColorRole::Border),
            width: 1.0,
            inset: 0.0,
            fade: false,
        }
    }
}

/// Older rows step back: each row above the newest loses `step` of its
/// opacity, down to `floor`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HistoryRecede {
    pub step: f32,
    pub floor: f32,
}

impl Default for HistoryRecede {
    fn default() -> Self {
        Self {
            step: 0.12,
            floor: 0.4,
        }
    }
}

impl HistoryRecede {
    /// The opacity of the row `rank` places above the newest.
    pub fn opacity(&self, rank: usize) -> f32 {
        (1.0 - self.step * rank as f32).clamp(self.floor.clamp(0.0, 1.0), 1.0)
    }
}

/// A pill behind the speaker's name in the history list.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HistoryNamePlate {
    pub color: ColorRef,
    pub text_color: ColorRef,
    pub radius: f32,
    pub padding: [f32; 2],
    pub border_color: Option<ColorRef>,
    pub border_width: f32,
    #[serde(flatten)]
    pub shape: ShapeSpec,
}

impl Default for HistoryNamePlate {
    fn default() -> Self {
        Self {
            color: ColorRef::Role(ColorRole::Name),
            text_color: ColorRef::Role(ColorRole::NameText),
            radius: 10.0,
            padding: [9.0, 2.0],
            border_color: None,
            border_width: 0.0,
            shape: ShapeSpec::default(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HistoryLayout {
    /// Name and time above the bubble.
    #[default]
    Stack,
    /// Name, line and time side by side on one row, like a chat log.
    Inline,
}

/// A surface behind the whole history list.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HistoryPanel {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub surface: Option<crate::SurfaceRole>,
    pub color: Rgba8,
    pub border_color: Option<ColorRef>,
    pub border_width: f32,
    pub radius: f32,
    #[serde(flatten)]
    pub shape: ShapeSpec,
    /// List inset inside the panel: `[left, top, right, bottom]`.
    pub padding: [f32; 4],
    /// Space around the panel inside the window: `[top, right, bottom, left]`.
    pub margin: [f32; 4],
}

impl Default for HistoryPanel {
    fn default() -> Self {
        Self {
            surface: None,
            color: Rgba8::rgba(0, 0, 0, 0),
            border_color: None,
            border_width: 0.0,
            radius: 0.0,
            shape: ShapeSpec::default(),
            padding: [12.0; 4],
            margin: [0.0; 4],
        }
    }
}

/// A header bar across the top of the history panel.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HistoryTitle {
    pub text: String,
    pub color: Rgba8,
    pub size: f32,
    pub weight: u16,
    pub background: Rgba8,
    pub height: f32,
    /// Horizontal inset of the text.
    pub padding: f32,
}

impl Default for HistoryTitle {
    fn default() -> Self {
        Self {
            text: "HISTORY".into(),
            color: Rgba8::rgb(96, 98, 102),
            size: 20.0,
            weight: 600,
            background: Rgba8::rgba(0, 0, 0, 0),
            height: 40.0,
            padding: 16.0,
        }
    }
}

/// The live-chat-style list: avatar, name, then a bubble per line.
/// Explicit `[history.bubble]` configuration; can bind to a `DesignSystem` surface role
/// while retaining per-field overrides. Resolved into `History::bubble_*` fields at load/finalize.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct HistoryBubble {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub surface: Option<crate::SurfaceRole>,
    pub color: Option<Rgba8>,
    pub border: Option<Rgba8>,
    pub border_width: Option<f32>,
    pub radius: Option<f32>,
    pub padding: Option<[f32; 2]>,
    pub frame: Option<NineSlice>,
    pub material: Option<String>,
    pub contour: Option<ContourPreset>,
    pub gradient: Option<GradientSpec>,
    pub radii: Option<[f32; 4]>,
    pub shadows: Option<Vec<ShadowSpec>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct History {
    /// Whether consecutive messages from one author share their header.
    pub group_speakers: bool,
    /// Panel-less window padding: left, top, right, bottom.
    pub padding: [f32; 4],
    /// Panel-less window margin: top, right, bottom, left.
    pub margin: [f32; 4],
    /// Extra horizontal room around each row.
    pub row_padding: f32,
    /// Additional width reserved beside the text column (independent of row paint).
    pub column_inset: f32,
    pub width: f32,
    pub height: f32,
    pub avatar: HistoryAvatar,
    pub name_color: Rgba8,
    pub name_size: f32,
    pub name_stroke: Option<TextStrokeSpec>,
    pub bubble_color: Rgba8,
    pub bubble_border: Option<Rgba8>,
    pub bubble_radius: f32,
    pub bubble_padding: [f32; 2],
    pub bubble_frame: Option<NineSlice>,
    pub bubble_material: Option<String>,
    pub bubble_contour: Option<ContourPreset>,
    pub text: TextSpec,
    pub gap: f32,
    pub entrance: HistoryEntrance,
    /// How long a new row takes to settle, and the rows above it to move.
    pub entrance_ms: u16,
    pub entrance_ease: HistoryEase,
    pub time_color: Rgba8,
    pub bubble_gradient: Option<GradientSpec>,
    pub bubble_radii: Option<[f32; 4]>,
    pub bubble_border_width: f32,
    pub bubble_shadows: Vec<ShadowSpec>,
    pub name_plate: Option<HistoryNamePlate>,
    pub layout: HistoryLayout,
    /// Width of the name column in the inline layout.
    pub name_width: f32,
    pub name_weight: u16,
    /// Defaults to two points under the name.
    pub time_size: Option<f32>,
    /// Show `HH:MM:SS` instead of `HH:MM`.
    pub time_seconds: bool,
    pub panel: Option<HistoryPanel>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bubble: Option<HistoryBubble>,
    pub title: Option<HistoryTitle>,
    /// Decorations placed on the panel (or the window, without one).
    pub decor: Vec<DecorSpec>,
    /// Leave out the line still on the dialogue box until it clears; the
    /// user's setting can override this.
    pub hide_latest: bool,
    /// Live-chat rows.
    pub chat: HistoryChatSpec,
    /// Gift, paid-message and membership rows; `None` shows them as chat.
    pub event: Option<HistoryEvents>,
    /// The chat message a row answers, quoted above its bubble.
    pub reply: ReplySpec,
    /// How a speaker's name is written, `{name}` standing for it:
    /// `"【{name}】"`, `"{name}@live:~$"`.
    pub name_format: Option<String>,
    pub align: HistoryAlign,
    pub separator: Option<HistorySeparator>,
    pub recede: Option<HistoryRecede>,
}

impl History {
    /// `author` as this skin writes names.
    pub fn name(&self, author: &str) -> String {
        match &self.name_format {
            Some(format) if format.contains("{name}") => format.replace("{name}", author),
            _ => author.to_owned(),
        }
    }
}

impl Default for History {
    fn default() -> Self {
        Self {
            group_speakers: true,
            padding: [4.0, 8.0, 4.0, 8.0],
            margin: [8.0; 4],
            row_padding: 0.0,
            column_inset: 0.0,
            width: 420.0,
            height: 560.0,
            avatar: HistoryAvatar::default(),
            name_color: Rgba8::rgb(0, 0, 0),
            name_size: 14.0,
            name_stroke: None,
            bubble_color: Rgba8::rgba(0, 0, 0, 0),
            bubble_border: None,
            bubble_radius: 0.0,
            bubble_padding: [12.0, 8.0],
            bubble_frame: None,
            bubble_material: None,
            bubble_contour: None,
            text: TextSpec {
                size: 18.0,
                line_height: 1.45,
                ..TextSpec::default()
            },
            gap: 10.0,
            entrance: HistoryEntrance::None,
            entrance_ms: 220,
            entrance_ease: HistoryEase::Smooth,
            time_color: Rgba8::rgb(96, 96, 96),
            bubble_gradient: None,
            bubble_radii: None,
            bubble_border_width: 0.0,
            bubble_shadows: Vec::new(),
            name_plate: None,
            layout: HistoryLayout::Stack,
            name_width: 96.0,
            name_weight: 700,
            time_size: None,
            time_seconds: false,
            panel: None,
            bubble: None,
            title: None,
            decor: Vec::new(),
            hide_latest: false,
            chat: HistoryChatSpec::default(),
            event: None,
            reply: ReplySpec::default(),
            name_format: None,
            align: HistoryAlign::Start,
            separator: None,
            recede: None,
        }
    }
}
