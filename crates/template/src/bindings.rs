//! Authoritative host binding schema, validated binding paths, and pre-parsed
//! text interpolation templates.
//!
//! Shared between compile-time template validation and runtime scene evaluation.

use std::fmt;

use crate::template::MAX_INTERPOLATION_PARTS;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum BindingNamespace {
    Dialogue,
    Media,
    Lyrics,
    History,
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
    pub fn from_prefix(ns: &str) -> Option<Self> {
        Some(match ns {
            "dialogue" => Self::Dialogue,
            "media" => Self::Media,
            "lyrics" => Self::Lyrics,
            "history" => Self::History,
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

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Dialogue => "dialogue",
            Self::Media => "media",
            Self::Lyrics => "lyrics",
            Self::History => "history",
            Self::Plugin => "plugin",
            Self::Param => "param",
            Self::Item => "item",
            Self::Overlay => "overlay",
            Self::Chat => "chat",
            Self::Clock => "clock",
            Self::Stream => "stream",
            Self::State => "state",
        }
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
/// `param.show_cover`, `plugin.com.example.counter.count`, or `item.text`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct BindingPath(pub(crate) String);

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
        if rest.is_empty() {
            return Err(format!("invalid binding segments in `{raw}`"));
        }
        let seg_ok = match ns {
            BindingNamespace::State => rest.iter().all(|s| valid_state_segment(s)),
            BindingNamespace::Plugin => {
                if rest.len() < 2 {
                    return Err(format!(
                        "plugin binding must include plugin and field, got `{raw}`"
                    ));
                }
                let (pkg_segs, key) = rest.split_at(rest.len() - 1);
                pkg_segs.iter().all(|s| valid_segment(s)) && valid_state_segment(key[0])
            }
            _ => rest.iter().all(|s| valid_segment(s)),
        };
        if !seg_ok {
            return Err(format!("invalid binding segments in `{raw}`"));
        }
        if ns == BindingNamespace::Param && rest.len() != 1 {
            return Err(format!("param binding must be `param.<id>`, got `{raw}`"));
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

    /// For `BindingNamespace::Plugin`, parse `plugin.<pkg>.<key>` using
    /// `rsplit_once('.')` on the remainder after `"plugin."` so dotted
    /// package IDs such as `plugin.com.example.counter.count` resolve
    /// `("com.example.counter", "count")`.
    pub fn plugin_parts(&self) -> Option<(&str, &str)> {
        if self.namespace() != BindingNamespace::Plugin {
            return None;
        }
        let rest = self.0.strip_prefix("plugin.")?;
        let (pkg, key) = rest.rsplit_once('.')?;
        (!pkg.is_empty() && !key.is_empty()).then_some((pkg, key))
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

/// Authoritative descriptor for a built-in host binding path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HostBindingSpec {
    pub path: &'static str,
    pub namespace: BindingNamespace,
    pub kind: BindingKind,
}

/// Single authoritative table of all static built-in host bindings.
pub const HOST_BINDINGS: &[HostBindingSpec] = &[
    // dialogue
    HostBindingSpec {
        path: "dialogue.document",
        namespace: BindingNamespace::Dialogue,
        kind: BindingKind::RichDocument,
    },
    HostBindingSpec {
        path: "dialogue.text",
        namespace: BindingNamespace::Dialogue,
        kind: BindingKind::String,
    },
    HostBindingSpec {
        path: "dialogue.speaker.name",
        namespace: BindingNamespace::Dialogue,
        kind: BindingKind::String,
    },
    HostBindingSpec {
        path: "dialogue.speaker.color",
        namespace: BindingNamespace::Dialogue,
        kind: BindingKind::Color,
    },
    HostBindingSpec {
        path: "dialogue.has_speaker",
        namespace: BindingNamespace::Dialogue,
        kind: BindingKind::Bool,
    },
    HostBindingSpec {
        path: "dialogue.portrait",
        namespace: BindingNamespace::Dialogue,
        kind: BindingKind::Image,
    },
    HostBindingSpec {
        path: "dialogue.has_portrait",
        namespace: BindingNamespace::Dialogue,
        kind: BindingKind::Bool,
    },
    HostBindingSpec {
        path: "dialogue.reply.text",
        namespace: BindingNamespace::Dialogue,
        kind: BindingKind::String,
    },
    HostBindingSpec {
        path: "dialogue.reply.author",
        namespace: BindingNamespace::Dialogue,
        kind: BindingKind::String,
    },
    HostBindingSpec {
        path: "dialogue.reply.avatar",
        namespace: BindingNamespace::Dialogue,
        kind: BindingKind::Image,
    },
    HostBindingSpec {
        path: "dialogue.has_reply",
        namespace: BindingNamespace::Dialogue,
        kind: BindingKind::Bool,
    },
    HostBindingSpec {
        path: "dialogue.waiting",
        namespace: BindingNamespace::Dialogue,
        kind: BindingKind::Bool,
    },
    HostBindingSpec {
        path: "dialogue.visible",
        namespace: BindingNamespace::Dialogue,
        kind: BindingKind::Bool,
    },
    HostBindingSpec {
        path: "dialogue.empty",
        namespace: BindingNamespace::Dialogue,
        kind: BindingKind::Bool,
    },
    // media
    HostBindingSpec {
        path: "media.title",
        namespace: BindingNamespace::Media,
        kind: BindingKind::String,
    },
    HostBindingSpec {
        path: "media.artist",
        namespace: BindingNamespace::Media,
        kind: BindingKind::String,
    },
    HostBindingSpec {
        path: "media.album",
        namespace: BindingNamespace::Media,
        kind: BindingKind::String,
    },
    HostBindingSpec {
        path: "media.status",
        namespace: BindingNamespace::Media,
        kind: BindingKind::String,
    },
    HostBindingSpec {
        path: "media.app_name",
        namespace: BindingNamespace::Media,
        kind: BindingKind::String,
    },
    HostBindingSpec {
        path: "media.cover",
        namespace: BindingNamespace::Media,
        kind: BindingKind::Image,
    },
    HostBindingSpec {
        path: "media.cover_accent",
        namespace: BindingNamespace::Media,
        kind: BindingKind::Color,
    },
    HostBindingSpec {
        path: "media.has_cover",
        namespace: BindingNamespace::Media,
        kind: BindingKind::Bool,
    },
    HostBindingSpec {
        path: "media.playing",
        namespace: BindingNamespace::Media,
        kind: BindingKind::Bool,
    },
    HostBindingSpec {
        path: "media.paused",
        namespace: BindingNamespace::Media,
        kind: BindingKind::Bool,
    },
    HostBindingSpec {
        path: "media.has_track",
        namespace: BindingNamespace::Media,
        kind: BindingKind::Bool,
    },
    HostBindingSpec {
        path: "media.position_ms",
        namespace: BindingNamespace::Media,
        kind: BindingKind::Number,
    },
    HostBindingSpec {
        path: "media.duration_ms",
        namespace: BindingNamespace::Media,
        kind: BindingKind::Number,
    },
    HostBindingSpec {
        path: "media.progress",
        namespace: BindingNamespace::Media,
        kind: BindingKind::Progress,
    },
    // lyrics
    HostBindingSpec {
        path: "lyrics.current_doc",
        namespace: BindingNamespace::Lyrics,
        kind: BindingKind::RichDocument,
    },
    HostBindingSpec {
        path: "lyrics.current",
        namespace: BindingNamespace::Lyrics,
        kind: BindingKind::String,
    },
    HostBindingSpec {
        path: "lyrics.secondary",
        namespace: BindingNamespace::Lyrics,
        kind: BindingKind::String,
    },
    HostBindingSpec {
        path: "lyrics.next",
        namespace: BindingNamespace::Lyrics,
        kind: BindingKind::String,
    },
    HostBindingSpec {
        path: "lyrics.lines",
        namespace: BindingNamespace::Lyrics,
        kind: BindingKind::List,
    },
    HostBindingSpec {
        path: "lyrics.has_lyrics",
        namespace: BindingNamespace::Lyrics,
        kind: BindingKind::Bool,
    },
    HostBindingSpec {
        path: "lyrics.has_synced",
        namespace: BindingNamespace::Lyrics,
        kind: BindingKind::Bool,
    },
    HostBindingSpec {
        path: "lyrics.has_secondary",
        namespace: BindingNamespace::Lyrics,
        kind: BindingKind::Bool,
    },
    HostBindingSpec {
        path: "lyrics.is_interlude",
        namespace: BindingNamespace::Lyrics,
        kind: BindingKind::Bool,
    },
    // history
    HostBindingSpec {
        path: "history.items",
        namespace: BindingNamespace::History,
        kind: BindingKind::List,
    },
    HostBindingSpec {
        path: "history.title",
        namespace: BindingNamespace::History,
        kind: BindingKind::String,
    },
    HostBindingSpec {
        path: "history.has_items",
        namespace: BindingNamespace::History,
        kind: BindingKind::Bool,
    },
    // overlay
    HostBindingSpec {
        path: "overlay.width",
        namespace: BindingNamespace::Overlay,
        kind: BindingKind::Number,
    },
    HostBindingSpec {
        path: "overlay.height",
        namespace: BindingNamespace::Overlay,
        kind: BindingKind::Number,
    },
    HostBindingSpec {
        path: "overlay.is_portrait",
        namespace: BindingNamespace::Overlay,
        kind: BindingKind::Bool,
    },
    HostBindingSpec {
        path: "overlay.is_single_line",
        namespace: BindingNamespace::Overlay,
        kind: BindingKind::Bool,
    },
    HostBindingSpec {
        path: "overlay.is_vertical",
        namespace: BindingNamespace::Overlay,
        kind: BindingKind::Bool,
    },
    // live chat (paid events, danmaku, votes, songs, keywords)
    HostBindingSpec {
        path: "chat.superchats",
        namespace: BindingNamespace::Chat,
        kind: BindingKind::List,
    },
    HostBindingSpec {
        path: "chat.supporters",
        namespace: BindingNamespace::Chat,
        kind: BindingKind::List,
    },
    HostBindingSpec {
        path: "chat.messages",
        namespace: BindingNamespace::Chat,
        kind: BindingKind::List,
    },
    HostBindingSpec {
        path: "chat.has_superchats",
        namespace: BindingNamespace::Chat,
        kind: BindingKind::Bool,
    },
    HostBindingSpec {
        path: "chat.has_supporters",
        namespace: BindingNamespace::Chat,
        kind: BindingKind::Bool,
    },
    HostBindingSpec {
        path: "chat.has_messages",
        namespace: BindingNamespace::Chat,
        kind: BindingKind::Bool,
    },
    HostBindingSpec {
        path: "chat.has_gift",
        namespace: BindingNamespace::Chat,
        kind: BindingKind::Bool,
    },
    HostBindingSpec {
        path: "chat.has_member",
        namespace: BindingNamespace::Chat,
        kind: BindingKind::Bool,
    },
    HostBindingSpec {
        path: "chat.has_superchat",
        namespace: BindingNamespace::Chat,
        kind: BindingKind::Bool,
    },
    HostBindingSpec {
        path: "chat.has_latest",
        namespace: BindingNamespace::Chat,
        kind: BindingKind::Bool,
    },
    HostBindingSpec {
        path: "chat.superchat_count",
        namespace: BindingNamespace::Chat,
        kind: BindingKind::Number,
    },
    HostBindingSpec {
        path: "chat.superchat_total",
        namespace: BindingNamespace::Chat,
        kind: BindingKind::Number,
    },
    HostBindingSpec {
        path: "chat.gift_count",
        namespace: BindingNamespace::Chat,
        kind: BindingKind::Number,
    },
    HostBindingSpec {
        path: "chat.gift_total",
        namespace: BindingNamespace::Chat,
        kind: BindingKind::Number,
    },
    HostBindingSpec {
        path: "chat.member_count",
        namespace: BindingNamespace::Chat,
        kind: BindingKind::Number,
    },
    HostBindingSpec {
        path: "chat.member_total",
        namespace: BindingNamespace::Chat,
        kind: BindingKind::Number,
    },
    HostBindingSpec {
        path: "chat.revenue_total",
        namespace: BindingNamespace::Chat,
        kind: BindingKind::Number,
    },
    HostBindingSpec {
        path: "chat.message_count",
        namespace: BindingNamespace::Chat,
        kind: BindingKind::Number,
    },
    HostBindingSpec {
        path: "chat.vote.options",
        namespace: BindingNamespace::Chat,
        kind: BindingKind::List,
    },
    HostBindingSpec {
        path: "chat.songs",
        namespace: BindingNamespace::Chat,
        kind: BindingKind::List,
    },
    HostBindingSpec {
        path: "chat.vote.active",
        namespace: BindingNamespace::Chat,
        kind: BindingKind::Bool,
    },
    HostBindingSpec {
        path: "chat.vote.open",
        namespace: BindingNamespace::Chat,
        kind: BindingKind::Bool,
    },
    HostBindingSpec {
        path: "chat.vote.closed",
        namespace: BindingNamespace::Chat,
        kind: BindingKind::Bool,
    },
    HostBindingSpec {
        path: "chat.vote.has_timer",
        namespace: BindingNamespace::Chat,
        kind: BindingKind::Bool,
    },
    HostBindingSpec {
        path: "chat.vote.has_leader",
        namespace: BindingNamespace::Chat,
        kind: BindingKind::Bool,
    },
    HostBindingSpec {
        path: "chat.has_songs",
        namespace: BindingNamespace::Chat,
        kind: BindingKind::Bool,
    },
    HostBindingSpec {
        path: "chat.has_now_song",
        namespace: BindingNamespace::Chat,
        kind: BindingKind::Bool,
    },
    HostBindingSpec {
        path: "chat.now_song.has_avatar",
        namespace: BindingNamespace::Chat,
        kind: BindingKind::Bool,
    },
    HostBindingSpec {
        path: "chat.vote.title",
        namespace: BindingNamespace::Chat,
        kind: BindingKind::String,
    },
    HostBindingSpec {
        path: "chat.vote.leader",
        namespace: BindingNamespace::Chat,
        kind: BindingKind::String,
    },
    HostBindingSpec {
        path: "chat.now_song.song",
        namespace: BindingNamespace::Chat,
        kind: BindingKind::String,
    },
    HostBindingSpec {
        path: "chat.now_song.text",
        namespace: BindingNamespace::Chat,
        kind: BindingKind::String,
    },
    HostBindingSpec {
        path: "chat.now_song.user",
        namespace: BindingNamespace::Chat,
        kind: BindingKind::String,
    },
    HostBindingSpec {
        path: "chat.now_song.name",
        namespace: BindingNamespace::Chat,
        kind: BindingKind::String,
    },
    HostBindingSpec {
        path: "chat.now_song.index",
        namespace: BindingNamespace::Chat,
        kind: BindingKind::Number,
    },
    HostBindingSpec {
        path: "chat.now_song.at_ms",
        namespace: BindingNamespace::Chat,
        kind: BindingKind::Number,
    },
    HostBindingSpec {
        path: "chat.vote.total",
        namespace: BindingNamespace::Chat,
        kind: BindingKind::Number,
    },
    HostBindingSpec {
        path: "chat.vote.remaining_ms",
        namespace: BindingNamespace::Chat,
        kind: BindingKind::Number,
    },
    HostBindingSpec {
        path: "chat.vote.option_count",
        namespace: BindingNamespace::Chat,
        kind: BindingKind::Number,
    },
    HostBindingSpec {
        path: "chat.song_count",
        namespace: BindingNamespace::Chat,
        kind: BindingKind::Number,
    },
    HostBindingSpec {
        path: "chat.now_song.avatar",
        namespace: BindingNamespace::Chat,
        kind: BindingKind::Image,
    },
    HostBindingSpec {
        path: "chat.keywords",
        namespace: BindingNamespace::Chat,
        kind: BindingKind::List,
    },
    HostBindingSpec {
        path: "chat.has_keywords",
        namespace: BindingNamespace::Chat,
        kind: BindingKind::Bool,
    },
    HostBindingSpec {
        path: "chat.keyword_total",
        namespace: BindingNamespace::Chat,
        kind: BindingKind::Number,
    },
    // clock
    HostBindingSpec {
        path: "clock.time",
        namespace: BindingNamespace::Clock,
        kind: BindingKind::String,
    },
    HostBindingSpec {
        path: "clock.time_seconds",
        namespace: BindingNamespace::Clock,
        kind: BindingKind::String,
    },
    HostBindingSpec {
        path: "clock.date",
        namespace: BindingNamespace::Clock,
        kind: BindingKind::String,
    },
    HostBindingSpec {
        path: "clock.hour",
        namespace: BindingNamespace::Clock,
        kind: BindingKind::Number,
    },
    HostBindingSpec {
        path: "clock.minute",
        namespace: BindingNamespace::Clock,
        kind: BindingKind::Number,
    },
    HostBindingSpec {
        path: "clock.second",
        namespace: BindingNamespace::Clock,
        kind: BindingKind::Number,
    },
    HostBindingSpec {
        path: "clock.weekday",
        namespace: BindingNamespace::Clock,
        kind: BindingKind::Number,
    },
    HostBindingSpec {
        path: "clock.unix_ms",
        namespace: BindingNamespace::Clock,
        kind: BindingKind::Number,
    },
    HostBindingSpec {
        path: "clock.session_ms",
        namespace: BindingNamespace::Clock,
        kind: BindingKind::Number,
    },
    // stream
    HostBindingSpec {
        path: "stream.todos",
        namespace: BindingNamespace::Stream,
        kind: BindingKind::List,
    },
    HostBindingSpec {
        path: "stream.counter.label",
        namespace: BindingNamespace::Stream,
        kind: BindingKind::String,
    },
    HostBindingSpec {
        path: "stream.countdown.label",
        namespace: BindingNamespace::Stream,
        kind: BindingKind::String,
    },
    HostBindingSpec {
        path: "stream.caption.text",
        namespace: BindingNamespace::Stream,
        kind: BindingKind::String,
    },
    HostBindingSpec {
        path: "stream.obs.scene",
        namespace: BindingNamespace::Stream,
        kind: BindingKind::String,
    },
    HostBindingSpec {
        path: "stream.counter.value",
        namespace: BindingNamespace::Stream,
        kind: BindingKind::Number,
    },
    HostBindingSpec {
        path: "stream.countdown.remaining_ms",
        namespace: BindingNamespace::Stream,
        kind: BindingKind::Number,
    },
    HostBindingSpec {
        path: "stream.countdown.total_ms",
        namespace: BindingNamespace::Stream,
        kind: BindingKind::Number,
    },
    HostBindingSpec {
        path: "stream.todo_count",
        namespace: BindingNamespace::Stream,
        kind: BindingKind::Number,
    },
    HostBindingSpec {
        path: "stream.todo_done",
        namespace: BindingNamespace::Stream,
        kind: BindingKind::Number,
    },
    HostBindingSpec {
        path: "stream.countdown.progress",
        namespace: BindingNamespace::Stream,
        kind: BindingKind::Progress,
    },
    HostBindingSpec {
        path: "stream.todo_progress",
        namespace: BindingNamespace::Stream,
        kind: BindingKind::Progress,
    },
    HostBindingSpec {
        path: "stream.countdown.active",
        namespace: BindingNamespace::Stream,
        kind: BindingKind::Bool,
    },
    HostBindingSpec {
        path: "stream.countdown.running",
        namespace: BindingNamespace::Stream,
        kind: BindingKind::Bool,
    },
    HostBindingSpec {
        path: "stream.countdown.paused",
        namespace: BindingNamespace::Stream,
        kind: BindingKind::Bool,
    },
    HostBindingSpec {
        path: "stream.countdown.done",
        namespace: BindingNamespace::Stream,
        kind: BindingKind::Bool,
    },
    HostBindingSpec {
        path: "stream.countdown.has_label",
        namespace: BindingNamespace::Stream,
        kind: BindingKind::Bool,
    },
    HostBindingSpec {
        path: "stream.counter.has_label",
        namespace: BindingNamespace::Stream,
        kind: BindingKind::Bool,
    },
    HostBindingSpec {
        path: "stream.has_todos",
        namespace: BindingNamespace::Stream,
        kind: BindingKind::Bool,
    },
    HostBindingSpec {
        path: "stream.caption.active",
        namespace: BindingNamespace::Stream,
        kind: BindingKind::Bool,
    },
    HostBindingSpec {
        path: "stream.caption.partial",
        namespace: BindingNamespace::Stream,
        kind: BindingKind::Bool,
    },
    HostBindingSpec {
        path: "stream.obs.connected",
        namespace: BindingNamespace::Stream,
        kind: BindingKind::Bool,
    },
];

/// Slot fields supported under `chat.gift.*`, `chat.member.*`,
/// `chat.superchat.*`, and `chat.latest.*`.
pub const CHAT_SLOT_FIELDS: &[(&str, BindingKind)] = &[
    ("user", BindingKind::String),
    ("name", BindingKind::String),
    ("text", BindingKind::String),
    ("amount", BindingKind::String),
    ("gift", BindingKind::String),
    ("kind", BindingKind::String),
    ("platform", BindingKind::String),
    ("avatar", BindingKind::Image),
    ("num", BindingKind::Number),
    ("price", BindingKind::Number),
    ("tier", BindingKind::Number),
    ("guard", BindingKind::Number),
    ("at_ms", BindingKind::Number),
    ("remaining_ms", BindingKind::Number),
    ("remaining", BindingKind::Progress),
    ("fresh", BindingKind::Bool),
    ("has_avatar", BindingKind::Bool),
    ("has_text", BindingKind::Bool),
];

/// Static host schema lookup for built-in binding paths.
pub fn host_binding_kind(path: &str) -> Option<BindingKind> {
    if let Some(spec) = HOST_BINDINGS.iter().find(|s| s.path == path) {
        return Some(spec.kind);
    }
    if path.starts_with("chat.") {
        return chat_slot_kind(path);
    }
    None
}

/// Iterator over all static built-in host binding descriptors.
pub fn all_host_binding_paths() -> impl Iterator<Item = &'static HostBindingSpec> {
    HOST_BINDINGS.iter()
}

/// `chat.gift.*`, `chat.member.*`, `chat.superchat.*` and `chat.latest.*`:
/// the latest event of that kind, with the same fields as a chat list item.
fn chat_slot_kind(path: &str) -> Option<BindingKind> {
    let rest = path.strip_prefix("chat.")?;
    let (slot, field) = rest.split_once('.')?;
    if !matches!(slot, "gift" | "member" | "superchat" | "latest") {
        return None;
    }
    CHAT_SLOT_FIELDS
        .iter()
        .find(|(name, _)| *name == field)
        .map(|(_, kind)| *kind)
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
/// `}}` literal braces, pre-parsed into [`TextPart`]s at construction time
/// so runtime rendering performs zero string re-parsing.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TextTemplate(String, Vec<TextPart>, Option<String>);

fn parse_text_parts(raw: &str) -> Result<Vec<TextPart>, String> {
    let mut parts = Vec::new();
    let mut lit = String::new();
    let mut chars = raw.chars().peekable();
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

impl TextTemplate {
    pub fn new(raw: impl Into<String>) -> Self {
        let raw = raw.into();
        match parse_text_parts(&raw) {
            Ok(parts) => Self(raw, parts, None),
            Err(err) => Self(raw, Vec::new(), Some(err)),
        }
    }

    pub fn from_binding(path: BindingPath) -> Self {
        let raw = format!("{{{}}}", path.as_str());
        let part = TextPart::Binding {
            path,
            formatter: ValueFormatter::None,
        };
        Self(raw, vec![part], None)
    }

    /// Construct directly from pre-parsed parts without round-trip re-parsing.
    pub fn from_parts(raw: String, parts: Vec<TextPart>) -> Self {
        let binding_count = parts
            .iter()
            .filter(|part| matches!(part, TextPart::Binding { .. }))
            .count();
        if binding_count > MAX_INTERPOLATION_PARTS {
            Self(
                raw,
                Vec::new(),
                Some(format!(
                    "at most {MAX_INTERPOLATION_PARTS} interpolation placeholders per text node"
                )),
            )
        } else {
            Self(raw, parts, None)
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Pre-parsed template parts (zero allocation, zero runtime re-parsing).
    pub fn parts(&self) -> &[TextPart] {
        &self.1
    }

    /// Pre-parsed template parts, or the compile-time parse error if malformed.
    pub fn try_parts(&self) -> Result<&[TextPart], &str> {
        match &self.2 {
            Some(err) => Err(err.as_str()),
            None => Ok(&self.1),
        }
    }

    /// Whether this template contains any dynamic binding placeholders.
    pub fn has_bindings(&self) -> bool {
        self.1.iter().any(|p| matches!(p, TextPart::Binding { .. }))
    }
}

impl From<&str> for TextTemplate {
    fn from(s: &str) -> Self {
        Self::new(s)
    }
}

impl From<String> for TextTemplate {
    fn from(s: String) -> Self {
        Self::new(s)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn host_bindings_table_is_unique_and_consistent() {
        let mut seen = HashSet::new();
        for spec in HOST_BINDINGS {
            assert!(
                seen.insert(spec.path),
                "duplicate host binding `{}`",
                spec.path
            );
            let parsed = BindingPath::parse(spec.path)
                .unwrap_or_else(|e| panic!("invalid host binding `{}`: {e}", spec.path));
            assert_eq!(parsed.namespace(), spec.namespace, "{}", spec.path);
            assert_eq!(host_binding_kind(spec.path), Some(spec.kind));
        }
        assert!(HOST_BINDINGS.len() >= 100);
    }

    #[test]
    fn plugin_binding_parses_dotted_package_ids_with_rsplit_once() {
        let dotted = BindingPath::parse("plugin.com.example.counter.count").unwrap();
        assert_eq!(dotted.namespace(), BindingNamespace::Plugin);
        assert_eq!(
            dotted.plugin_parts(),
            Some(("com.example.counter", "count"))
        );

        let camel = BindingPath::parse("plugin.com.example.app.totalCount").unwrap();
        assert_eq!(
            camel.plugin_parts(),
            Some(("com.example.app", "totalCount"))
        );

        let simple = BindingPath::parse("plugin.counter.value").unwrap();
        assert_eq!(simple.plugin_parts(), Some(("counter", "value")));
    }

    #[test]
    fn text_template_pre_parses_parts_and_errors() {
        let ok = TextTemplate::from("Track: {media.title|upper} {{ok}}");
        assert!(ok.has_bindings());
        assert_eq!(
            ok.try_parts().unwrap(),
            &[
                TextPart::Literal("Track: ".into()),
                TextPart::Binding {
                    path: BindingPath::parse("media.title").unwrap(),
                    formatter: ValueFormatter::Upper,
                },
                TextPart::Literal(" {ok}".into()),
            ]
        );

        let bad = TextTemplate::from("Broken {media.title");
        assert!(bad.try_parts().is_err());
    }

    #[test]
    fn chat_slot_name_and_now_song_fields_validate() {
        for path in [
            "chat.gift.name",
            "chat.member.name",
            "chat.superchat.name",
            "chat.latest.name",
            "chat.now_song.name",
            "chat.now_song.text",
            "chat.now_song.index",
            "chat.now_song.at_ms",
        ] {
            assert!(
                host_binding_kind(path).is_some(),
                "expected `{path}` in host binding schema"
            );
        }
    }
}
