//! Declarative scene template and type-safe data binding IR.
//!
//! Templates describe scene composition (`dialogue`, `history`, `lyrics`,
//! `now_playing`, or third-party templates) as a pure declarative tree of
//! layout primitives, bound to typed host/plugin/parameter paths and styled by
//! the active skin's [`DesignSystem`].

use std::collections::{BTreeMap, HashSet};
use std::fmt;
use std::sync::OnceLock;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::design_system::{DesignSystem, SurfaceRole, TextRole, ThemeColor};
use crate::load::SkinDiagnostic;
use crate::manifest::{
    Anchor, DecorLayer, DecorSpec, FileKind, Len, Localized, Skin, TailSpec, TextAlign,
};
use crate::package::{PackageCapability, PackageManifest, clean_resource_path, valid_id};
use crate::params::{ParamGroup, ParamSpec, ParamType, PresetSpec, validate_schema};
use crate::skin_kit::{KitComponent, KitDensity};
use crate::wgsl::{ShaderActive, ShaderEffect};

pub const MAX_TEMPLATE_SFC_BYTES: u64 = 512 * 1024;

pub const TEMPLATE_DIALOGUE: &str = "nanatype.dialogue";
pub const TEMPLATE_HISTORY: &str = "nanatype.history";
/// The viewer danmaku log overlay.
pub const TEMPLATE_DANMAKU: &str = "nanatype.danmaku";
pub const TEMPLATE_LYRICS: &str = "nanatype.lyrics";
pub const TEMPLATE_NOW_PLAYING: &str = "nanatype.now_playing";
pub const TEMPLATE_SUPERCHAT_BOARD: &str = "nanatype.superchat_board";
pub const TEMPLATE_GIFT_ALERT: &str = "nanatype.gift_alert";
pub const TEMPLATE_GOAL_BAR: &str = "nanatype.goal_bar";
pub const TEMPLATE_VOTE: &str = "nanatype.vote";
pub const TEMPLATE_SONG_QUEUE: &str = "nanatype.song_queue";
pub const TEMPLATE_COUNTER: &str = "nanatype.counter";
pub const TEMPLATE_COUNTDOWN: &str = "nanatype.countdown";
pub const TEMPLATE_CLOCK: &str = "nanatype.clock";
pub const TEMPLATE_TODO: &str = "nanatype.todo";
pub const TEMPLATE_CAPTIONS: &str = "nanatype.captions";
pub const TEMPLATE_SUPPORTERS: &str = "nanatype.supporters";
pub const TEMPLATE_TICKER: &str = "nanatype.ticker";

pub const MAX_TEMPLATES_PER_PACKAGE: usize = 16;
pub const MAX_TEMPLATE_NODES: usize = 128;
pub const MAX_TEMPLATE_DEPTH: usize = 16;
pub const MAX_TEMPLATE_RESPONSIVE_RULES: usize = 16;
pub const MAX_CONDITION_DEPTH: usize = 8;
pub const MAX_INTERPOLATION_PARTS: usize = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BindingNamespace {
    Dialogue,
    Media,
    Lyrics,
    History,
    Partner,
    Plugin,
    Param,
    Item,
    Overlay,
    Chat,
    Clock,
    Stream,
    State,
}

impl BindingNamespace {
    fn from_prefix(ns: &str) -> Option<Self> {
        Some(match ns {
            "dialogue" => Self::Dialogue,
            "media" => Self::Media,
            "lyrics" => Self::Lyrics,
            "history" => Self::History,
            "partner" => Self::Partner,
            "plugin" => Self::Plugin,
            "param" => Self::Param,
            "item" => Self::Item,
            "overlay" => Self::Overlay,
            "chat" => Self::Chat,
            "clock" => Self::Clock,
            "stream" => Self::Stream,
            "state" => Self::State,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BindingKind {
    String,
    RichDocument,
    Number,
    Progress,
    Bool,
    Color,
    Image,
    List,
    Any,
}

impl BindingKind {
    pub fn matches(self, expected: Self) -> bool {
        self == Self::Any
            || expected == Self::Any
            || self == expected
            || (expected == Self::RichDocument && self == Self::String)
            || (expected == Self::String && matches!(self, Self::Number | Self::Progress))
            || (expected == Self::Progress && self == Self::Number)
    }
}

/// Validated data binding path such as `media.title`, `lyrics.current`,
/// `param.show_cover`, `plugin.example.counter.count`, or `item.text`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct BindingPath(String);

impl BindingPath {
    pub fn parse(raw: &str) -> Result<Self, String> {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.len() > 128 {
            return Err(format!("invalid binding path `{raw}`"));
        }
        let mut segments = trimmed.split('.');
        let ns_str = segments
            .next()
            .ok_or_else(|| format!("invalid binding path `{raw}`"))?;
        let ns = BindingNamespace::from_prefix(ns_str)
            .ok_or_else(|| format!("unknown binding namespace `{ns_str}` in `{raw}`"))?;
        let rest: Vec<&str> = segments.collect();
        let seg_ok = if ns == BindingNamespace::State {
            rest.iter().all(|s| valid_state_segment(s))
        } else {
            rest.iter().all(|s| valid_segment(s))
        };
        if rest.is_empty() || !seg_ok {
            return Err(format!("invalid binding segments in `{raw}`"));
        }
        if ns == BindingNamespace::Param && rest.len() != 1 {
            return Err(format!("param binding must be `param.<id>`, got `{raw}`"));
        }
        if ns == BindingNamespace::Plugin && rest.len() < 2 {
            return Err(format!(
                "plugin binding must include plugin and field, got `{raw}`"
            ));
        }
        Ok(Self(trimmed.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn namespace(&self) -> BindingNamespace {
        BindingNamespace::from_prefix(self.0.split('.').next().unwrap_or(""))
            .expect("validated on construction")
    }

    pub fn param_id(&self) -> Option<&str> {
        (self.namespace() == BindingNamespace::Param)
            .then(|| self.0.strip_prefix("param."))
            .flatten()
    }
}

fn valid_segment(s: &str) -> bool {
    (1..=48).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
}

fn valid_state_segment(s: &str) -> bool {
    (1..=48).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

impl fmt::Display for BindingPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl Serialize for BindingPath {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for BindingPath {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::parse(&text).map_err(serde::de::Error::custom)
    }
}

/// Static host schema lookup for built-in binding paths.
pub fn host_binding_kind(path: &str) -> Option<BindingKind> {
    match path {
        // dialogue
        "dialogue.document" => Some(BindingKind::RichDocument),
        "dialogue.text"
        | "dialogue.speaker.name"
        | "dialogue.reply.text"
        | "dialogue.reply.author" => Some(BindingKind::String),
        "dialogue.speaker.color" => Some(BindingKind::Color),
        "dialogue.has_speaker"
        | "dialogue.has_portrait"
        | "dialogue.has_reply"
        | "dialogue.waiting"
        | "dialogue.visible"
        | "dialogue.empty" => Some(BindingKind::Bool),
        "dialogue.portrait" | "dialogue.reply.avatar" => Some(BindingKind::Image),

        // media
        "media.title" | "media.artist" | "media.album" | "media.status" | "media.app_name" => {
            Some(BindingKind::String)
        }
        "media.cover" => Some(BindingKind::Image),
        "media.cover_accent" => Some(BindingKind::Color),
        "media.has_cover" | "media.playing" | "media.paused" | "media.has_track" => {
            Some(BindingKind::Bool)
        }
        "media.position_ms" | "media.duration_ms" => Some(BindingKind::Number),
        "media.progress" => Some(BindingKind::Progress),

        // lyrics
        "lyrics.current_doc" => Some(BindingKind::RichDocument),
        "lyrics.current" | "lyrics.secondary" | "lyrics.next" => Some(BindingKind::String),
        "lyrics.lines" => Some(BindingKind::List),
        "lyrics.has_lyrics"
        | "lyrics.has_synced"
        | "lyrics.has_secondary"
        | "lyrics.is_interlude" => Some(BindingKind::Bool),

        // history
        "history.items" => Some(BindingKind::List),
        "history.title" => Some(BindingKind::String),
        "history.has_items" => Some(BindingKind::Bool),

        // partner
        "partner.document" | "partner.doc" => Some(BindingKind::RichDocument),
        "partner.text" | "partner.speaker.name" | "partner.name" => Some(BindingKind::String),
        "partner.speaker.color" | "partner.accent" => Some(BindingKind::Color),
        "partner.has_speaker"
        | "partner.waiting"
        | "partner.visible"
        | "partner.connected"
        | "partner.speaking"
        | "partner.typing" => Some(BindingKind::Bool),
        "partner.portrait" | "partner.avatar" => Some(BindingKind::Image),
        "partner.seat" => Some(BindingKind::Number),

        // overlay
        "overlay.width" | "overlay.height" => Some(BindingKind::Number),
        "overlay.is_portrait" | "overlay.is_single_line" | "overlay.is_vertical" => {
            Some(BindingKind::Bool)
        }

        // live chat (paid events and danmaku)
        "chat.superchats" | "chat.supporters" | "chat.messages" => Some(BindingKind::List),
        "chat.has_superchats"
        | "chat.has_supporters"
        | "chat.has_messages"
        | "chat.has_gift"
        | "chat.has_member"
        | "chat.has_superchat"
        | "chat.has_latest" => Some(BindingKind::Bool),
        "chat.superchat_count"
        | "chat.superchat_total"
        | "chat.gift_count"
        | "chat.gift_total"
        | "chat.member_count"
        | "chat.member_total"
        | "chat.revenue_total"
        | "chat.message_count" => Some(BindingKind::Number),
        // danmaku votes and song requests
        "chat.vote.options" | "chat.songs" => Some(BindingKind::List),
        "chat.vote.active"
        | "chat.vote.open"
        | "chat.vote.closed"
        | "chat.vote.has_timer"
        | "chat.vote.has_leader"
        | "chat.has_songs"
        | "chat.has_now_song"
        | "chat.now_song.has_avatar" => Some(BindingKind::Bool),
        "chat.vote.title" | "chat.vote.leader" | "chat.now_song.song" | "chat.now_song.user" => {
            Some(BindingKind::String)
        }
        "chat.vote.total"
        | "chat.vote.remaining_ms"
        | "chat.vote.option_count"
        | "chat.song_count" => Some(BindingKind::Number),
        "chat.now_song.avatar" => Some(BindingKind::Image),
        // keywords counted in danmaku
        "chat.keywords" => Some(BindingKind::List),
        "chat.has_keywords" => Some(BindingKind::Bool),
        "chat.keyword_total" => Some(BindingKind::Number),
        p if p.starts_with("chat.") => chat_slot_kind(p),

        // wall clock and session time
        "clock.time" | "clock.time_seconds" | "clock.date" => Some(BindingKind::String),
        "clock.hour" | "clock.minute" | "clock.second" | "clock.weekday" | "clock.unix_ms"
        | "clock.session_ms" => Some(BindingKind::Number),

        // stream widgets, captions and OBS
        "stream.todos" => Some(BindingKind::List),
        "stream.counter.label"
        | "stream.countdown.label"
        | "stream.caption.text"
        | "stream.obs.scene" => Some(BindingKind::String),
        "stream.counter.value"
        | "stream.countdown.remaining_ms"
        | "stream.countdown.total_ms"
        | "stream.todo_count"
        | "stream.todo_done" => Some(BindingKind::Number),
        "stream.countdown.progress" | "stream.todo_progress" => Some(BindingKind::Progress),
        "stream.countdown.active"
        | "stream.countdown.running"
        | "stream.countdown.paused"
        | "stream.countdown.done"
        | "stream.countdown.has_label"
        | "stream.counter.has_label"
        | "stream.has_todos"
        | "stream.caption.active"
        | "stream.caption.partial"
        | "stream.obs.connected" => Some(BindingKind::Bool),
        _ => None,
    }
}

/// `chat.gift.*`, `chat.member.*`, `chat.superchat.*` and `chat.latest.*`:
/// the latest event of that kind, with the same fields as a chat list item.
fn chat_slot_kind(path: &str) -> Option<BindingKind> {
    let rest = path.strip_prefix("chat.")?;
    let (slot, field) = rest.split_once('.')?;
    if !matches!(slot, "gift" | "member" | "superchat" | "latest") {
        return None;
    }
    Some(match field {
        "user" | "text" | "amount" | "gift" | "kind" | "platform" => BindingKind::String,
        "avatar" => BindingKind::Image,
        "num" | "price" | "tier" | "guard" | "at_ms" | "remaining_ms" => BindingKind::Number,
        "remaining" => BindingKind::Progress,
        "fresh" | "has_avatar" | "has_text" => BindingKind::Bool,
        _ => return None,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ValueFormatter {
    #[default]
    None,
    DurationMmSs,
    Percent,
    Upper,
    Lower,
    Integer,
}

impl ValueFormatter {
    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim() {
            "mm:ss" => Ok(Self::DurationMmSs),
            "percent" => Ok(Self::Percent),
            "upper" => Ok(Self::Upper),
            "lower" => Ok(Self::Lower),
            "int" => Ok(Self::Integer),
            other => Err(format!("unknown value formatter `{other}`")),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "",
            Self::DurationMmSs => "mm:ss",
            Self::Percent => "percent",
            Self::Upper => "upper",
            Self::Lower => "lower",
            Self::Integer => "int",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TextPart {
    Literal(String),
    Binding {
        path: BindingPath,
        formatter: ValueFormatter,
    },
}

/// Text content with `{path}` or `{path|formatter}` interpolation and `{{` /
/// `}}` literal braces.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct TextTemplate(pub String);

impl TextTemplate {
    pub fn parse_parts(&self) -> Result<Vec<TextPart>, String> {
        let mut parts = Vec::new();
        let mut lit = String::new();
        let mut chars = self.0.chars().peekable();
        let mut binding_count = 0usize;

        while let Some(ch) = chars.next() {
            match ch {
                '{' => {
                    if chars.peek() == Some(&'{') {
                        chars.next();
                        lit.push('{');
                        continue;
                    }
                    if !lit.is_empty() {
                        parts.push(TextPart::Literal(std::mem::take(&mut lit)));
                    }
                    let mut expr = String::new();
                    let mut closed = false;
                    for c in chars.by_ref() {
                        if c == '}' {
                            closed = true;
                            break;
                        }
                        if c == '{' {
                            return Err("nested `{` inside interpolation".into());
                        }
                        expr.push(c);
                    }
                    if !closed {
                        return Err("unclosed `{` in text template".into());
                    }
                    let (path_str, formatter) = match expr.split_once('|') {
                        Some((p, fmt_str)) => (p, ValueFormatter::parse(fmt_str)?),
                        None => (expr.as_str(), ValueFormatter::None),
                    };
                    let path = BindingPath::parse(path_str)?;
                    binding_count += 1;
                    if binding_count > MAX_INTERPOLATION_PARTS {
                        return Err(format!(
                            "at most {MAX_INTERPOLATION_PARTS} interpolation placeholders per text node"
                        ));
                    }
                    parts.push(TextPart::Binding { path, formatter });
                }
                '}' => {
                    if chars.peek() == Some(&'}') {
                        chars.next();
                        lit.push('}');
                    } else {
                        return Err("unmatched `}` in text template".into());
                    }
                }
                _ => lit.push(ch),
            }
        }
        if !lit.is_empty() {
            parts.push(TextPart::Literal(lit));
        }
        Ok(parts)
    }
}

impl From<&str> for TextTemplate {
    fn from(s: &str) -> Self {
        Self(s.to_owned())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ConditionLiteral {
    Bool(bool),
    Number(f64),
    String(String),
}

impl ConditionLiteral {
    fn parse_shorthand(raw: &str) -> Self {
        let trimmed = raw.trim();
        if trimmed == "true" {
            Self::Bool(true)
        } else if trimmed == "false" {
            Self::Bool(false)
        } else if let Ok(n) = trimmed.parse::<f64>()
            && n.is_finite()
        {
            Self::Number(n)
        } else {
            let unquoted = trimmed
                .strip_prefix('"')
                .and_then(|s| s.strip_suffix('"'))
                .or_else(|| {
                    trimmed
                        .strip_prefix('\'')
                        .and_then(|s| s.strip_suffix('\''))
                })
                .unwrap_or(trimmed);
            Self::String(unquoted.to_owned())
        }
    }
}

/// Declarative boolean visibility condition.
///
/// Accepts string shorthands (`"media.has_cover"`, `"!media.paused"`,
/// `"media.status == playing"`, `"param.mode != compact"`) as well as structured
/// boolean combinators (`{ all = [...] }`, `{ any = [...] }`, `{ not = ... }`).
#[derive(Debug, Clone, PartialEq)]
pub enum Condition {
    All(Vec<Condition>),
    Any(Vec<Condition>),
    Not(Box<Condition>),
    Truthy(BindingPath),
    Eq(BindingPath, ConditionLiteral),
    Ne(BindingPath, ConditionLiteral),
}

impl Condition {
    pub fn parse_shorthand(raw: &str) -> Result<Self, String> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err("empty condition".into());
        }
        if let Some((lhs, rhs)) = trimmed.split_once("==") {
            return Ok(Self::Eq(
                BindingPath::parse(lhs)?,
                ConditionLiteral::parse_shorthand(rhs),
            ));
        }
        if let Some((lhs, rhs)) = trimmed.split_once("!=") {
            return Ok(Self::Ne(
                BindingPath::parse(lhs)?,
                ConditionLiteral::parse_shorthand(rhs),
            ));
        }
        if let Some(rest) = trimmed.strip_prefix('!') {
            return Ok(Self::Not(Box::new(Self::Truthy(BindingPath::parse(rest)?))));
        }
        Ok(Self::Truthy(BindingPath::parse(trimmed)?))
    }

    pub fn depth(&self) -> usize {
        match self {
            Self::Truthy(_) | Self::Eq(_, _) | Self::Ne(_, _) => 1,
            Self::Not(inner) => 1 + inner.depth(),
            Self::All(list) | Self::Any(list) => {
                1 + list.iter().map(Self::depth).max().unwrap_or(0)
            }
        }
    }

    fn collect_paths<'a>(&'a self, out: &mut Vec<&'a BindingPath>) {
        match self {
            Self::Truthy(p) | Self::Eq(p, _) | Self::Ne(p, _) => out.push(p),
            Self::Not(inner) => inner.collect_paths(out),
            Self::All(list) | Self::Any(list) => {
                for item in list {
                    item.collect_paths(out);
                }
            }
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum ConditionSerde {
    Shorthand(String),
    All { all: Vec<Condition> },
    Any { any: Vec<Condition> },
    Not { not: Box<Condition> },
    Eq { eq: (BindingPath, ConditionLiteral) },
    Ne { ne: (BindingPath, ConditionLiteral) },
}

impl Serialize for Condition {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let repr = match self {
            Self::Truthy(p) => ConditionSerde::Shorthand(p.0.clone()),
            Self::Not(inner) => match &**inner {
                Self::Truthy(p) => ConditionSerde::Shorthand(format!("!{}", p.0)),
                _ => ConditionSerde::Not { not: inner.clone() },
            },
            Self::All(list) => ConditionSerde::All { all: list.clone() },
            Self::Any(list) => ConditionSerde::Any { any: list.clone() },
            Self::Eq(p, lit) => ConditionSerde::Eq {
                eq: (p.clone(), lit.clone()),
            },
            Self::Ne(p, lit) => ConditionSerde::Ne {
                ne: (p.clone(), lit.clone()),
            },
        };
        repr.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Condition {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = ConditionSerde::deserialize(deserializer)?;
        match raw {
            ConditionSerde::Shorthand(s) => {
                Self::parse_shorthand(&s).map_err(serde::de::Error::custom)
            }
            ConditionSerde::All { all } => Ok(Self::All(all)),
            ConditionSerde::Any { any } => Ok(Self::Any(any)),
            ConditionSerde::Not { not } => Ok(Self::Not(not)),
            ConditionSerde::Eq { eq: (p, l) } => Ok(Self::Eq(p, l)),
            ConditionSerde::Ne { ne: (p, l) } => Ok(Self::Ne(p, l)),
        }
    }
}

/// Dimension sizing in templates (`"auto"`, `"fill"`, `48`, or `"50%"`).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum SizeSpec {
    #[default]
    Auto,
    Fill,
    Px(f32),
    Percent(f32),
}

impl Serialize for SizeSpec {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Auto => serializer.serialize_str("auto"),
            Self::Fill => serializer.serialize_str("fill"),
            Self::Px(v) => serializer.serialize_f64(f64::from(*v)),
            Self::Percent(v) => serializer.serialize_str(&format!("{v}%")),
        }
    }
}

impl<'de> Deserialize<'de> for SizeSpec {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct V;
        impl serde::de::Visitor<'_> for V {
            type Value = SizeSpec;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("\"auto\", \"fill\", a px number, or a percentage like \"50%\"")
            }
            fn visit_i64<E: serde::de::Error>(self, v: i64) -> Result<SizeSpec, E> {
                Ok(SizeSpec::Px(v as f32))
            }
            fn visit_u64<E: serde::de::Error>(self, v: u64) -> Result<SizeSpec, E> {
                Ok(SizeSpec::Px(v as f32))
            }
            fn visit_f64<E: serde::de::Error>(self, v: f64) -> Result<SizeSpec, E> {
                Ok(SizeSpec::Px(v as f32))
            }
            fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<SizeSpec, E> {
                let t = v.trim();
                match t {
                    "auto" => Ok(SizeSpec::Auto),
                    "fill" => Ok(SizeSpec::Fill),
                    _ => match Len::parse_percent(t) {
                        Some(Len::Percent(p)) => Ok(SizeSpec::Percent(p)),
                        _ => Err(E::custom(format!("invalid size `{v}`"))),
                    },
                }
            }
        }
        deserializer.deserialize_any(V)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AxisAlign {
    #[default]
    Start,
    Center,
    End,
    Stretch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JustifyContent {
    #[default]
    Start,
    Center,
    End,
    SpaceBetween,
    SpaceAround,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PositionMode {
    #[default]
    Flow,
    Absolute,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImageFit {
    #[default]
    Cover,
    Contain,
    Fill,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProgressVariant {
    #[default]
    Bar,
    Ring,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RevealBindingMode {
    #[default]
    Dialogue,
    LyricsWordSync,
    LyricsLine,
    Instant,
}

/// Where a [`TemplateNode::DialogueNameplate`] stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NameplatePlacement {
    /// At the skin's anchor on the box, above the box's other layers.
    #[default]
    Anchored,
    /// In the text column before the text: a vertical plate that stands in
    /// the columns heads them.
    ColumnStart,
    /// In the text column after the text: a vertical plate mirrored to the
    /// left closes them.
    ColumnEnd,
}

/// What a [`TemplateNode::LogRowField`] shows of its row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LogField {
    /// The speaker's picture on their initial; a grouped follow-up keeps
    /// only its slot.
    Avatar,
    /// The speaker's name, on the skin's name plate if any.
    Name,
    /// Whether the speaker is the host or a viewer, once chat shares the
    /// history.
    Role,
    /// When the line was said.
    Time,
    /// The chat message the line answers.
    Reply,
    /// The line itself: reveal, stickers and the event's dress.
    Text,
    /// An event's mark (gift, paid message, membership, notice).
    Icon,
    /// An event's amount.
    Badge,
}

/// How a [`TemplateNode::LogRowSection`] lays out its children.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LogSection {
    /// The bubble (`[history]` bubble, or the event's card): its fill,
    /// border, frame and padding, as wide as its text allows.
    Bubble,
    /// A stacked row's column: header over bubble, centered when the skin
    /// centers rows.
    Entry,
    /// The name, role and time line, wrapping in a narrow window. Left out
    /// when the row shows neither name nor time.
    Header,
    /// The reply quote stacked over the bubble, when the row has a reply.
    Quoted,
    /// An event's icon and badge beside its text, when it has either.
    Marks,
    /// An inline row's column: the reply line over the line.
    Inline,
    /// An inline row's reply line, indented past the name column.
    InlineQuote,
    /// An inline row's line: name, text and time on one baseline.
    InlineLine,
    /// Takes the spare width, pushing what follows to the far edge.
    Fill,
    /// A card's avatar beside its text column.
    CardInner,
    /// A card's head over its text.
    CardText,
    /// A card's head: icon, name, amount and time.
    CardHead,
    /// A notice's single line.
    NoticeLine,
}

/// The row a [`TemplateNode::LogList`] builds for each kind of row.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LogRows {
    /// A chat or host line in a stacked log.
    #[serde(default = "standard_stacked_row")]
    pub stacked: TemplateNode,
    /// A chat or host line in an inline log (`[history] layout = "inline"`,
    /// in a window wide enough).
    #[serde(default = "standard_inline_row")]
    pub inline: TemplateNode,
    /// An event drawn as a card.
    #[serde(default = "standard_card_row")]
    pub card: TemplateNode,
    /// An event drawn as a notice.
    #[serde(default = "standard_notice_row")]
    pub notice: TemplateNode,
}

impl Default for LogRows {
    fn default() -> Self {
        Self {
            stacked: standard_stacked_row(),
            inline: standard_inline_row(),
            card: standard_card_row(),
            notice: standard_notice_row(),
        }
    }
}

fn field(field: LogField) -> TemplateNode {
    TemplateNode::LogRowField {
        id: None,
        when: None,
        layout: NodeLayout::default(),
        field,
    }
}

fn section(section: LogSection, children: Vec<TemplateNode>) -> TemplateNode {
    TemplateNode::LogRowSection {
        id: None,
        when: None,
        layout: NodeLayout::default(),
        section,
        children,
    }
}

fn log_row(children: Vec<TemplateNode>) -> TemplateNode {
    TemplateNode::LogRow {
        id: None,
        when: None,
        layout: NodeLayout::default(),
        children,
    }
}

fn marked_bubble() -> TemplateNode {
    section(
        LogSection::Bubble,
        vec![section(
            LogSection::Marks,
            vec![
                field(LogField::Icon),
                field(LogField::Badge),
                field(LogField::Text),
            ],
        )],
    )
}

/// Avatar, then the header over the quoted bubble.
pub fn standard_stacked_row() -> TemplateNode {
    log_row(vec![
        field(LogField::Avatar),
        section(
            LogSection::Entry,
            vec![
                section(
                    LogSection::Header,
                    vec![
                        field(LogField::Name),
                        field(LogField::Role),
                        field(LogField::Time),
                    ],
                ),
                section(
                    LogSection::Quoted,
                    vec![field(LogField::Reply), marked_bubble()],
                ),
            ],
        ),
    ])
}

/// Avatar, then the reply line over name, text and time on one baseline.
pub fn standard_inline_row() -> TemplateNode {
    log_row(vec![
        field(LogField::Avatar),
        section(
            LogSection::Inline,
            vec![
                section(LogSection::InlineQuote, vec![field(LogField::Reply)]),
                section(
                    LogSection::InlineLine,
                    vec![
                        field(LogField::Name),
                        section(LogSection::Fill, vec![marked_bubble()]),
                        field(LogField::Time),
                    ],
                ),
            ],
        ),
    ])
}

/// A card: avatar beside icon, name, amount and time over the text.
pub fn standard_card_row() -> TemplateNode {
    log_row(vec![section(
        LogSection::Bubble,
        vec![section(
            LogSection::CardInner,
            vec![
                field(LogField::Avatar),
                section(
                    LogSection::CardText,
                    vec![
                        section(
                            LogSection::CardHead,
                            vec![
                                field(LogField::Icon),
                                field(LogField::Name),
                                section(LogSection::Fill, vec![]),
                                field(LogField::Badge),
                                field(LogField::Time),
                            ],
                        ),
                        field(LogField::Text),
                    ],
                ),
            ],
        )],
    )])
}

/// A notice: icon, name, text and amount on one line.
pub fn standard_notice_row() -> TemplateNode {
    log_row(vec![section(
        LogSection::Bubble,
        vec![section(
            LogSection::NoticeLine,
            vec![
                field(LogField::Icon),
                field(LogField::Name),
                section(LogSection::Fill, vec![field(LogField::Text)]),
                field(LogField::Badge),
            ],
        )],
    )])
}

/// Which log a [`TemplateNode::LogFrame`] shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LogFeed {
    /// The chat history (sent lines, replies, live events).
    #[default]
    History,
    /// The viewer danmaku stream.
    Danmaku,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImageSource {
    Asset(String),
    Bind(BindingPath),
}

impl ImageSource {
    pub fn parse(raw: &str) -> Result<Self, String> {
        if let Some(path) = raw.strip_prefix("bind:") {
            Ok(Self::Bind(BindingPath::parse(path)?))
        } else if raw.trim().is_empty() {
            Err("image source cannot be empty".into())
        } else {
            Ok(Self::Asset(raw.to_owned()))
        }
    }
}

impl Serialize for ImageSource {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Asset(p) => serializer.serialize_str(p),
            Self::Bind(b) => serializer.serialize_str(&format!("bind:{}", b.as_str())),
        }
    }
}

impl<'de> Deserialize<'de> for ImageSource {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        Self::parse(&s).map_err(serde::de::Error::custom)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DynamicTextureSlot {
    pub slot: u8,
    pub bind: BindingPath,
}

/// Shared layout & visual placement attributes attachable to any [`TemplateNode`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct NodeLayout {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<SizeSpec>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<SizeSpec>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_width: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_width: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_height: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_height: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub flex_grow: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub flex_shrink: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub padding: Option<[f32; 4]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub margin: Option<[f32; 4]>,
    pub position: PositionMode,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub anchor: Option<Anchor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub offset: Option<[f32; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inset: Option<[f32; 4]>,
    pub z_index: i16,
    pub opacity: f32,
    pub rotate: f32,
    pub clip: bool,
}

impl Default for NodeLayout {
    fn default() -> Self {
        Self {
            width: None,
            height: None,
            min_width: None,
            max_width: None,
            min_height: None,
            max_height: None,
            flex_grow: None,
            flex_shrink: None,
            padding: None,
            margin: None,
            position: PositionMode::Flow,
            anchor: None,
            offset: None,
            inset: None,
            z_index: 0,
            opacity: 1.0,
            rotate: 0.0,
            clip: false,
        }
    }
}

fn default_true() -> bool {
    true
}

fn default_one() -> f32 {
    1.0
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum KitPropValue {
    Bind(BindingPath),
    Text(TextTemplate),
    Number(f64),
    Bool(bool),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[allow(clippy::large_enum_variant)]
pub enum TemplateNode {
    Box {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        when: Option<Condition>,
        #[serde(default)]
        layout: NodeLayout,
        #[serde(default)]
        surface: SurfaceRole,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tail: Option<TailSpec>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        child: Option<Box<TemplateNode>>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        children: Vec<TemplateNode>,
    },
    Row {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        when: Option<Condition>,
        #[serde(default)]
        layout: NodeLayout,
        #[serde(default)]
        gap: f32,
        #[serde(default)]
        align: AxisAlign,
        #[serde(default)]
        justify: JustifyContent,
        #[serde(default)]
        wrap: bool,
        #[serde(default)]
        children: Vec<TemplateNode>,
    },
    Column {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        when: Option<Condition>,
        #[serde(default)]
        layout: NodeLayout,
        #[serde(default)]
        gap: f32,
        #[serde(default)]
        align: AxisAlign,
        #[serde(default)]
        justify: JustifyContent,
        #[serde(default)]
        children: Vec<TemplateNode>,
    },
    Overlay {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        when: Option<Condition>,
        #[serde(default)]
        layout: NodeLayout,
        #[serde(default)]
        children: Vec<TemplateNode>,
    },
    /// Its children in one line that scrolls sideways without end while it
    /// is wider than the marquee, and stays still while it fits.
    Marquee {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        when: Option<Condition>,
        #[serde(default)]
        layout: NodeLayout,
        /// Pixels per second; 0 holds it still.
        #[serde(default = "default_marquee_speed")]
        speed: f32,
        /// Space between the end of the line and its next turn.
        #[serde(default = "default_marquee_gap")]
        gap: f32,
        /// Scroll toward the right instead of the left.
        #[serde(default)]
        reverse: bool,
        #[serde(default)]
        children: Vec<TemplateNode>,
    },
    Text {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        when: Option<Condition>,
        #[serde(default)]
        layout: NodeLayout,
        text: TextTemplate,
        #[serde(default)]
        role: TextRole,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        color: Option<ThemeColor>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        size: Option<f32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        align: Option<TextAlign>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max_lines: Option<u8>,
        #[serde(default)]
        ellipsis: bool,
    },
    RichText {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        when: Option<Condition>,
        #[serde(default)]
        layout: NodeLayout,
        bind: BindingPath,
        #[serde(default)]
        role: TextRole,
        #[serde(default)]
        reveal_mode: RevealBindingMode,
        #[serde(default = "default_true")]
        vertical_capable: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max_lines: Option<u8>,
    },
    Image {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        when: Option<Condition>,
        #[serde(default)]
        layout: NodeLayout,
        source: ImageSource,
        #[serde(default)]
        fit: ImageFit,
        #[serde(default)]
        radius: f32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fallback: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        blur: Option<f32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tint: Option<ThemeColor>,
    },
    Progress {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        when: Option<Condition>,
        #[serde(default)]
        layout: NodeLayout,
        value: BindingPath,
        #[serde(default = "default_one")]
        max: f32,
        /// A binding that sets the full value at runtime (e.g. `param.goal`);
        /// `max` applies while it reads as zero or nothing.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max_bind: Option<BindingPath>,
        #[serde(default)]
        variant: ProgressVariant,
        #[serde(default = "default_track_surface")]
        track_surface: SurfaceRole,
        #[serde(default = "default_fill_surface")]
        fill_surface: SurfaceRole,
        #[serde(default = "default_progress_thickness")]
        thickness: f32,
    },
    Badge {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        when: Option<Condition>,
        #[serde(default)]
        layout: NodeLayout,
        text: TextTemplate,
        #[serde(default = "default_pill_surface")]
        surface: SurfaceRole,
        #[serde(default = "default_caption_role")]
        text_role: TextRole,
    },
    Divider {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        when: Option<Condition>,
        #[serde(default)]
        layout: NodeLayout,
        #[serde(default = "default_border_color")]
        color: ThemeColor,
        #[serde(default = "default_one")]
        thickness: f32,
        #[serde(default)]
        vertical: bool,
    },
    Decor {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        when: Option<Condition>,
        #[serde(default)]
        layout: NodeLayout,
        spec: DecorSpec,
    },
    Shader {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        when: Option<Condition>,
        #[serde(default)]
        layout: NodeLayout,
        effect: ShaderEffect,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        dynamic_textures: Vec<DynamicTextureSlot>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        active: Vec<ShaderActive>,
    },
    List {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        when: Option<Condition>,
        #[serde(default)]
        layout: NodeLayout,
        bind: BindingPath,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        key_expr: Option<String>,
        #[serde(default)]
        gap: f32,
        /// `row` lays items side by side (put it in a `marquee` to scroll).
        #[serde(default, skip_serializing_if = "ListDirection::is_column")]
        direction: ListDirection,
        #[serde(default)]
        reverse: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max_items: Option<u16>,
        item: Box<TemplateNode>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        empty: Option<Box<TemplateNode>>,
    },
    Component {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        when: Option<Condition>,
        #[serde(default)]
        layout: NodeLayout,
        plugin: String,
        component: String,
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        props: BTreeMap<String, BindingPath>,
    },
    KitComponent {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        when: Option<Condition>,
        #[serde(default)]
        layout: NodeLayout,
        component: KitComponent,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        variant: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        density: Option<KitDensity>,
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        props: BTreeMap<String, KitPropValue>,
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        slots: BTreeMap<String, Vec<TemplateNode>>,
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        actions: BTreeMap<String, String>,
    },
    /// The dialogue box's frame for this window's line: the window's overscan
    /// and the box's margin, width and single-line bounds, the box's
    /// entrance, exit and shake, and the unlocked overlay's placeholder.
    /// Every other `dialogue_*` part draws inside one, in child order.
    DialogueFrame {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        when: Option<Condition>,
        #[serde(default)]
        layout: NodeLayout,
        #[serde(default)]
        children: Vec<TemplateNode>,
    },
    /// The box itself (`[dialogue.box]`: fill, border, frame, material,
    /// contour, shadows, or the shader artwork's shell), with its children
    /// inside it and the artwork's error notice over them.
    DialogueSurface {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        when: Option<Condition>,
        #[serde(default)]
        layout: NodeLayout,
        #[serde(default)]
        children: Vec<TemplateNode>,
    },
    /// The text column inside the box's padding: top to bottom, or right to
    /// left for vertical writing.
    DialogueContent {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        when: Option<Condition>,
        #[serde(default)]
        layout: NodeLayout,
        #[serde(default)]
        children: Vec<TemplateNode>,
    },
    /// The line's text: reveal, entrance and exit, presentation effects,
    /// and overflow (scroll, pages, single-line ticker).
    DialogueText {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        when: Option<Condition>,
        #[serde(default)]
        layout: NodeLayout,
    },
    /// The quoted chat message the line answers (`[dialogue.reply]`).
    DialogueReply {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        when: Option<Condition>,
        #[serde(default)]
        layout: NodeLayout,
    },
    /// The speaker's name plate (`[dialogue.nameplate]`).
    DialogueNameplate {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        when: Option<Condition>,
        #[serde(default)]
        layout: NodeLayout,
        #[serde(default)]
        placement: NameplatePlacement,
    },
    /// The speaker's portrait (`[dialogue.portrait]`).
    DialoguePortrait {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        when: Option<Condition>,
        #[serde(default)]
        layout: NodeLayout,
    },
    /// The skin's still ornaments on one layer (`[[dialogue.decor]]`).
    DialogueDecor {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        when: Option<Condition>,
        #[serde(default)]
        layout: NodeLayout,
        #[serde(default)]
        layer: DecorLayer,
    },
    /// The skin's GPU programs on one layer, with the ornaments they paint.
    DialogueShaders {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        when: Option<Condition>,
        #[serde(default)]
        layout: NodeLayout,
        #[serde(default)]
        layer: DecorLayer,
    },
    /// The box's tail (`[dialogue.tail]`): its shadow below, itself above.
    DialogueTail {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        when: Option<Condition>,
        #[serde(default)]
        layout: NodeLayout,
        #[serde(default)]
        layer: DecorLayer,
    },
    /// The mark that waits for the next line (`[dialogue.continue]`).
    DialogueContinue {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        when: Option<Condition>,
        #[serde(default)]
        layout: NodeLayout,
    },
    /// The light sweeping across the box (`[dialogue.sweep]`).
    DialogueSweep {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        when: Option<Condition>,
        #[serde(default)]
        layout: NodeLayout,
    },
    /// The message log's frame: the skin's `[history]` margin, the window's
    /// size report and the unlocked overlay's placeholder, for the rows of
    /// `feed`. Every other `log_*` part draws inside one, in child order.
    LogFrame {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        when: Option<Condition>,
        #[serde(default)]
        layout: NodeLayout,
        #[serde(default)]
        feed: LogFeed,
        #[serde(default)]
        children: Vec<TemplateNode>,
    },
    /// The log's panel (`[history.panel]`), holding its children.
    LogPanel {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        when: Option<Condition>,
        #[serde(default)]
        layout: NodeLayout,
        #[serde(default)]
        children: Vec<TemplateNode>,
    },
    /// The log's still ornaments on one layer (`[[history.decor]]`).
    LogDecor {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        when: Option<Condition>,
        #[serde(default)]
        layout: NodeLayout,
        #[serde(default)]
        layer: DecorLayer,
    },
    /// The log's title bar (`[history.title]`).
    LogTitle {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        when: Option<Condition>,
        #[serde(default)]
        layout: NodeLayout,
    },
    /// The rows: avatars, names, times, bubbles, replies and live events,
    /// entrance and fade, speaker groups, scrolling.
    LogList {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        when: Option<Condition>,
        #[serde(default)]
        layout: NodeLayout,
        /// How each kind of row is built from `log_row` parts.
        #[serde(default)]
        rows: Box<LogRows>,
    },
    /// One row of a `log_list`: its avatar slot and content side by side,
    /// fading with age when the user asks. Only a [`LogRows`] tree holds one.
    LogRow {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        when: Option<Condition>,
        #[serde(default)]
        layout: NodeLayout,
        #[serde(default)]
        children: Vec<TemplateNode>,
    },
    /// One of the row's fields ([`LogField`]); nothing when the row or the
    /// user's settings leave it out.
    LogRowField {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        when: Option<Condition>,
        #[serde(default)]
        layout: NodeLayout,
        field: LogField,
    },
    /// A container laying out row parts ([`LogSection`]).
    LogRowSection {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        when: Option<Condition>,
        #[serde(default)]
        layout: NodeLayout,
        section: LogSection,
        #[serde(default)]
        children: Vec<TemplateNode>,
    },
    /// The search button that unfolds into a field while the overlay is
    /// unlocked.
    LogSearch {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        when: Option<Condition>,
        #[serde(default)]
        layout: NodeLayout,
    },
}

fn default_track_surface() -> SurfaceRole {
    SurfaceRole::Track
}
fn default_fill_surface() -> SurfaceRole {
    SurfaceRole::Fill
}
fn default_pill_surface() -> SurfaceRole {
    SurfaceRole::Pill
}
fn default_caption_role() -> TextRole {
    TextRole::Caption
}
fn default_border_color() -> ThemeColor {
    ThemeColor::Legacy(crate::ColorRole::Border)
}
fn default_progress_thickness() -> f32 {
    4.0
}
fn default_marquee_speed() -> f32 {
    60.0
}
fn default_marquee_gap() -> f32 {
    48.0
}

/// Which way a list lays its items out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ListDirection {
    #[default]
    Column,
    Row,
}

impl ListDirection {
    fn is_column(&self) -> bool {
        *self == Self::Column
    }
}

impl TemplateNode {
    pub fn id(&self) -> Option<&str> {
        match self {
            Self::Box { id, .. }
            | Self::Row { id, .. }
            | Self::Column { id, .. }
            | Self::Overlay { id, .. }
            | Self::Marquee { id, .. }
            | Self::Text { id, .. }
            | Self::RichText { id, .. }
            | Self::Image { id, .. }
            | Self::Progress { id, .. }
            | Self::Badge { id, .. }
            | Self::Divider { id, .. }
            | Self::Decor { id, .. }
            | Self::Shader { id, .. }
            | Self::List { id, .. }
            | Self::Component { id, .. }
            | Self::KitComponent { id, .. }
            | Self::DialogueFrame { id, .. }
            | Self::DialogueSurface { id, .. }
            | Self::DialogueContent { id, .. }
            | Self::DialogueText { id, .. }
            | Self::DialogueReply { id, .. }
            | Self::DialogueNameplate { id, .. }
            | Self::DialoguePortrait { id, .. }
            | Self::DialogueDecor { id, .. }
            | Self::DialogueShaders { id, .. }
            | Self::DialogueTail { id, .. }
            | Self::DialogueContinue { id, .. }
            | Self::DialogueSweep { id, .. }
            | Self::LogFrame { id, .. }
            | Self::LogPanel { id, .. }
            | Self::LogDecor { id, .. }
            | Self::LogTitle { id, .. }
            | Self::LogList { id, .. }
            | Self::LogRow { id, .. }
            | Self::LogRowField { id, .. }
            | Self::LogRowSection { id, .. }
            | Self::LogSearch { id, .. } => id.as_deref(),
        }
    }

    pub fn when(&self) -> Option<&Condition> {
        match self {
            Self::Box { when, .. }
            | Self::Row { when, .. }
            | Self::Column { when, .. }
            | Self::Overlay { when, .. }
            | Self::Marquee { when, .. }
            | Self::Text { when, .. }
            | Self::RichText { when, .. }
            | Self::Image { when, .. }
            | Self::Progress { when, .. }
            | Self::Badge { when, .. }
            | Self::Divider { when, .. }
            | Self::Decor { when, .. }
            | Self::Shader { when, .. }
            | Self::List { when, .. }
            | Self::Component { when, .. }
            | Self::KitComponent { when, .. }
            | Self::DialogueFrame { when, .. }
            | Self::DialogueSurface { when, .. }
            | Self::DialogueContent { when, .. }
            | Self::DialogueText { when, .. }
            | Self::DialogueReply { when, .. }
            | Self::DialogueNameplate { when, .. }
            | Self::DialoguePortrait { when, .. }
            | Self::DialogueDecor { when, .. }
            | Self::DialogueShaders { when, .. }
            | Self::DialogueTail { when, .. }
            | Self::DialogueContinue { when, .. }
            | Self::DialogueSweep { when, .. }
            | Self::LogFrame { when, .. }
            | Self::LogPanel { when, .. }
            | Self::LogDecor { when, .. }
            | Self::LogTitle { when, .. }
            | Self::LogList { when, .. }
            | Self::LogRow { when, .. }
            | Self::LogRowField { when, .. }
            | Self::LogRowSection { when, .. }
            | Self::LogSearch { when, .. } => when.as_ref(),
        }
    }

    /// The node's condition, to set or tighten.
    pub fn when_mut(&mut self) -> &mut Option<Condition> {
        match self {
            Self::Box { when, .. }
            | Self::Row { when, .. }
            | Self::Column { when, .. }
            | Self::Overlay { when, .. }
            | Self::Marquee { when, .. }
            | Self::Text { when, .. }
            | Self::RichText { when, .. }
            | Self::Image { when, .. }
            | Self::Progress { when, .. }
            | Self::Badge { when, .. }
            | Self::Divider { when, .. }
            | Self::Decor { when, .. }
            | Self::Shader { when, .. }
            | Self::List { when, .. }
            | Self::Component { when, .. }
            | Self::KitComponent { when, .. }
            | Self::DialogueFrame { when, .. }
            | Self::DialogueSurface { when, .. }
            | Self::DialogueContent { when, .. }
            | Self::DialogueText { when, .. }
            | Self::DialogueReply { when, .. }
            | Self::DialogueNameplate { when, .. }
            | Self::DialoguePortrait { when, .. }
            | Self::DialogueDecor { when, .. }
            | Self::DialogueShaders { when, .. }
            | Self::DialogueTail { when, .. }
            | Self::DialogueContinue { when, .. }
            | Self::DialogueSweep { when, .. }
            | Self::LogFrame { when, .. }
            | Self::LogPanel { when, .. }
            | Self::LogDecor { when, .. }
            | Self::LogTitle { when, .. }
            | Self::LogList { when, .. }
            | Self::LogRow { when, .. }
            | Self::LogRowField { when, .. }
            | Self::LogRowSection { when, .. }
            | Self::LogSearch { when, .. } => when,
        }
    }

    pub fn layout(&self) -> &NodeLayout {
        match self {
            Self::Box { layout, .. }
            | Self::Row { layout, .. }
            | Self::Column { layout, .. }
            | Self::Overlay { layout, .. }
            | Self::Marquee { layout, .. }
            | Self::Text { layout, .. }
            | Self::RichText { layout, .. }
            | Self::Image { layout, .. }
            | Self::Progress { layout, .. }
            | Self::Badge { layout, .. }
            | Self::Divider { layout, .. }
            | Self::Decor { layout, .. }
            | Self::Shader { layout, .. }
            | Self::List { layout, .. }
            | Self::Component { layout, .. }
            | Self::KitComponent { layout, .. }
            | Self::DialogueFrame { layout, .. }
            | Self::DialogueSurface { layout, .. }
            | Self::DialogueContent { layout, .. }
            | Self::DialogueText { layout, .. }
            | Self::DialogueReply { layout, .. }
            | Self::DialogueNameplate { layout, .. }
            | Self::DialoguePortrait { layout, .. }
            | Self::DialogueDecor { layout, .. }
            | Self::DialogueShaders { layout, .. }
            | Self::DialogueTail { layout, .. }
            | Self::DialogueContinue { layout, .. }
            | Self::DialogueSweep { layout, .. }
            | Self::LogFrame { layout, .. }
            | Self::LogPanel { layout, .. }
            | Self::LogDecor { layout, .. }
            | Self::LogTitle { layout, .. }
            | Self::LogList { layout, .. }
            | Self::LogRow { layout, .. }
            | Self::LogRowField { layout, .. }
            | Self::LogRowSection { layout, .. }
            | Self::LogSearch { layout, .. } => layout,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TemplateBreakpointRule {
    pub max_width: f32,
    pub max_height: f32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub portrait: Option<bool>,
    pub root: TemplateNode,
}

impl Default for TemplateBreakpointRule {
    fn default() -> Self {
        Self {
            max_width: 8192.0,
            max_height: 8192.0,
            portrait: None,
            root: TemplateNode::Column {
                id: None,
                when: None,
                layout: NodeLayout::default(),
                gap: 0.0,
                align: AxisAlign::Start,
                justify: JustifyContent::Start,
                children: Vec::new(),
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct TemplateResponsive {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub portrait: Option<TemplateNode>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub single_line: Option<TemplateNode>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub rules: Vec<TemplateBreakpointRule>,
}

/// Complete declarative template definition.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TemplateSpec {
    #[serde(skip_serializing_if = "Localized::is_empty")]
    pub name: Localized,
    #[serde(skip_serializing_if = "Localized::is_empty")]
    pub description: Localized,
    /// Standard template ID overridden by this template (e.g. `nanatype.now_playing`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub overrides: Option<String>,
    pub default_size: [f32; 2],
    pub overscan: f32,
    pub supports_vertical: bool,
    /// How the template meets a window smaller than `default_size`.
    #[serde(skip_serializing_if = "TemplateFit::is_reflow")]
    pub fit: TemplateFit,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, ParamSpec>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub param_groups: BTreeMap<String, ParamGroup>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub presets: BTreeMap<String, PresetSpec>,
    pub root: TemplateNode,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub responsive: Option<TemplateResponsive>,
    /// Skin Kit v1 components statically referenced by this template.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub used_components: Vec<KitComponent>,
    /// Binding namespaces statically referenced by this template.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub used_namespaces: Vec<BindingNamespace>,
    /// Script `state.*` keys statically referenced by this template.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub used_state_keys: Vec<String>,
    /// Format-agnostic typed parameter binding sites (zero-TOML patching).
    #[serde(skip)]
    pub typed_param_binding: Option<std::sync::Arc<crate::template_params::TypedParamBinding>>,
}

/// How a template meets a window shorter than its `default_size`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TemplateFit {
    /// Lay out in whatever space there is (lists show fewer rows).
    #[default]
    Reflow,
    /// Lay out at the designed height and scale the whole composition down
    /// with the window's height, for fixed compositions such as cards.
    Scale,
}

impl TemplateFit {
    pub fn is_reflow(&self) -> bool {
        *self == Self::Reflow
    }

    /// `fit` as written in `defineMeta`.
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim() {
            "reflow" => Some(Self::Reflow),
            "scale" => Some(Self::Scale),
            _ => None,
        }
    }
}

impl TemplateSpec {
    /// The params this template declares for the user to set.
    pub fn param_set(&self) -> crate::ParamSet<'_> {
        crate::ParamSet {
            params: &self.params,
            groups: &self.param_groups,
            presets: &self.presets,
        }
    }

    /// The template with the user's `values` written into the fields bound to
    /// params; itself when nothing is bound or the values would break it.
    pub fn with_params(
        self: &std::sync::Arc<Self>,
        values: &BTreeMap<String, nanatype_model::ParamValue>,
    ) -> std::sync::Arc<Self> {
        match &self.typed_param_binding {
            Some(tb) => tb
                .apply(self, values)
                .map(std::sync::Arc::new)
                .unwrap_or_else(|| self.clone()),
            None => self.clone(),
        }
    }
}

impl Default for TemplateSpec {
    fn default() -> Self {
        Self {
            typed_param_binding: None,
            name: Localized::new(),
            description: Localized::new(),
            overrides: None,
            default_size: [480.0, 140.0],
            overscan: 12.0,
            supports_vertical: false,
            fit: TemplateFit::Reflow,
            params: BTreeMap::new(),
            param_groups: BTreeMap::new(),
            presets: BTreeMap::new(),
            root: TemplateNode::Box {
                id: Some("root".into()),
                when: None,
                layout: NodeLayout {
                    width: Some(SizeSpec::Fill),
                    height: Some(SizeSpec::Fill),
                    ..NodeLayout::default()
                },
                surface: SurfaceRole::Primary,
                tail: None,
                child: None,
                children: Vec::new(),
            },
            responsive: None,
            used_components: Vec::new(),
            used_namespaces: Vec::new(),
            used_state_keys: Vec::new(),
        }
    }
}

impl TemplateSpec {
    /// Collect all asset files referenced by static image / decor nodes inside this template.
    pub fn referenced_files(&self) -> Vec<(&'static str, &str, FileKind)> {
        let mut out = Vec::new();
        for root in self.all_roots() {
            collect_node_files(root, &mut out);
        }
        out
    }

    pub fn shader_references(&self) -> Vec<&str> {
        let mut out = Vec::new();
        for root in self.all_roots() {
            collect_node_shaders(root, &mut out);
        }
        out
    }

    pub fn material_references(&self) -> Vec<(&'static str, &str)> {
        let mut out = Vec::new();
        for root in self.all_roots() {
            collect_node_materials(root, &mut out);
        }
        out
    }

    pub fn all_roots(&self) -> impl Iterator<Item = &TemplateNode> {
        let resp = self.responsive.iter().flat_map(|r| {
            r.portrait
                .iter()
                .chain(r.single_line.iter())
                .chain(r.rules.iter().map(|rule| &rule.root))
        });
        std::iter::once(&self.root).chain(resp)
    }

    /// Recompute `used_components`, `used_namespaces`, and `used_state_keys` from all node trees.
    pub fn refresh_static_usage(&mut self) {
        let mut components = HashSet::new();
        let mut namespaces = HashSet::new();
        let mut state_keys = HashSet::new();
        for root in self.all_roots() {
            collect_static_usage(root, &mut components, &mut namespaces, &mut state_keys);
        }
        let mut comp_vec: Vec<KitComponent> = components.into_iter().collect();
        comp_vec.sort();
        self.used_components = comp_vec;
        let mut ns_vec: Vec<BindingNamespace> = namespaces.into_iter().collect();
        ns_vec.sort();
        self.used_namespaces = ns_vec;
        let mut key_vec: Vec<String> = state_keys.into_iter().collect();
        key_vec.sort();
        self.used_state_keys = key_vec;
    }
}

fn record_binding_path(
    path: &BindingPath,
    namespaces: &mut HashSet<BindingNamespace>,
    state_keys: &mut HashSet<String>,
) {
    let ns = path.namespace();
    namespaces.insert(ns);
    if ns == BindingNamespace::State
        && let Some(key) = path.as_str().strip_prefix("state.")
    {
        state_keys.insert(key.to_owned());
    }
}

fn record_text_template(
    tmpl: &TextTemplate,
    namespaces: &mut HashSet<BindingNamespace>,
    state_keys: &mut HashSet<String>,
) {
    if let Ok(parts) = tmpl.parse_parts() {
        for part in parts {
            if let TextPart::Binding { path, .. } = part {
                record_binding_path(&path, namespaces, state_keys);
            }
        }
    }
}

fn collect_static_usage(
    node: &TemplateNode,
    components: &mut HashSet<KitComponent>,
    namespaces: &mut HashSet<BindingNamespace>,
    state_keys: &mut HashSet<String>,
) {
    if let Some(cond) = node.when() {
        let mut paths = Vec::new();
        cond.collect_paths(&mut paths);
        for p in paths {
            record_binding_path(p, namespaces, state_keys);
        }
    }
    match node {
        TemplateNode::Box {
            child, children, ..
        } => {
            if let Some(c) = child {
                collect_static_usage(c, components, namespaces, state_keys);
            }
            for c in children {
                collect_static_usage(c, components, namespaces, state_keys);
            }
        }
        TemplateNode::Row { children, .. }
        | TemplateNode::Column { children, .. }
        | TemplateNode::Overlay { children, .. }
        | TemplateNode::Marquee { children, .. }
        | TemplateNode::LogRow { children, .. }
        | TemplateNode::LogRowSection { children, .. } => {
            for c in children {
                collect_static_usage(c, components, namespaces, state_keys);
            }
        }
        TemplateNode::DialogueFrame { children, .. }
        | TemplateNode::DialogueSurface { children, .. }
        | TemplateNode::DialogueContent { children, .. } => {
            namespaces.insert(BindingNamespace::Dialogue);
            for c in children {
                collect_static_usage(c, components, namespaces, state_keys);
            }
        }
        TemplateNode::DialogueText { .. }
        | TemplateNode::DialogueReply { .. }
        | TemplateNode::DialogueNameplate { .. }
        | TemplateNode::DialoguePortrait { .. }
        | TemplateNode::DialogueDecor { .. }
        | TemplateNode::DialogueShaders { .. }
        | TemplateNode::DialogueTail { .. }
        | TemplateNode::DialogueContinue { .. }
        | TemplateNode::DialogueSweep { .. } => {
            namespaces.insert(BindingNamespace::Dialogue);
        }
        TemplateNode::LogFrame { feed, children, .. } => {
            match feed {
                LogFeed::History => {
                    namespaces.insert(BindingNamespace::History);
                }
                LogFeed::Danmaku => {
                    namespaces.insert(BindingNamespace::Chat);
                }
            }
            for c in children {
                collect_static_usage(c, components, namespaces, state_keys);
            }
        }
        TemplateNode::LogPanel { children, .. } => {
            namespaces.insert(BindingNamespace::History);
            for c in children {
                collect_static_usage(c, components, namespaces, state_keys);
            }
        }
        TemplateNode::LogList { .. }
        | TemplateNode::LogDecor { .. }
        | TemplateNode::LogTitle { .. }
        | TemplateNode::LogSearch { .. }
        | TemplateNode::LogRowField { .. } => {
            namespaces.insert(BindingNamespace::History);
        }
        TemplateNode::Text { text, .. } | TemplateNode::Badge { text, .. } => {
            record_text_template(text, namespaces, state_keys);
        }
        TemplateNode::RichText { bind, .. } => {
            record_binding_path(bind, namespaces, state_keys);
        }
        TemplateNode::Image {
            source: ImageSource::Bind(bind),
            ..
        } => {
            record_binding_path(bind, namespaces, state_keys);
        }
        TemplateNode::Progress {
            value, max_bind, ..
        } => {
            record_binding_path(value, namespaces, state_keys);
            if let Some(mb) = max_bind {
                record_binding_path(mb, namespaces, state_keys);
            }
        }
        TemplateNode::Shader {
            dynamic_textures, ..
        } => {
            for dt in dynamic_textures {
                record_binding_path(&dt.bind, namespaces, state_keys);
            }
        }
        TemplateNode::List {
            bind, item, empty, ..
        } => {
            record_binding_path(bind, namespaces, state_keys);
            collect_static_usage(item, components, namespaces, state_keys);
            if let Some(e) = empty {
                collect_static_usage(e, components, namespaces, state_keys);
            }
        }
        TemplateNode::Component { props, .. } => {
            namespaces.insert(BindingNamespace::Plugin);
            for p in props.values() {
                record_binding_path(p, namespaces, state_keys);
            }
        }
        TemplateNode::KitComponent {
            component,
            props,
            slots,
            ..
        } => {
            components.insert(*component);
            for val in props.values() {
                match val {
                    KitPropValue::Bind(p) => record_binding_path(p, namespaces, state_keys),
                    KitPropValue::Text(t) => record_text_template(t, namespaces, state_keys),
                    KitPropValue::Number(_) | KitPropValue::Bool(_) => {}
                }
            }
            for children in slots.values() {
                for c in children {
                    collect_static_usage(c, components, namespaces, state_keys);
                }
            }
        }
        TemplateNode::Image { .. } | TemplateNode::Divider { .. } | TemplateNode::Decor { .. } => {}
    }
}

fn collect_node_files<'a>(
    node: &'a TemplateNode,
    out: &mut Vec<(&'static str, &'a str, FileKind)>,
) {
    match node {
        TemplateNode::Image {
            source: ImageSource::Asset(path),
            fallback,
            ..
        } => {
            out.push(("templates.image.source", path.as_str(), FileKind::Image));
            if let Some(fb) = fallback {
                out.push(("templates.image.fallback", fb.as_str(), FileKind::Image));
            }
        }
        TemplateNode::Image {
            fallback: Some(fb), ..
        } => {
            out.push(("templates.image.fallback", fb.as_str(), FileKind::Image));
        }
        TemplateNode::Decor { spec, .. } => {
            if let Some(img) = &spec.image {
                out.push(("templates.decor.image", img.as_str(), FileKind::Image));
            }
        }
        TemplateNode::Box {
            child, children, ..
        } => {
            if let Some(c) = child {
                collect_node_files(c, out);
            }
            for c in children {
                collect_node_files(c, out);
            }
        }
        TemplateNode::Row { children, .. }
        | TemplateNode::Column { children, .. }
        | TemplateNode::Overlay { children, .. }
        | TemplateNode::Marquee { children, .. }
        | TemplateNode::DialogueFrame { children, .. }
        | TemplateNode::DialogueSurface { children, .. }
        | TemplateNode::DialogueContent { children, .. }
        | TemplateNode::LogFrame { children, .. }
        | TemplateNode::LogPanel { children, .. } => {
            for c in children {
                collect_node_files(c, out);
            }
        }
        TemplateNode::List { item, empty, .. } => {
            collect_node_files(item, out);
            if let Some(e) = empty {
                collect_node_files(e, out);
            }
        }
        TemplateNode::KitComponent { slots, .. } => {
            for children in slots.values() {
                for c in children {
                    collect_node_files(c, out);
                }
            }
        }
        _ => {}
    }
}

fn collect_node_shaders<'a>(node: &'a TemplateNode, out: &mut Vec<&'a str>) {
    match node {
        TemplateNode::Shader { effect, .. } => out.push(effect.shader.as_str()),
        TemplateNode::Decor { spec, .. } => {
            if let Some(s) = &spec.shader {
                out.push(s.as_str());
            }
        }
        TemplateNode::Box {
            child, children, ..
        } => {
            if let Some(c) = child {
                collect_node_shaders(c, out);
            }
            for c in children {
                collect_node_shaders(c, out);
            }
        }
        TemplateNode::Row { children, .. }
        | TemplateNode::Column { children, .. }
        | TemplateNode::Overlay { children, .. }
        | TemplateNode::Marquee { children, .. }
        | TemplateNode::DialogueFrame { children, .. }
        | TemplateNode::DialogueSurface { children, .. }
        | TemplateNode::DialogueContent { children, .. }
        | TemplateNode::LogFrame { children, .. }
        | TemplateNode::LogPanel { children, .. } => {
            for c in children {
                collect_node_shaders(c, out);
            }
        }
        TemplateNode::List { item, empty, .. } => {
            collect_node_shaders(item, out);
            if let Some(e) = empty {
                collect_node_shaders(e, out);
            }
        }
        TemplateNode::KitComponent { slots, .. } => {
            for children in slots.values() {
                for c in children {
                    collect_node_shaders(c, out);
                }
            }
        }
        _ => {}
    }
}

fn collect_node_materials<'a>(node: &'a TemplateNode, out: &mut Vec<(&'static str, &'a str)>) {
    match node {
        TemplateNode::Decor { spec, .. } => {
            if let Some(m) = &spec.shape.material {
                out.push(("templates.decor.material", m.as_str()));
            }
            if let Some(m) = &spec.shape.border_material {
                out.push(("templates.decor.border_material", m.as_str()));
            }
        }
        TemplateNode::Box {
            child, children, ..
        } => {
            if let Some(c) = child {
                collect_node_materials(c, out);
            }
            for c in children {
                collect_node_materials(c, out);
            }
        }
        TemplateNode::Row { children, .. }
        | TemplateNode::Column { children, .. }
        | TemplateNode::Overlay { children, .. }
        | TemplateNode::Marquee { children, .. }
        | TemplateNode::DialogueFrame { children, .. }
        | TemplateNode::DialogueSurface { children, .. }
        | TemplateNode::DialogueContent { children, .. }
        | TemplateNode::LogFrame { children, .. }
        | TemplateNode::LogPanel { children, .. } => {
            for c in children {
                collect_node_materials(c, out);
            }
        }
        TemplateNode::List { item, empty, .. } => {
            collect_node_materials(item, out);
            if let Some(e) = empty {
                collect_node_materials(e, out);
            }
        }
        TemplateNode::KitComponent { slots, .. } => {
            for children in slots.values() {
                for c in children {
                    collect_node_materials(c, out);
                }
            }
        }
        _ => {}
    }
}

/// Standalone template bundle compiled from `templates/*.vue` in `capabilities = ["template"]` packages.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct TemplateBundle {
    pub templates: BTreeMap<String, TemplateSpec>,
}

/// Compile all `templates/*.vue` files found in `files` and insert them into `dest`.
pub(crate) fn load_vue_templates_into(
    files: &dyn crate::SkinFiles,
    dest: &mut BTreeMap<String, TemplateSpec>,
    diags: &mut Vec<SkinDiagnostic>,
) {
    let mut vue_paths: Vec<String> = files
        .list()
        .into_iter()
        .filter(|p| p.starts_with("templates/") && p.ends_with(".vue"))
        .collect();
    if vue_paths.is_empty() {
        return;
    }
    vue_paths.sort();

    let script_policy = files
        .cached_package_manifest()
        .cloned()
        .or_else(|| PackageManifest::read(files).ok())
        .map_or(crate::vue_sfc::ScriptPolicy::DeclarativeOnly, |m| {
            if m.capabilities.contains(&PackageCapability::Script) {
                crate::vue_sfc::ScriptPolicy::AllowRuntime
            } else {
                crate::vue_sfc::ScriptPolicy::DeclarativeOnly
            }
        });

    for path in vue_paths {
        let Some(stem) = path
            .strip_prefix("templates/")
            .and_then(|s| s.strip_suffix(".vue"))
        else {
            continue;
        };
        let id = stem.to_owned();
        if dest.contains_key(&id) {
            diags.push(SkinDiagnostic::error(
                path.clone(),
                format!("duplicate template id `{id}` (already defined in manifest)"),
            ));
            continue;
        }
        let bytes = match files.read(&path) {
            Ok(b) => b,
            Err(e) => {
                diags.push(SkinDiagnostic::error(path, e.to_string()));
                continue;
            }
        };
        if bytes.len() as u64 > MAX_TEMPLATE_SFC_BYTES {
            diags.push(SkinDiagnostic::error(path, "template SFC exceeds 512 KiB"));
            continue;
        }
        let text = match String::from_utf8(bytes) {
            Ok(t) => t,
            Err(_) => {
                diags.push(SkinDiagnostic::error(path, "template SFC is not UTF-8"));
                continue;
            }
        };
        match crate::vue_sfc::compile_sfc_with_policy(&path, &text, script_policy) {
            Ok(compiled) => {
                diags.extend(compiled.diagnostics);
                dest.insert(id, compiled.spec);
            }
            Err(mut errs) => diags.append(&mut errs),
        }
    }
}

/// Load and validate a template bundle from `templates/*.vue`.
pub fn load_templates_bundle(
    files: &dyn crate::SkinFiles,
) -> Result<TemplateBundle, Vec<SkinDiagnostic>> {
    let mut bundle = TemplateBundle {
        templates: BTreeMap::new(),
    };

    let mut diags = Vec::new();
    load_vue_templates_into(files, &mut bundle.templates, &mut diags);

    if bundle.templates.is_empty() && diags.is_empty() {
        diags.push(SkinDiagnostic::error(
            "templates",
            "template package must define at least one templates/*.vue entry",
        ));
    }
    if bundle.templates.len() > MAX_TEMPLATES_PER_PACKAGE {
        diags.push(SkinDiagnostic::error(
            "templates",
            format!("at most {MAX_TEMPLATES_PER_PACKAGE} templates per package"),
        ));
    }
    let empty_skin_params = BTreeMap::new();
    let builtins = builtin_templates();
    for (id, spec) in &bundle.templates {
        validate_template(id, spec, &empty_skin_params, &mut diags);
        if let Some(over) = &spec.overrides
            && let Some(base) = (over != id)
                .then(|| bundle.templates.get(over))
                .flatten()
                .or_else(|| builtins.get(over.as_str()))
            && let Err(errs) = crate::skin_kit::validate_override_params(&base.params, &spec.params)
        {
            for err in errs {
                diags.push(SkinDiagnostic::error(
                    format!("templates.{id}.overrides"),
                    err,
                ));
            }
        }
    }
    if diags.iter().any(|d| d.severity == crate::Severity::Error) {
        return Err(diags);
    }
    Ok(bundle)
}

/// Result of resolving a template ID against a skin, optional external templates,
/// and built-in templates.
#[derive(Debug, Clone)]
pub struct ResolvedTemplate<'a> {
    pub id: String,
    pub spec: &'a TemplateSpec,
    pub design_system: &'a DesignSystem,
    pub from_skin_override: bool,
}

/// Resolve `template_id` in priority order:
/// 1. Explicit `templates/*.vue` or `overrides == template_id` in `skin`
/// 2. External template registry (`extra_templates`, e.g. from `capabilities = ["template"]` packages)
/// 3. Built-in universal templates (`builtin_templates()`)
pub fn resolve_template<'a>(
    template_id: &str,
    skin: &'a Skin,
    extra_templates: Option<&'a BTreeMap<String, TemplateSpec>>,
) -> Option<ResolvedTemplate<'a>> {
    let ds = skin.effective_design_system();
    if let Some(spec) = skin.template_override(template_id) {
        return Some(ResolvedTemplate {
            id: template_id.to_owned(),
            spec,
            design_system: ds,
            from_skin_override: true,
        });
    }
    if let Some(spec) = extra_templates.and_then(|map| map.get(template_id)) {
        return Some(ResolvedTemplate {
            id: template_id.to_owned(),
            spec,
            design_system: ds,
            from_skin_override: false,
        });
    }
    builtin_templates()
        .get(template_id)
        .map(|spec| ResolvedTemplate {
            id: template_id.to_owned(),
            spec,
            design_system: ds,
            from_skin_override: false,
        })
}

pub fn validate_template(
    id: &str,
    spec: &TemplateSpec,
    skin_params: &BTreeMap<String, ParamSpec>,
    out: &mut Vec<SkinDiagnostic>,
) {
    let prefix = format!("templates.{id}");
    // A bound field must stay valid across its param's whole range.
    if let Some(binding) = &spec.typed_param_binding {
        for problem in binding.check_range(spec, id) {
            out.push(SkinDiagnostic::error(prefix.clone(), problem));
        }
    }
    if !valid_id(id) {
        out.push(SkinDiagnostic::error(
            format!("{prefix}.id"),
            "template id must be 1–64 characters of a-z, 0-9, `.`, `-` or `_`",
        ));
    }
    if let Some(over) = &spec.overrides
        && !valid_id(over)
    {
        out.push(SkinDiagnostic::error(
            format!("{prefix}.overrides"),
            "overrides target must be a valid template id",
        ));
    }
    if !in_range(spec.default_size[0], 160.0, 4096.0)
        || !in_range(spec.default_size[1], 48.0, 4096.0)
    {
        out.push(SkinDiagnostic::error(
            format!("{prefix}.default_size"),
            "default_size must be 160–4096 × 48–4096",
        ));
    }
    if !in_range(spec.overscan, 0.0, 256.0) {
        out.push(SkinDiagnostic::error(
            format!("{prefix}.overscan"),
            "overscan must be 0–256",
        ));
    }

    // Validate template-level params schema
    if !spec.params.is_empty() || !spec.param_groups.is_empty() || !spec.presets.is_empty() {
        let param_schema = crate::params::Schema {
            params: spec.params.clone(),
            groups: spec.param_groups.clone(),
            presets: spec.presets.clone(),
            checks: Vec::new(),
        };
        validate_schema(&param_schema, out);
    }

    let ctx = ValidationCtx {
        template_params: &spec.params,
        skin_params,
        in_dialogue: std::cell::Cell::new(false),
        dialogue_frames: std::cell::Cell::new(0),
        in_log: std::cell::Cell::new(false),
        log_frames: std::cell::Cell::new(0),
    };
    validate_tree(&format!("{prefix}.root"), &spec.root, &ctx, out);

    if let Some(resp) = &spec.responsive {
        if let Some(p) = &resp.portrait {
            validate_tree(&format!("{prefix}.responsive.portrait"), p, &ctx, out);
        }
        if let Some(s) = &resp.single_line {
            validate_tree(&format!("{prefix}.responsive.single_line"), s, &ctx, out);
        }
        if resp.rules.len() > MAX_TEMPLATE_RESPONSIVE_RULES {
            out.push(SkinDiagnostic::error(
                format!("{prefix}.responsive.rules"),
                format!("at most {MAX_TEMPLATE_RESPONSIVE_RULES} layout rules"),
            ));
        }
        for (i, rule) in resp.rules.iter().enumerate() {
            if !in_range(rule.max_width, 1.0, 8192.0) || !in_range(rule.max_height, 1.0, 8192.0) {
                out.push(SkinDiagnostic::error(
                    format!("{prefix}.responsive.rules.{i}"),
                    "thresholds must be finite and within 1–8192",
                ));
            }
            validate_tree(
                &format!("{prefix}.responsive.rules.{i}.root"),
                &rule.root,
                &ctx,
                out,
            );
        }
    }
}

struct ValidationCtx<'a> {
    template_params: &'a BTreeMap<String, ParamSpec>,
    skin_params: &'a BTreeMap<String, ParamSpec>,
    /// Whether validation is inside a `dialogue_frame`.
    in_dialogue: std::cell::Cell<bool>,
    /// `dialogue_frame`s seen in the current tree.
    dialogue_frames: std::cell::Cell<u32>,
    /// Whether validation is inside a `log_frame`.
    in_log: std::cell::Cell<bool>,
    /// `log_frame`s seen in the current tree.
    log_frames: std::cell::Cell<u32>,
}

impl ValidationCtx<'_> {
    fn resolve_binding_kind(
        &self,
        path: &BindingPath,
        inside_list: bool,
    ) -> Result<BindingKind, String> {
        match path.namespace() {
            BindingNamespace::Param => {
                let id = path
                    .param_id()
                    .ok_or_else(|| format!("invalid param binding `{path}`"))?;
                let spec = self
                    .template_params
                    .get(id)
                    .or_else(|| self.skin_params.get(id))
                    .ok_or_else(|| format!("undeclared param `{id}` in `{path}`"))?;
                Ok(match spec.kind {
                    ParamType::Number => BindingKind::Number,
                    ParamType::Color => BindingKind::Color,
                    ParamType::Bool => BindingKind::Bool,
                    ParamType::Enum | ParamType::Text => BindingKind::String,
                })
            }
            BindingNamespace::Item => {
                if !inside_list {
                    return Err(format!("`{path}` is only valid inside a list item subtree"));
                }
                Ok(BindingKind::Any)
            }
            BindingNamespace::Plugin => {
                let rest = path.as_str().strip_prefix("plugin.").unwrap_or("");
                let Some((pkg, _)) = rest.split_once('.') else {
                    return Err(format!("invalid plugin binding `{path}`"));
                };
                if !valid_id(pkg) {
                    return Err(format!("invalid plugin package id `{pkg}` in `{path}`"));
                }
                Ok(BindingKind::Any)
            }
            BindingNamespace::State => Ok(BindingKind::Any),
            _ => host_binding_kind(path.as_str())
                .ok_or_else(|| format!("unknown host binding path `{path}`")),
        }
    }
}

fn validate_tree(
    prefix: &str,
    root: &TemplateNode,
    ctx: &ValidationCtx<'_>,
    out: &mut Vec<SkinDiagnostic>,
) {
    let mut seen_ids = HashSet::new();
    let mut node_count = 0usize;
    ctx.in_dialogue.set(false);
    ctx.dialogue_frames.set(0);
    ctx.in_log.set(false);
    ctx.log_frames.set(0);
    validate_node(
        prefix,
        root,
        1,
        false,
        &mut node_count,
        &mut seen_ids,
        ctx,
        out,
    );
}

#[allow(clippy::too_many_arguments)]
fn validate_node<'a>(
    prefix: &str,
    node: &'a TemplateNode,
    depth: usize,
    inside_list: bool,
    node_count: &mut usize,
    seen_ids: &mut HashSet<&'a str>,
    ctx: &ValidationCtx<'_>,
    out: &mut Vec<SkinDiagnostic>,
) {
    *node_count += 1;
    if *node_count > MAX_TEMPLATE_NODES {
        if *node_count == MAX_TEMPLATE_NODES + 1 {
            out.push(SkinDiagnostic::error(
                prefix,
                format!("template exceeds {MAX_TEMPLATE_NODES} nodes"),
            ));
        }
        return;
    }
    if depth > MAX_TEMPLATE_DEPTH {
        out.push(SkinDiagnostic::error(
            prefix,
            format!("template nesting exceeds depth {MAX_TEMPLATE_DEPTH}"),
        ));
        return;
    }
    if let Some(id) = node.id() {
        if id.trim().is_empty() || id.len() > 64 {
            out.push(SkinDiagnostic::error(
                format!("{prefix}.id"),
                "node id must be 1–64 characters",
            ));
        } else if !seen_ids.insert(id) {
            out.push(SkinDiagnostic::error(
                format!("{prefix}.id"),
                format!("duplicate node id `{id}`"),
            ));
        }
    }
    if let Some(cond) = node.when() {
        if cond.depth() > MAX_CONDITION_DEPTH {
            out.push(SkinDiagnostic::error(
                format!("{prefix}.when"),
                format!("condition nesting exceeds depth {MAX_CONDITION_DEPTH}"),
            ));
        }
        let mut paths = Vec::new();
        cond.collect_paths(&mut paths);
        for p in paths {
            if let Err(err) = ctx.resolve_binding_kind(p, inside_list) {
                out.push(SkinDiagnostic::error(format!("{prefix}.when"), err));
            }
        }
    }
    validate_layout(&format!("{prefix}.layout"), node.layout(), out);

    match node {
        TemplateNode::Box {
            tail,
            child,
            children,
            ..
        } => {
            if child.is_some() && !children.is_empty() {
                out.push(SkinDiagnostic::error(
                    prefix,
                    "box cannot set both `child` and `children`",
                ));
            }
            if let Some(t) = tail
                && (!in_range(t.at, 0.0, 1.0)
                    || !in_range(t.width, 4.0, 1024.0)
                    || !in_range(t.length, 2.0, 512.0)
                    || !in_range(t.lean, -512.0, 512.0))
            {
                out.push(SkinDiagnostic::error(
                    format!("{prefix}.tail"),
                    "invalid tail dimensions",
                ));
            }
            if let Some(c) = child {
                validate_node(
                    &format!("{prefix}.child"),
                    c,
                    depth + 1,
                    inside_list,
                    node_count,
                    seen_ids,
                    ctx,
                    out,
                );
            }
            for (i, c) in children.iter().enumerate() {
                validate_node(
                    &format!("{prefix}.children.{i}"),
                    c,
                    depth + 1,
                    inside_list,
                    node_count,
                    seen_ids,
                    ctx,
                    out,
                );
            }
        }
        TemplateNode::Row { gap, children, .. } | TemplateNode::Column { gap, children, .. } => {
            if !in_range(*gap, 0.0, 512.0) {
                out.push(SkinDiagnostic::error(
                    format!("{prefix}.gap"),
                    "gap must be 0–512",
                ));
            }
            for (i, c) in children.iter().enumerate() {
                validate_node(
                    &format!("{prefix}.children.{i}"),
                    c,
                    depth + 1,
                    inside_list,
                    node_count,
                    seen_ids,
                    ctx,
                    out,
                );
            }
        }
        TemplateNode::Marquee {
            speed,
            gap,
            children,
            ..
        } => {
            if !in_range(*speed, 0.0, 2000.0) {
                out.push(SkinDiagnostic::error(
                    format!("{prefix}.speed"),
                    "speed must be 0–2000 pixels a second",
                ));
            }
            if !in_range(*gap, 0.0, 2048.0) {
                out.push(SkinDiagnostic::error(
                    format!("{prefix}.gap"),
                    "gap must be 0–2048",
                ));
            }
            for (i, c) in children.iter().enumerate() {
                validate_node(
                    &format!("{prefix}.children.{i}"),
                    c,
                    depth + 1,
                    inside_list,
                    node_count,
                    seen_ids,
                    ctx,
                    out,
                );
            }
        }
        TemplateNode::Overlay { children, .. } => {
            for (i, c) in children.iter().enumerate() {
                validate_node(
                    &format!("{prefix}.children.{i}"),
                    c,
                    depth + 1,
                    inside_list,
                    node_count,
                    seen_ids,
                    ctx,
                    out,
                );
            }
        }
        TemplateNode::Text { text, size, .. } => {
            validate_text_template(&format!("{prefix}.text"), text, inside_list, ctx, out);
            if let Some(sz) = size
                && !in_range(*sz, 4.0, 400.0)
            {
                out.push(SkinDiagnostic::error(
                    format!("{prefix}.size"),
                    "font size must be 4–400",
                ));
            }
        }
        TemplateNode::RichText { bind, .. } => match ctx.resolve_binding_kind(bind, inside_list) {
            Ok(kind) if kind.matches(BindingKind::RichDocument) => {}
            Ok(kind) => out.push(SkinDiagnostic::error(
                format!("{prefix}.bind"),
                format!("binding `{bind}` has kind {kind:?}, expected rich document or string"),
            )),
            Err(err) => out.push(SkinDiagnostic::error(format!("{prefix}.bind"), err)),
        },
        TemplateNode::Image {
            source,
            radius,
            fallback,
            blur,
            ..
        } => {
            match source {
                ImageSource::Asset(path) => {
                    if let Err(err) = clean_resource_path(path) {
                        out.push(SkinDiagnostic::error(
                            format!("{prefix}.source"),
                            err.to_string(),
                        ));
                    }
                }
                ImageSource::Bind(bind) => match ctx.resolve_binding_kind(bind, inside_list) {
                    Ok(kind) if kind.matches(BindingKind::Image) => {}
                    Ok(kind) => out.push(SkinDiagnostic::error(
                        format!("{prefix}.source"),
                        format!("binding `{bind}` has kind {kind:?}, expected image"),
                    )),
                    Err(err) => out.push(SkinDiagnostic::error(format!("{prefix}.source"), err)),
                },
            }
            if !in_range(*radius, 0.0, 2000.0) {
                out.push(SkinDiagnostic::error(
                    format!("{prefix}.radius"),
                    "radius must be 0–2000",
                ));
            }
            if let Some(fb) = fallback
                && let Err(err) = clean_resource_path(fb)
            {
                out.push(SkinDiagnostic::error(
                    format!("{prefix}.fallback"),
                    err.to_string(),
                ));
            }
            if let Some(b) = blur
                && !in_range(*b, 0.0, 128.0)
            {
                out.push(SkinDiagnostic::error(
                    format!("{prefix}.blur"),
                    "blur must be 0–128",
                ));
            }
        }
        TemplateNode::Progress {
            value,
            max,
            max_bind,
            thickness,
            ..
        } => {
            if let Some(bind) = max_bind {
                match ctx.resolve_binding_kind(bind, inside_list) {
                    Ok(kind) if kind.matches(BindingKind::Number) => {}
                    Ok(kind) => out.push(SkinDiagnostic::error(
                        format!("{prefix}.max_bind"),
                        format!("binding `{bind}` has kind {kind:?}, expected number"),
                    )),
                    Err(err) => out.push(SkinDiagnostic::error(format!("{prefix}.max_bind"), err)),
                }
            }
            match ctx.resolve_binding_kind(value, inside_list) {
                Ok(kind) if kind.matches(BindingKind::Progress) => {}
                Ok(kind) => out.push(SkinDiagnostic::error(
                    format!("{prefix}.value"),
                    format!("binding `{value}` has kind {kind:?}, expected progress or number"),
                )),
                Err(err) => out.push(SkinDiagnostic::error(format!("{prefix}.value"), err)),
            }
            if !max.is_finite() || *max <= 0.0 {
                out.push(SkinDiagnostic::error(
                    format!("{prefix}.max"),
                    "max must be > 0",
                ));
            }
            if !in_range(*thickness, 1.0, 128.0) {
                out.push(SkinDiagnostic::error(
                    format!("{prefix}.thickness"),
                    "thickness must be 1–128",
                ));
            }
        }
        TemplateNode::Badge { text, .. } => {
            validate_text_template(&format!("{prefix}.text"), text, inside_list, ctx, out);
        }
        TemplateNode::Divider { thickness, .. } => {
            if !in_range(*thickness, 0.5, 32.0) {
                out.push(SkinDiagnostic::error(
                    format!("{prefix}.thickness"),
                    "thickness must be 0.5–32",
                ));
            }
        }
        TemplateNode::Decor { spec, .. } => {
            crate::load::check_decor(prefix, std::slice::from_ref(spec), out);
        }
        TemplateNode::Shader {
            dynamic_textures, ..
        } => {
            for dt in dynamic_textures {
                if dt.slot > 1 {
                    out.push(SkinDiagnostic::error(
                        format!("{prefix}.dynamic_textures"),
                        "shader dynamic texture slot must be 0 or 1",
                    ));
                }
                match ctx.resolve_binding_kind(&dt.bind, inside_list) {
                    Ok(kind) if kind.matches(BindingKind::Image) => {}
                    Ok(kind) => out.push(SkinDiagnostic::error(
                        format!("{prefix}.dynamic_textures"),
                        format!("binding `{}` has kind {kind:?}, expected image", dt.bind),
                    )),
                    Err(err) => out.push(SkinDiagnostic::error(
                        format!("{prefix}.dynamic_textures"),
                        err,
                    )),
                }
            }
        }
        TemplateNode::List {
            bind,
            key_expr,
            gap,
            item,
            empty,
            ..
        } => {
            match ctx.resolve_binding_kind(bind, inside_list) {
                Ok(kind) if kind.matches(BindingKind::List) => {}
                Ok(kind) => out.push(SkinDiagnostic::error(
                    format!("{prefix}.bind"),
                    format!("binding `{bind}` has kind {kind:?}, expected list"),
                )),
                Err(err) => out.push(SkinDiagnostic::error(format!("{prefix}.bind"), err)),
            }
            if let Some(key) = key_expr {
                let trimmed = key.trim();
                if trimmed.is_empty() {
                    out.push(SkinDiagnostic::error(
                        format!("{prefix}.key_expr"),
                        "list `:key` expression cannot be empty",
                    ));
                } else if trimmed.starts_with("item.")
                    && let Err(err) = BindingPath::parse(trimmed)
                {
                    out.push(SkinDiagnostic::error(format!("{prefix}.key_expr"), err));
                }
            }
            if !in_range(*gap, 0.0, 512.0) {
                out.push(SkinDiagnostic::error(
                    format!("{prefix}.gap"),
                    "gap must be 0–512",
                ));
            }
            validate_node(
                &format!("{prefix}.item"),
                item,
                depth + 1,
                true,
                node_count,
                seen_ids,
                ctx,
                out,
            );
            if let Some(empty_node) = empty {
                validate_node(
                    &format!("{prefix}.empty"),
                    empty_node,
                    depth + 1,
                    inside_list,
                    node_count,
                    seen_ids,
                    ctx,
                    out,
                );
            }
        }
        TemplateNode::Component { plugin, props, .. } => {
            if !valid_id(plugin) {
                out.push(SkinDiagnostic::error(
                    format!("{prefix}.plugin"),
                    "invalid plugin package id",
                ));
            }
            for (k, p) in props {
                if let Err(err) = ctx.resolve_binding_kind(p, inside_list) {
                    out.push(SkinDiagnostic::error(format!("{prefix}.props.{k}"), err));
                }
            }
        }
        TemplateNode::KitComponent {
            variant,
            props,
            slots,
            actions,
            ..
        } => {
            if let Some(v) = variant
                && (v.trim().is_empty() || v.len() > 32)
            {
                out.push(SkinDiagnostic::error(
                    format!("{prefix}.variant"),
                    "kit component variant must be 1–32 characters",
                ));
            }
            for (k, val) in props {
                match val {
                    KitPropValue::Bind(p) => {
                        if let Err(err) = ctx.resolve_binding_kind(p, inside_list) {
                            out.push(SkinDiagnostic::error(format!("{prefix}.props.{k}"), err));
                        }
                    }
                    KitPropValue::Text(tmpl) => {
                        validate_text_template(
                            &format!("{prefix}.props.{k}"),
                            tmpl,
                            inside_list,
                            ctx,
                            out,
                        );
                    }
                    KitPropValue::Number(_) | KitPropValue::Bool(_) => {}
                }
            }
            for (ev, handler) in actions {
                if ev.trim().is_empty() || handler.trim().is_empty() {
                    out.push(SkinDiagnostic::error(
                        format!("{prefix}.actions"),
                        "action event and handler name must be non-empty",
                    ));
                }
            }
            for (slot_name, children) in slots {
                if slot_name.trim().is_empty() {
                    out.push(SkinDiagnostic::error(
                        format!("{prefix}.slots"),
                        "slot name cannot be empty",
                    ));
                }
                for (i, c) in children.iter().enumerate() {
                    validate_node(
                        &format!("{prefix}.slots.{slot_name}.{i}"),
                        c,
                        depth + 1,
                        inside_list,
                        node_count,
                        seen_ids,
                        ctx,
                        out,
                    );
                }
            }
        }
        TemplateNode::LogFrame { children, .. } => {
            // The frame owns its window's one live log: its scroll and search.
            if inside_list || ctx.in_log.get() {
                out.push(SkinDiagnostic::error(
                    prefix,
                    "log_frame cannot be inside a list item or another log_frame",
                ));
            } else if ctx.log_frames.replace(ctx.log_frames.get() + 1) == 1 {
                out.push(SkinDiagnostic::error(
                    prefix,
                    "a template holds at most one log_frame",
                ));
            }
            let was_in_log = ctx.in_log.replace(true);
            for (i, c) in children.iter().enumerate() {
                validate_node(
                    &format!("{prefix}.children.{i}"),
                    c,
                    depth + 1,
                    inside_list,
                    node_count,
                    seen_ids,
                    ctx,
                    out,
                );
            }
            ctx.in_log.set(was_in_log);
        }
        TemplateNode::LogPanel { children, .. } => {
            log_part(prefix, ctx, out);
            for (i, c) in children.iter().enumerate() {
                validate_node(
                    &format!("{prefix}.children.{i}"),
                    c,
                    depth + 1,
                    inside_list,
                    node_count,
                    seen_ids,
                    ctx,
                    out,
                );
            }
        }
        TemplateNode::LogList { rows, .. } => {
            log_part(prefix, ctx, out);
            for (name, root) in [
                ("stacked", &rows.stacked),
                ("inline", &rows.inline),
                ("card", &rows.card),
                ("notice", &rows.notice),
            ] {
                let at = format!("{prefix}.rows.{name}");
                if !matches!(root, TemplateNode::LogRow { .. }) {
                    out.push(SkinDiagnostic::error(&at, "a row's root must be a log_row"));
                }
                let mut count = 0usize;
                validate_row_node(&at, root, 1, &mut count, out);
            }
        }
        TemplateNode::LogRow { .. }
        | TemplateNode::LogRowField { .. }
        | TemplateNode::LogRowSection { .. } => out.push(SkinDiagnostic::error(
            prefix,
            "log row parts belong in a log_list's rows",
        )),
        TemplateNode::LogDecor { .. }
        | TemplateNode::LogTitle { .. }
        | TemplateNode::LogSearch { .. } => log_part(prefix, ctx, out),
        TemplateNode::DialogueFrame { children, .. } => {
            // The frame owns the window's one live line: its layout, scroll
            // and pages.
            if inside_list || ctx.in_dialogue.get() {
                out.push(SkinDiagnostic::error(
                    prefix,
                    "dialogue_frame cannot be inside a list item or another dialogue_frame",
                ));
            } else if ctx.dialogue_frames.replace(ctx.dialogue_frames.get() + 1) == 1 {
                out.push(SkinDiagnostic::error(
                    prefix,
                    "a template holds at most one dialogue_frame",
                ));
            }
            let was_in_dialogue = ctx.in_dialogue.replace(true);
            for (i, c) in children.iter().enumerate() {
                validate_node(
                    &format!("{prefix}.children.{i}"),
                    c,
                    depth + 1,
                    inside_list,
                    node_count,
                    seen_ids,
                    ctx,
                    out,
                );
            }
            ctx.in_dialogue.set(was_in_dialogue);
        }
        TemplateNode::DialogueSurface { children, .. }
        | TemplateNode::DialogueContent { children, .. } => {
            dialogue_part(prefix, ctx, out);
            for (i, c) in children.iter().enumerate() {
                validate_node(
                    &format!("{prefix}.children.{i}"),
                    c,
                    depth + 1,
                    inside_list,
                    node_count,
                    seen_ids,
                    ctx,
                    out,
                );
            }
        }
        TemplateNode::DialogueText { .. }
        | TemplateNode::DialogueReply { .. }
        | TemplateNode::DialogueNameplate { .. }
        | TemplateNode::DialoguePortrait { .. }
        | TemplateNode::DialogueDecor { .. }
        | TemplateNode::DialogueShaders { .. }
        | TemplateNode::DialogueTail { .. }
        | TemplateNode::DialogueContinue { .. }
        | TemplateNode::DialogueSweep { .. } => dialogue_part(prefix, ctx, out),
    }
}

/// A `dialogue_*` part draws from its frame's line and layout.
fn dialogue_part(prefix: &str, ctx: &ValidationCtx<'_>, out: &mut Vec<SkinDiagnostic>) {
    if !ctx.in_dialogue.get() {
        out.push(SkinDiagnostic::error(
            prefix,
            "dialogue parts must be inside a dialogue_frame",
        ));
    }
}

/// A node of a [`LogRows`] tree: only row parts, and no conditions (a row's
/// fields leave themselves out).
fn validate_row_node(
    prefix: &str,
    node: &TemplateNode,
    depth: usize,
    count: &mut usize,
    out: &mut Vec<SkinDiagnostic>,
) {
    *count += 1;
    if *count > MAX_TEMPLATE_NODES || depth > MAX_TEMPLATE_DEPTH {
        if *count == MAX_TEMPLATE_NODES + 1 || depth == MAX_TEMPLATE_DEPTH + 1 {
            out.push(SkinDiagnostic::error(prefix, "row template is too large"));
        }
        return;
    }
    if node.when().is_some() {
        out.push(SkinDiagnostic::error(
            format!("{prefix}.when"),
            "log row parts take no conditions",
        ));
    }
    validate_layout(&format!("{prefix}.layout"), node.layout(), out);
    let children = match node {
        TemplateNode::LogRow { children, .. } if depth == 1 => children,
        TemplateNode::LogRowSection { children, .. } => children,
        TemplateNode::LogRowField { .. } => return,
        TemplateNode::LogRow { .. } => {
            out.push(SkinDiagnostic::error(
                prefix,
                "a log_row cannot hold another",
            ));
            return;
        }
        _ => {
            out.push(SkinDiagnostic::error(
                prefix,
                "a row holds only log_row_field and log_row_section parts",
            ));
            return;
        }
    };
    for (i, c) in children.iter().enumerate() {
        validate_row_node(&format!("{prefix}.children.{i}"), c, depth + 1, count, out);
    }
}

/// A `log_*` part draws from its frame's rows and skin.
fn log_part(prefix: &str, ctx: &ValidationCtx<'_>, out: &mut Vec<SkinDiagnostic>) {
    if !ctx.in_log.get() {
        out.push(SkinDiagnostic::error(
            prefix,
            "log parts must be inside a log_frame",
        ));
    }
}

fn validate_text_template(
    field: &str,
    tmpl: &TextTemplate,
    inside_list: bool,
    ctx: &ValidationCtx<'_>,
    out: &mut Vec<SkinDiagnostic>,
) {
    match tmpl.parse_parts() {
        Ok(parts) => {
            for part in parts {
                if let TextPart::Binding { path, .. } = part
                    && let Err(err) = ctx.resolve_binding_kind(&path, inside_list)
                {
                    out.push(SkinDiagnostic::error(field, err));
                }
            }
        }
        Err(err) => out.push(SkinDiagnostic::error(field, err)),
    }
}

fn validate_layout(field: &str, l: &NodeLayout, out: &mut Vec<SkinDiagnostic>) {
    for (name, s) in [("width", l.width), ("height", l.height)] {
        if let Some(spec) = s {
            let ok = match spec {
                SizeSpec::Auto | SizeSpec::Fill => true,
                SizeSpec::Px(v) => in_range(v, 0.0, 8192.0),
                SizeSpec::Percent(v) => in_range(v, 0.0, 400.0),
            };
            if !ok {
                out.push(SkinDiagnostic::error(
                    format!("{field}.{name}"),
                    "size must be 0–8192 px or 0–400%",
                ));
            }
        }
    }
    for (name, v) in [
        ("min_width", l.min_width),
        ("max_width", l.max_width),
        ("min_height", l.min_height),
        ("max_height", l.max_height),
    ] {
        if v.is_some_and(|x| !in_range(x, 0.0, 8192.0)) {
            out.push(SkinDiagnostic::error(
                format!("{field}.{name}"),
                "must be 0–8192",
            ));
        }
    }
    if l.padding
        .is_some_and(|p| !p.iter().all(|v| in_range(*v, 0.0, 1024.0)))
    {
        out.push(SkinDiagnostic::error(
            format!("{field}.padding"),
            "must be 0–1024",
        ));
    }
    if l.margin
        .is_some_and(|m| !m.iter().all(|v| in_range(*v, -1024.0, 1024.0)))
    {
        out.push(SkinDiagnostic::error(
            format!("{field}.margin"),
            "must be -1024–1024",
        ));
    }
    if !in_range(l.opacity, 0.0, 1.0) {
        out.push(SkinDiagnostic::error(
            format!("{field}.opacity"),
            "must be 0–1",
        ));
    }
    if !in_range(l.rotate, -360.0, 360.0) {
        out.push(SkinDiagnostic::error(
            format!("{field}.rotate"),
            "must be -360–360",
        ));
    }
}

fn in_range(v: f32, lo: f32, hi: f32) -> bool {
    v.is_finite() && (lo..=hi).contains(&v)
}

/// The built-in templates: id, file name and Vue source.
const BUILTIN_TEMPLATE_SOURCES: [(&str, &str, &str); 17] = [
    (
        TEMPLATE_DIALOGUE,
        "dialogue.vue",
        include_str!("../templates/dialogue.vue"),
    ),
    (
        TEMPLATE_HISTORY,
        "history.vue",
        include_str!("../templates/history.vue"),
    ),
    (
        TEMPLATE_DANMAKU,
        "danmaku.vue",
        include_str!("../templates/danmaku.vue"),
    ),
    (
        TEMPLATE_LYRICS,
        "lyrics.vue",
        include_str!("../templates/lyrics.vue"),
    ),
    (
        TEMPLATE_NOW_PLAYING,
        "now_playing.vue",
        include_str!("../templates/now_playing.vue"),
    ),
    (
        TEMPLATE_CAPTIONS,
        "captions.vue",
        include_str!("../templates/captions.vue"),
    ),
    (
        TEMPLATE_CLOCK,
        "clock.vue",
        include_str!("../templates/clock.vue"),
    ),
    (
        TEMPLATE_COUNTDOWN,
        "countdown.vue",
        include_str!("../templates/countdown.vue"),
    ),
    (
        TEMPLATE_COUNTER,
        "counter.vue",
        include_str!("../templates/counter.vue"),
    ),
    (
        TEMPLATE_GIFT_ALERT,
        "gift_alert.vue",
        include_str!("../templates/gift_alert.vue"),
    ),
    (
        TEMPLATE_GOAL_BAR,
        "goal_bar.vue",
        include_str!("../templates/goal_bar.vue"),
    ),
    (
        TEMPLATE_SONG_QUEUE,
        "song_queue.vue",
        include_str!("../templates/song_queue.vue"),
    ),
    (
        TEMPLATE_SUPERCHAT_BOARD,
        "superchat_board.vue",
        include_str!("../templates/superchat_board.vue"),
    ),
    (
        TEMPLATE_SUPPORTERS,
        "supporters.vue",
        include_str!("../templates/supporters.vue"),
    ),
    (
        TEMPLATE_TICKER,
        "ticker.vue",
        include_str!("../templates/ticker.vue"),
    ),
    (
        TEMPLATE_TODO,
        "todo.vue",
        include_str!("../templates/todo.vue"),
    ),
    (
        TEMPLATE_VOTE,
        "vote.vue",
        include_str!("../templates/vote.vue"),
    ),
];

/// The built-in templates (dialogue, history, danmaku, lyrics, now playing and
/// the stream/widget overlays), compiled from `templates/*.vue` on first use
/// by the same compiler that loads a package's templates.
pub fn builtin_templates() -> &'static BTreeMap<String, TemplateSpec> {
    static TEMPLATES: OnceLock<BTreeMap<String, TemplateSpec>> = OnceLock::new();
    TEMPLATES.get_or_init(|| {
        BUILTIN_TEMPLATE_SOURCES
            .iter()
            .map(|(id, file, source)| {
                let compiled = crate::vue_sfc::compile_sfc(file, source)
                    .unwrap_or_else(|errors| panic!("built-in template {file}: {errors:?}"));
                ((*id).to_owned(), compiled.spec)
            })
            .collect()
    })
}

/// The skin's whole dialogue box, part by part, in the order the parts
/// stack: what lies under the box, the box with its text, then what lies
/// over it.
pub fn dialogue_tree() -> TemplateNode {
    fn part(
        kind: fn(Option<String>, Option<Condition>, NodeLayout) -> TemplateNode,
        _role: &str,
    ) -> TemplateNode {
        kind(None, None, NodeLayout::default())
    }
    let layer = |_role: &str,
                 layer: DecorLayer,
                 kind: fn(
        Option<String>,
        Option<Condition>,
        NodeLayout,
        DecorLayer,
    ) -> TemplateNode| { kind(None, None, NodeLayout::default(), layer) };
    let decor = |id, when, layout, layer| TemplateNode::DialogueDecor {
        id,
        when,
        layout,
        layer,
    };
    let shaders = |id, when, layout, layer| TemplateNode::DialogueShaders {
        id,
        when,
        layout,
        layer,
    };
    let tail = |id, when, layout, layer| TemplateNode::DialogueTail {
        id,
        when,
        layout,
        layer,
    };
    let plate = |_role: &str, placement| TemplateNode::DialogueNameplate {
        id: None,
        when: None,
        layout: NodeLayout::default(),
        placement,
    };
    TemplateNode::DialogueFrame {
        id: None,
        when: None,
        layout: NodeLayout::default(),
        children: vec![
            layer("decor_below", DecorLayer::Below, decor),
            layer("tail_shadow", DecorLayer::Below, tail),
            layer("shaders_below", DecorLayer::Below, shaders),
            TemplateNode::DialogueSurface {
                id: None,
                when: None,
                layout: NodeLayout::default(),
                children: vec![
                    part(
                        |id, when, layout| TemplateNode::DialogueSweep { id, when, layout },
                        "sweep",
                    ),
                    layer("shaders_above", DecorLayer::Above, shaders),
                    TemplateNode::DialogueContent {
                        id: None,
                        when: None,
                        layout: NodeLayout::default(),
                        children: vec![
                            plate("nameplate_column_start", NameplatePlacement::ColumnStart),
                            part(
                                |id, when, layout| TemplateNode::DialogueReply { id, when, layout },
                                "reply",
                            ),
                            part(
                                |id, when, layout| TemplateNode::DialogueText { id, when, layout },
                                "text",
                            ),
                            plate("nameplate_column_end", NameplatePlacement::ColumnEnd),
                        ],
                    },
                ],
            },
            layer("tail", DecorLayer::Above, tail),
            layer("decor_above", DecorLayer::Above, decor),
            part(
                |id, when, layout| TemplateNode::DialoguePortrait { id, when, layout },
                "portrait",
            ),
            plate("nameplate", NameplatePlacement::Anchored),
            part(
                |id, when, layout| TemplateNode::DialogueContinue { id, when, layout },
                "continue",
            ),
        ],
    }
}

/// A template whose whole window is the skin's dialogue box
/// ([`dialogue_tree`]). The frame applies the skin's overscan itself, so
/// `default_size` is the full window and the template adds none.
#[cfg(test)]
pub(crate) fn dialogue_box_template(
    name: Localized,
    description: Localized,
    default_size: [f32; 2],
    supports_vertical: bool,
) -> TemplateSpec {
    TemplateSpec {
        typed_param_binding: None,
        name,
        description,
        overrides: None,
        default_size,
        overscan: 0.0,
        supports_vertical,
        fit: TemplateFit::Reflow,
        params: BTreeMap::new(),
        param_groups: BTreeMap::new(),
        presets: BTreeMap::new(),
        root: dialogue_tree(),
        responsive: None,
        used_components: Vec::new(),
        used_namespaces: Vec::new(),
        used_state_keys: Vec::new(),
    }
}

/// The skin's whole message log for `feed`, part by part: the panel with
/// its ornaments, title and rows, and the search button over it.
pub fn log_tree(feed: LogFeed) -> TemplateNode {
    let bare = NodeLayout::default;
    TemplateNode::LogFrame {
        id: None,
        when: None,
        layout: NodeLayout {
            width: Some(SizeSpec::Fill),
            height: Some(SizeSpec::Fill),
            ..NodeLayout::default()
        },
        feed,
        children: vec![
            TemplateNode::LogPanel {
                id: None,
                when: None,
                layout: bare(),
                children: vec![
                    TemplateNode::LogDecor {
                        id: None,
                        when: None,
                        layout: bare(),
                        layer: DecorLayer::Below,
                    },
                    TemplateNode::LogTitle {
                        id: None,
                        when: None,
                        layout: bare(),
                    },
                    TemplateNode::LogList {
                        id: None,
                        when: None,
                        layout: bare(),
                        rows: Box::default(),
                    },
                    TemplateNode::LogDecor {
                        id: None,
                        when: None,
                        layout: bare(),
                        layer: DecorLayer::Above,
                    },
                ],
            },
            TemplateNode::LogSearch {
                id: None,
                when: None,
                layout: bare(),
            },
        ],
    }
}

/// A template whose whole window is the skin's message log ([`log_tree`]).
#[cfg(test)]
pub(crate) fn message_log_template(
    name: Localized,
    description: Localized,
    default_size: [f32; 2],
    feed: LogFeed,
) -> TemplateSpec {
    TemplateSpec {
        typed_param_binding: None,
        name,
        description,
        overrides: None,
        default_size,
        overscan: 0.0,
        supports_vertical: false,
        fit: TemplateFit::Reflow,
        params: BTreeMap::new(),
        param_groups: BTreeMap::new(),
        presets: BTreeMap::new(),
        root: log_tree(feed),
        responsive: None,
        used_components: Vec::new(),
        used_namespaces: Vec::new(),
        used_state_keys: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_templates_all_validate_cleanly() {
        let templates = builtin_templates();
        assert_eq!(templates.len(), BUILTIN_TEMPLATE_SOURCES.len());
        let empty = BTreeMap::new();
        for (id, spec) in templates {
            let mut diags = Vec::new();
            validate_template(id, spec, &empty, &mut diags);
            let errors: Vec<_> = diags
                .iter()
                .filter(|d| d.severity == crate::Severity::Error)
                .collect();
            assert!(errors.is_empty(), "{id} validation errors: {errors:?}");
        }
    }

    #[test]
    fn dialogue_parts_need_one_enclosing_frame() {
        let errors = |root: TemplateNode| {
            let spec = TemplateSpec {
                root,
                ..dialogue_box_template(
                    Localized::default(),
                    Localized::default(),
                    [400.0, 200.0],
                    false,
                )
            };
            let mut diags = Vec::new();
            validate_template("t", &spec, &BTreeMap::new(), &mut diags);
            diags
                .into_iter()
                .filter(|d| d.severity == crate::Severity::Error)
                .map(|d| d.message)
                .collect::<Vec<_>>()
        };
        let text = || TemplateNode::DialogueText {
            id: None,
            when: None,
            layout: NodeLayout::default(),
        };
        let frame = |children| TemplateNode::DialogueFrame {
            id: None,
            when: None,
            layout: NodeLayout::default(),
            children,
        };
        let column = |children| TemplateNode::Column {
            id: None,
            when: None,
            layout: NodeLayout::default(),
            gap: 0.0,
            align: Default::default(),
            justify: Default::default(),
            children,
        };

        assert!(errors(dialogue_tree()).is_empty());
        assert!(errors(column(vec![frame(vec![column(vec![text()])])])).is_empty());
        assert_eq!(
            errors(column(vec![text()])),
            ["dialogue parts must be inside a dialogue_frame"]
        );
        assert_eq!(
            errors(column(vec![frame(vec![]), frame(vec![])])),
            ["a template holds at most one dialogue_frame"]
        );
        assert_eq!(
            errors(frame(vec![frame(vec![])])),
            ["dialogue_frame cannot be inside a list item or another dialogue_frame"]
        );
    }

    #[test]
    fn log_parts_need_one_enclosing_frame() {
        let errors = |root: TemplateNode| {
            let spec = TemplateSpec {
                root,
                ..message_log_template(
                    Localized::default(),
                    Localized::default(),
                    [400.0, 400.0],
                    LogFeed::History,
                )
            };
            let mut diags = Vec::new();
            validate_template("t", &spec, &BTreeMap::new(), &mut diags);
            diags
                .into_iter()
                .filter(|d| d.severity == crate::Severity::Error)
                .map(|d| d.message)
                .collect::<Vec<_>>()
        };
        let list = || TemplateNode::LogList {
            id: None,
            when: None,
            layout: NodeLayout::default(),
            rows: Box::default(),
        };
        let frame = |children| TemplateNode::LogFrame {
            id: None,
            when: None,
            layout: NodeLayout::default(),
            feed: LogFeed::Danmaku,
            children,
        };

        assert!(errors(log_tree(LogFeed::History)).is_empty());

        // A row holds only row parts, under one `log_row`, without
        // conditions; row parts belong nowhere else.
        let rows = |stacked| TemplateNode::LogList {
            id: None,
            when: None,
            layout: NodeLayout::default(),
            rows: Box::new(LogRows {
                stacked,
                ..LogRows::default()
            }),
        };
        let time = TemplateNode::LogRowField {
            id: None,
            when: None,
            layout: NodeLayout::default(),
            field: LogField::Time,
        };
        assert!(errors(frame(vec![rows(log_row(vec![time.clone()]))])).is_empty());
        assert_eq!(
            errors(frame(vec![rows(time.clone())])),
            ["a row's root must be a log_row"]
        );
        assert_eq!(
            errors(frame(vec![rows(log_row(vec![list()]))])),
            ["a row holds only log_row_field and log_row_section parts"]
        );
        assert_eq!(
            errors(frame(vec![rows(log_row(vec![
                TemplateNode::LogRowField {
                    id: None,
                    when: Some(Condition::parse_shorthand("media.paused").unwrap()),
                    layout: NodeLayout::default(),
                    field: LogField::Time,
                }
            ]))])),
            ["log row parts take no conditions"]
        );
        assert_eq!(
            errors(frame(vec![time])),
            ["log row parts belong in a log_list's rows"]
        );
        assert!(errors(frame(vec![list()])).is_empty());
        assert_eq!(errors(list()), ["log parts must be inside a log_frame"]);
        assert_eq!(
            errors(frame(vec![frame(vec![])])),
            ["log_frame cannot be inside a list item or another log_frame"]
        );
    }

    #[test]
    fn template_node_toml_roundtrip_all_variants() {
        let mut vue_templates = builtin_templates().clone();
        for spec in vue_templates.values_mut() {
            spec.typed_param_binding = None;
        }
        let vue_bundle = TemplateBundle {
            templates: vue_templates,
        };
        let vue_encoded = toml::to_string(&vue_bundle).unwrap();
        let vue_decoded: TemplateBundle = toml::from_str(&vue_encoded).unwrap();
        assert_eq!(vue_bundle, vue_decoded);
    }

    #[test]
    fn condition_shorthand_and_structured_parse() {
        assert_eq!(
            Condition::parse_shorthand("media.has_cover").unwrap(),
            Condition::Truthy(BindingPath::parse("media.has_cover").unwrap())
        );
        assert_eq!(
            Condition::parse_shorthand("!media.paused").unwrap(),
            Condition::Not(Box::new(Condition::Truthy(
                BindingPath::parse("media.paused").unwrap()
            )))
        );
        assert_eq!(
            Condition::parse_shorthand("media.status == playing").unwrap(),
            Condition::Eq(
                BindingPath::parse("media.status").unwrap(),
                ConditionLiteral::String("playing".into())
            )
        );
        assert_eq!(
            Condition::parse_shorthand("param.mode != scroll").unwrap(),
            Condition::Ne(
                BindingPath::parse("param.mode").unwrap(),
                ConditionLiteral::String("scroll".into())
            )
        );
    }

    #[test]
    fn validation_rejects_bad_bindings_and_item_outside_list() {
        let mut bad = builtin_templates()[TEMPLATE_NOW_PLAYING].clone();
        bad.root = TemplateNode::Column {
            id: Some("bad".into()),
            when: None,
            layout: NodeLayout::default(),
            gap: 4.0,
            align: AxisAlign::Start,
            justify: JustifyContent::Start,
            children: vec![
                TemplateNode::Text {
                    id: Some("t1".into()),
                    when: None,
                    layout: NodeLayout::default(),
                    text: TextTemplate::from("{media.nonexistent}"),
                    role: TextRole::Body,
                    color: None,
                    size: None,
                    align: None,
                    max_lines: None,
                    ellipsis: false,
                },
                TemplateNode::Text {
                    id: Some("t2".into()),
                    when: None,
                    layout: NodeLayout::default(),
                    text: TextTemplate::from("{item.text}"),
                    role: TextRole::Body,
                    color: None,
                    size: None,
                    align: None,
                    max_lines: None,
                    ellipsis: false,
                },
                TemplateNode::Progress {
                    id: Some("p1".into()),
                    when: None,
                    layout: NodeLayout::default(),
                    value: BindingPath::parse("media.title").unwrap(),
                    max: 1.0,
                    max_bind: None,
                    variant: ProgressVariant::Bar,
                    track_surface: SurfaceRole::Track,
                    fill_surface: SurfaceRole::Fill,
                    thickness: 4.0,
                },
                TemplateNode::Image {
                    id: Some("img1".into()),
                    when: None,
                    layout: NodeLayout::default(),
                    source: ImageSource::Bind(BindingPath::parse("media.title").unwrap()),
                    fit: ImageFit::Cover,
                    radius: 0.0,
                    fallback: None,
                    blur: None,
                    tint: None,
                },
                TemplateNode::Text {
                    id: Some("t3".into()),
                    when: None,
                    layout: NodeLayout::default(),
                    text: TextTemplate::from("{media.position_ms|bogus}"),
                    role: TextRole::Body,
                    color: None,
                    size: None,
                    align: None,
                    max_lines: None,
                    ellipsis: false,
                },
            ],
        };
        let mut diags = Vec::new();
        validate_template("test.bad", &bad, &BTreeMap::new(), &mut diags);
        assert!(diags.len() >= 5, "expected 5 errors, got: {diags:?}");
    }

    #[test]
    fn all_28_builtin_skins_validate_kit_compatibility_and_overrides() {
        let registry = crate::SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
        let entries = registry.entries();
        assert_eq!(entries.len(), 28, "expected all 28 built-in skins");
        assert!(
            registry.template_packages().is_empty(),
            "skin-only overrides in night/parchment must not register as external template packages"
        );

        let builtins = builtin_templates();
        let specialized = [
            "nanatype.subtitle",
            "nanatype.adv",
            "nanatype.livechat",
            "nanatype.echo_void",
        ];

        for entry in entries {
            let loaded = registry
                .load(&entry.id)
                .unwrap_or_else(|e| panic!("failed to load {}: {e:?}", entry.id));
            let skin = &loaded.skin;
            assert_eq!(
                skin.meta.schema,
                crate::SKIN_SCHEMA,
                "{}: must use schema = 4",
                entry.id
            );
            assert!(
                skin.design_system.is_some(),
                "{}: must declare explicit [design_system]",
                entry.id
            );
            assert!(
                skin.skin_kit.is_some(),
                "{}: missing explicit [skin.kit]",
                entry.id
            );

            if !specialized.contains(&entry.id.as_str()) {
                assert_eq!(
                    skin.provided_components.len(),
                    KitComponent::ALL.len(),
                    "{}: general skin must support all 14 Skin Kit v1 components",
                    entry.id
                );
                for (tmpl_id, spec) in builtins {
                    let compat = crate::check_skin_template_compat(skin, &spec.used_components);
                    assert!(
                        compat.compatible,
                        "{} should be compatible with {tmpl_id}, got {:?}",
                        entry.id, compat.reasons
                    );
                }
            }
        }

        // Purpose-built specialized skins validate meaningfully.
        let subtitle = registry.load("nanatype.subtitle").unwrap().skin;
        assert!(
            crate::check_skin_template_compat(
                &subtitle,
                &builtins[TEMPLATE_DIALOGUE].used_components
            )
            .compatible
        );
        let sub_np = crate::check_skin_template_compat(
            &subtitle,
            &builtins[TEMPLATE_NOW_PLAYING].used_components,
        );
        assert!(!sub_np.compatible);
        assert!(!sub_np.missing_components.is_empty());

        let adv = registry.load("nanatype.adv").unwrap().skin;
        assert!(
            crate::check_skin_template_compat(&adv, &builtins[TEMPLATE_DIALOGUE].used_components)
                .compatible
        );
        assert!(
            !crate::check_skin_template_compat(&adv, &builtins[TEMPLATE_VOTE].used_components)
                .compatible
        );

        let livechat = registry.load("nanatype.livechat").unwrap().skin;
        assert!(
            crate::check_skin_template_compat(
                &livechat,
                &builtins[TEMPLATE_DANMAKU].used_components
            )
            .compatible
        );
        assert!(
            crate::check_skin_template_compat(
                &livechat,
                &builtins[TEMPLATE_HISTORY].used_components
            )
            .compatible
        );
        assert!(
            crate::check_skin_template_compat(
                &livechat,
                &builtins[TEMPLATE_SUPERCHAT_BOARD].used_components
            )
            .compatible
        );
        assert!(
            !crate::check_skin_template_compat(
                &livechat,
                &builtins[TEMPLATE_DIALOGUE].used_components
            )
            .compatible
        );

        let echo_void = registry.load("nanatype.echo_void").unwrap().skin;
        assert!(
            crate::check_skin_template_compat(
                &echo_void,
                &builtins[TEMPLATE_DIALOGUE].used_components
            )
            .compatible
        );
        assert!(
            !crate::check_skin_template_compat(
                &echo_void,
                &builtins[TEMPLATE_TODO].used_components
            )
            .compatible
        );

        // Night & Parchment custom now_playing.vue overrides + custom kit styling.
        let night = registry.load("nanatype.night").unwrap().skin;
        let parchment = registry.load("nanatype.parchment").unwrap().skin;
        let celestial = registry.load("nanatype.celestial").unwrap().skin;
        assert!(
            night.provided_components[&KitComponent::NanaFrame]
                .surface
                .glow
                .is_some()
        );
        assert!(
            celestial.provided_components[&KitComponent::NanaFrame]
                .surface
                .inner_border_width
                > 0.0
        );

        for (id, skin) in [("night", &night), ("parchment", &parchment)] {
            let np = resolve_template(TEMPLATE_NOW_PLAYING, skin, None).unwrap();
            assert!(np.from_skin_override, "{id} should override now_playing");
            assert!(
                !np.spec.used_components.is_empty(),
                "{id} override should use Kit components"
            );
            crate::validate_override_params(
                &builtins[TEMPLATE_NOW_PLAYING].params,
                &np.spec.params,
            )
            .unwrap_or_else(|e| panic!("{id} override params invalid: {e:?}"));
            let compat = crate::check_skin_template_compat(skin, &np.spec.used_components);
            assert!(
                compat.compatible,
                "{id} override compat failed: {:?}",
                compat.reasons
            );
        }
    }
}
