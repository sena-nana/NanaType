//! History / chat-log manifest specs (`History`, `HistoryPanel`, `HistoryBubble`,
//! `HistoryTitle`, `HistoryEvents`, `HistoryAvatar`, etc.).

use super::dialogue::{ReplySpec, TextSpec};
use super::{Edges, NineSlice, Rgba8, ShapeSpec, TextStrokeSpec, ThemeColor};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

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

/// How one kind of event row looks. A field left out falls back: from a
/// kind's own table to `[history.event]`, and from there to the message row.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct HistoryEventStyle {
    pub layout: Option<HistoryEventLayout>,
    /// A mark before the text.
    pub icon: Option<String>,
    pub price_color: Option<EventPriceColor>,
    /// Opacity of the artwork behind the text.
    pub opacity: Option<f32>,
    /// Text size relative to the history text.
    pub text_scale: Option<f32>,
    /// Shows the amount as a pill (part `event-badge`).
    pub badge: Option<bool>,
}

impl HistoryEventStyle {
    /// `over` on top of this style, one property at a time.
    fn overlaid(&self, over: &Self) -> Self {
        Self {
            layout: over.layout.or(self.layout),
            icon: over.icon.clone().or_else(|| self.icon.clone()),
            price_color: over.price_color.or(self.price_color),
            opacity: over.opacity.or(self.opacity),
            text_scale: over.text_scale.or(self.text_scale),
            badge: over.badge.or(self.badge),
        }
    }
}

/// What the stylesheet declares for the rows of one kind of event.
#[derive(Debug, Clone, PartialEq)]
pub struct HistoryEventColors {
    /// The row's bubble is painted unlike a message's.
    pub has_surface: bool,
    pub fill: Rgba8,
    pub text: Rgba8,
    pub name: Rgba8,
    pub icon: Option<Rgba8>,
    pub badge: Option<Rgba8>,
    pub badge_text: Option<Rgba8>,
    pub padding: Edges,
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
    #[serde(skip)]
    pub colors: BTreeMap<nanatype_model::EventKind, HistoryEventColors>,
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
        match self.of(kind) {
            Some(over) => self.style.overlaid(over),
            None => self.style.clone(),
        }
    }

    /// The table one kind of event has of its own.
    pub fn of(&self, kind: nanatype_model::EventKind) -> Option<&HistoryEventStyle> {
        use nanatype_model::EventKind;
        match kind {
            EventKind::Gift => self.gift.as_deref(),
            EventKind::SuperChat => self.super_chat.as_deref(),
            EventKind::Member => self.member.as_deref(),
            EventKind::Notice => None,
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

impl AvatarShape {
    /// The shape as a stylesheet's `data-shape` spells it.
    pub fn token(self) -> &'static str {
        match self {
            Self::Circle => "circle",
            Self::Square => "square",
            Self::None => "none",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HistoryAvatar {
    pub shape: AvatarShape,
    #[serde(skip)]
    pub size: f32,
    #[serde(skip)]
    pub ring_color: Option<ThemeColor>,
    #[serde(skip)]
    pub ring_width: f32,
    /// A speaker's fallback avatar (no picture): a flat fill instead of
    /// the accent gradient.
    #[serde(skip)]
    pub color: Option<ThemeColor>,
    /// Corner radius of a square avatar; default 18% of the size.
    #[serde(skip)]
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
#[derive(Debug, Clone, PartialEq)]
pub struct HistoryNamePlate {
    pub color: ThemeColor,
    pub text_color: ThemeColor,
    pub radius: f32,
    pub padding: [f32; 2],
    pub border_color: Option<ThemeColor>,
    pub border_width: f32,
    pub shape: ShapeSpec,
}

impl Default for HistoryNamePlate {
    fn default() -> Self {
        Self {
            color: ThemeColor::Name,
            text_color: ThemeColor::NameText,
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
#[derive(Debug, Clone, PartialEq)]
pub struct HistoryPanel {
    pub color: Rgba8,
    pub border_color: Option<ThemeColor>,
    pub border_width: f32,
    pub radius: f32,
    pub shape: ShapeSpec,
}

impl Default for HistoryPanel {
    fn default() -> Self {
        Self {
            color: Rgba8::rgba(0, 0, 0, 0),
            border_color: None,
            border_width: 0.0,
            radius: 0.0,
            shape: ShapeSpec::default(),
        }
    }
}

/// A header bar across the top of the history panel.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HistoryTitle {
    pub text: String,
    #[serde(skip)]
    pub color: Rgba8,
    #[serde(skip)]
    pub size: f32,
    #[serde(skip)]
    pub weight: u16,
    #[serde(skip)]
    pub background: Rgba8,
    #[serde(skip)]
    pub height: f32,
    /// Horizontal inset of the text.
    #[serde(skip)]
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

/// `[history.bubble]`: message bubble surface for the history list.
/// Can bind to a `DesignSystem` surface role while retaining per-field overrides.
#[derive(Debug, Clone, PartialEq)]
pub struct HistoryBubble {
    pub color: Rgba8,
    pub border: Option<Rgba8>,
    pub border_width: f32,
    pub radius: f32,
    pub padding: Edges,
    pub frame: Option<NineSlice>,
    pub shape: ShapeSpec,
}

impl Default for HistoryBubble {
    fn default() -> Self {
        Self {
            color: Rgba8::rgba(0, 0, 0, 0),
            border: None,
            border_width: 0.0,
            radius: 0.0,
            padding: Edges::vh(8.0, 12.0),
            frame: None,
            shape: ShapeSpec::default(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct History {
    /// Whether consecutive messages from one author share their header.
    pub group_speakers: bool,
    /// Panel-less window padding (`top, right, bottom, left`).
    #[serde(skip)]
    pub padding: Edges,
    /// Panel-less window margin (`top, right, bottom, left`).
    #[serde(skip)]
    pub margin: Edges,
    /// Extra horizontal room around each row.
    #[serde(skip)]
    pub row_padding: f32,
    /// Additional width reserved beside the text column (independent of row paint).
    pub column_inset: f32,
    pub width: f32,
    pub height: f32,
    pub avatar: HistoryAvatar,
    #[serde(skip)]
    pub name_color: Rgba8,
    #[serde(skip)]
    pub name_size: f32,
    #[serde(skip)]
    pub name_stroke: Option<TextStrokeSpec>,
    #[serde(skip)]
    pub bubble: HistoryBubble,
    #[serde(skip)]
    pub text: TextSpec,
    #[serde(skip)]
    pub gap: f32,
    pub entrance: HistoryEntrance,
    /// How long a new row takes to settle, and the rows above it to move.
    pub entrance_ms: u16,
    pub entrance_ease: HistoryEase,
    #[serde(skip)]
    pub time_color: Rgba8,
    #[serde(skip)]
    pub name_plate: Option<HistoryNamePlate>,
    pub layout: HistoryLayout,
    /// Width of the name column in the inline layout.
    pub name_width: f32,
    #[serde(skip)]
    pub name_weight: u16,
    /// Defaults to two points under the name.
    #[serde(skip)]
    pub time_size: Option<f32>,
    /// Show `HH:MM:SS` instead of `HH:MM`.
    pub time_seconds: bool,
    #[serde(skip)]
    pub panel: Option<HistoryPanel>,
    pub title: Option<HistoryTitle>,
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
            padding: Edges::vh(8.0, 4.0),
            margin: Edges::all(8.0),
            row_padding: 0.0,
            column_inset: 0.0,
            width: 420.0,
            height: 560.0,
            avatar: HistoryAvatar::default(),
            name_color: Rgba8::rgb(0, 0, 0),
            name_size: 14.0,
            name_stroke: None,
            bubble: HistoryBubble::default(),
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
            name_plate: None,
            layout: HistoryLayout::Stack,
            name_width: 96.0,
            name_weight: 700,
            time_size: None,
            time_seconds: false,
            panel: None,
            title: None,
            hide_latest: false,
            chat: HistoryChatSpec::default(),
            event: None,
            reply: ReplySpec::default(),
            name_format: None,
            align: HistoryAlign::Start,
            recede: None,
        }
    }
}
