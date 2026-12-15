use serde::{Deserialize, Deserializer, Serialize, Serializer, ser::SerializeMap};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

pub const MAX_MESSAGE_BYTES: usize = 256 * 1024;
pub const MAX_SCRIPT_BYTES: usize = 128 * 1024;
pub const MAX_QUEUED_EVENTS: usize = 32;
pub const MAX_DRAW_COMMANDS: usize = 2048;
/// Synchronous `useData` queries one dispatch may issue via `host_data_query`.
pub const MAX_DATA_REQUESTS: usize = 8;
/// Serialized bytes of one `host_data_query` result.
pub const MAX_DATA_RESULT_BYTES: usize = 64 * 1024;
/// Serialized bytes of all `host_data_query` results within one dispatch.
pub const MAX_DATA_EVENT_BYTES: usize = 120 * 1024;
/// Serialized bytes of one `host_data_query` request query object.
pub const MAX_DATA_QUERY_BYTES: usize = 1024;
/// `nana.log` / `console.*` lines one dispatch may carry; later ones are only counted.
pub const MAX_LOG_LINES: usize = 16;
/// Bytes of one log message.
pub const MAX_LOG_BYTES: usize = 512;
/// Maximum plugin-exported binding entries per update.
pub const MAX_PLUGIN_BINDINGS: usize = 64;
/// Maximum bytes of a single plugin binding string value.
pub const MAX_PLUGIN_BINDING_TEXT_BYTES: usize = 2048;
/// Maximum items in a plugin binding list.
pub const MAX_PLUGIN_BINDING_LIST_ITEMS: usize = 64;
/// Maximum fields in a single list item inside a plugin binding list.
pub const MAX_PLUGIN_BINDING_ITEM_FIELDS: usize = 16;
/// Maximum combined serialized bytes across all plugin bindings in an update.
pub const MAX_PLUGIN_BINDINGS_BYTES: usize = 32 * 1024;

/// Minimum configurable per-package linear memory cap (2 MiB, matching snapshot baseline).
pub const MIN_MEMORY_LIMIT_BYTES: usize = 2 * 1024 * 1024;
/// Default per-package linear memory cap (8 MiB).
pub const DEFAULT_MEMORY_LIMIT_BYTES: usize = 8 * 1024 * 1024;
/// Maximum configurable per-package linear memory cap when declared (16 MiB).
pub const MAX_MEMORY_LIMIT_BYTES: usize = 16 * 1024 * 1024;
/// Minimum interval between `onTick` dispatches (1 Hz).
pub const TICK_INTERVAL_MS: u64 = 1000;
/// Default consecutive timeout/OOM/trap failures before tripping a package circuit breaker.
pub const DEFAULT_CIRCUIT_BREAKER_THRESHOLD: u32 = 3;

const CANVAS_MAGIC: u32 = 0x4e43_414e; // "NCAN"
const OP_CLEAR: u32 = 0;
const OP_RECT: u32 = 1;
const OP_ROUND_RECT: u32 = 2;
const OP_CIRCLE: u32 = 3;
const OP_LINE: u32 = 4;
const OP_POLYLINE: u32 = 5;
const OP_TEXT: u32 = 6;

/// Read-only synchronous data provider exposed to Wasm scripts via `nanatype::host_data_query`.
pub trait DataAccess: Send + Sync {
    fn answer(&self, id: &str, query: &serde_json::Value) -> Result<serde_json::Value, String>;
}

impl<F> DataAccess for F
where
    F: Fn(&str, &serde_json::Value) -> Result<serde_json::Value, String> + Send + Sync,
{
    fn answer(&self, id: &str, query: &serde_json::Value) -> Result<serde_json::Value, String> {
        (self)(id, query)
    }
}

/// Subscribed event bitmask (`u64`) for lock-free pre-queue event filtering.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct EventMask(pub u64);

impl EventMask {
    pub const NONE: Self = Self(0);
    pub const INIT: Self = Self(1 << 0);
    pub const TICK: Self = Self(1 << 1);
    pub const COMMAND: Self = Self(1 << 2);
    pub const LINE_START: Self = Self(1 << 3);
    pub const LINE_END: Self = Self(1 << 4);
    pub const SPEAKING: Self = Self(1 << 5);
    pub const EXPRESSION: Self = Self(1 << 6);
    pub const PORTRAIT: Self = Self(1 << 7);
    pub const SHAKE: Self = Self(1 << 8);
    pub const VTS: Self = Self(1 << 9);
    pub const CHAT_MESSAGE: Self = Self(1 << 10);
    pub const DANMAKU: Self = Self(1 << 11);
    pub const SUPERCHAT: Self = Self(1 << 12);
    pub const GIFT: Self = Self(1 << 13);
    pub const MEDIA_UPDATE: Self = Self(1 << 14);
    pub const LYRIC_LINE: Self = Self(1 << 15);
    pub const PARAM_CHANGE: Self = Self(1 << 16);
    /// Matches custom/non-built-in events only; never bypasses built-in event bit filtering.
    pub const ANY_CUSTOM: Self = Self(1 << 32);
    /// Set by wildcard `onEvent(handler)` subscriptions.
    pub const WILDCARD: Self = Self(1 << 33);

    pub const fn from_parts(lo: u32, hi: u32) -> Self {
        Self((lo as u64) | ((hi as u64) << 32))
    }

    pub fn from_event_type(event_type: &str) -> Self {
        match event_type {
            "init" => Self::INIT,
            "tick" => Self::TICK,
            "command" => Self::COMMAND,
            "line_start" => Self::LINE_START,
            "line_end" => Self::LINE_END,
            "speaking" => Self::SPEAKING,
            "expression" => Self::EXPRESSION,
            "portrait" => Self::PORTRAIT,
            "shake" => Self::SHAKE,
            "vts" => Self::VTS,
            "chat_message" => Self::CHAT_MESSAGE,
            "danmaku" => Self::DANMAKU,
            "superchat" => Self::SUPERCHAT,
            "gift" => Self::GIFT,
            "media_update" => Self::MEDIA_UPDATE,
            "lyric_line" => Self::LYRIC_LINE,
            "param_change" => Self::PARAM_CHANGE,
            _ => Self::ANY_CUSTOM,
        }
    }

    pub const fn matches_mask(self, event_mask: Self) -> bool {
        (self.0 & (event_mask.0 | Self::WILDCARD.0)) != 0
    }

    pub fn matches(self, event_type: &str) -> bool {
        self.matches_mask(Self::from_event_type(event_type))
    }
}

/// Typed host event delivered to subscribed plugins.
#[derive(Debug, Clone, PartialEq)]
pub enum HostEvent {
    Init,
    Tick {
        now_ms: f64,
    },
    Command {
        id: String,
        payload: Option<serde_json::Value>,
    },
    LineStart {
        id: u64,
        text: String,
        markup: String,
        speaker: String,
    },
    LineEnd {
        id: u64,
    },
    Speaking {
        speaking: bool,
    },
    Expression {
        name: String,
        intensity: Option<f32>,
    },
    Portrait {
        variant: String,
    },
    Shake {
        amp: f32,
        ms: u32,
    },
    Vts {
        action: serde_json::Value,
    },
    ChatMessage {
        platform: String,
        author: String,
        text: String,
    },
    Danmaku {
        platform: String,
        author: String,
        text: String,
        guard: u8,
    },
    Superchat {
        platform: String,
        author: String,
        text: String,
        price: f64,
    },
    Gift {
        platform: String,
        author: String,
        text: String,
        gift: String,
        num: u32,
        coin: u64,
        price: f64,
    },
    MediaUpdate {
        has_track: bool,
        title: String,
        artist: String,
        album: String,
        app_name: String,
        status: String,
        playing: bool,
        duration_ms: u64,
        has_cover: bool,
    },
    LyricLine {
        text: String,
        secondary: String,
        is_interlude: bool,
    },
    ParamChange {
        skin: String,
    },
    Custom {
        event_type: String,
        fields: serde_json::Map<String, serde_json::Value>,
    },
}

impl HostEvent {
    pub const fn event_mask(&self) -> EventMask {
        match self {
            Self::Init => EventMask::INIT,
            Self::Tick { .. } => EventMask::TICK,
            Self::Command { .. } => EventMask::COMMAND,
            Self::LineStart { .. } => EventMask::LINE_START,
            Self::LineEnd { .. } => EventMask::LINE_END,
            Self::Speaking { .. } => EventMask::SPEAKING,
            Self::Expression { .. } => EventMask::EXPRESSION,
            Self::Portrait { .. } => EventMask::PORTRAIT,
            Self::Shake { .. } => EventMask::SHAKE,
            Self::Vts { .. } => EventMask::VTS,
            Self::ChatMessage { .. } => EventMask::CHAT_MESSAGE,
            Self::Danmaku { .. } => EventMask::DANMAKU,
            Self::Superchat { .. } => EventMask::SUPERCHAT,
            Self::Gift { .. } => EventMask::GIFT,
            Self::MediaUpdate { .. } => EventMask::MEDIA_UPDATE,
            Self::LyricLine { .. } => EventMask::LYRIC_LINE,
            Self::ParamChange { .. } => EventMask::PARAM_CHANGE,
            Self::Custom { .. } => EventMask::ANY_CUSTOM,
        }
    }

    pub fn event_type(&self) -> &str {
        match self {
            Self::Init => "init",
            Self::Tick { .. } => "tick",
            Self::Command { .. } => "command",
            Self::LineStart { .. } => "line_start",
            Self::LineEnd { .. } => "line_end",
            Self::Speaking { .. } => "speaking",
            Self::Expression { .. } => "expression",
            Self::Portrait { .. } => "portrait",
            Self::Shake { .. } => "shake",
            Self::Vts { .. } => "vts",
            Self::ChatMessage { .. } => "chat_message",
            Self::Danmaku { .. } => "danmaku",
            Self::Superchat { .. } => "superchat",
            Self::Gift { .. } => "gift",
            Self::MediaUpdate { .. } => "media_update",
            Self::LyricLine { .. } => "lyric_line",
            Self::ParamChange { .. } => "param_change",
            Self::Custom { event_type, .. } => event_type.as_str(),
        }
    }

    /// Encode this event into shared wire JSON bytes for a single or multi-slot broadcast.
    pub fn to_wire_bytes(&self) -> Result<Arc<[u8]>, EventError> {
        let bytes = serde_json::to_vec(self).map_err(|_| EventError::TooLarge)?;
        if bytes.len() > MAX_MESSAGE_BYTES / 2 {
            return Err(EventError::TooLarge);
        }
        Ok(Arc::from(bytes))
    }

    /// Convert an untyped JSON event object into a typed [`HostEvent`].
    pub fn from_json(value: serde_json::Value) -> Result<Self, String> {
        let mut obj = match value {
            serde_json::Value::Object(map) => map,
            _ => return Err("host event must be a JSON object".into()),
        };
        let event_type = obj
            .remove("type")
            .and_then(|v| v.as_str().map(str::to_owned))
            .ok_or_else(|| "host event missing string `type`".to_owned())?;

        let take_str = |obj: &mut serde_json::Map<String, serde_json::Value>, k: &str| {
            obj.remove(k)
                .and_then(|v| v.as_str().map(str::to_owned))
                .unwrap_or_default()
        };
        let take_u64 = |obj: &mut serde_json::Map<String, serde_json::Value>, k: &str| {
            obj.remove(k).and_then(|v| v.as_u64()).unwrap_or(0)
        };
        let take_f64 = |obj: &mut serde_json::Map<String, serde_json::Value>, k: &str| {
            obj.remove(k).and_then(|v| v.as_f64()).unwrap_or(0.0)
        };
        let take_bool = |obj: &mut serde_json::Map<String, serde_json::Value>, k: &str| {
            obj.remove(k).and_then(|v| v.as_bool()).unwrap_or(false)
        };

        Ok(match event_type.as_str() {
            "init" => Self::Init,
            "tick" => Self::Tick {
                now_ms: take_f64(&mut obj, "now_ms"),
            },
            "command" => Self::Command {
                id: take_str(&mut obj, "id"),
                payload: obj.remove("payload"),
            },
            "line_start" => Self::LineStart {
                id: take_u64(&mut obj, "id"),
                text: take_str(&mut obj, "text"),
                markup: take_str(&mut obj, "markup"),
                speaker: take_str(&mut obj, "speaker"),
            },
            "line_end" => Self::LineEnd {
                id: take_u64(&mut obj, "id"),
            },
            "speaking" => Self::Speaking {
                speaking: take_bool(&mut obj, "speaking"),
            },
            "expression" => Self::Expression {
                name: take_str(&mut obj, "name"),
                intensity: obj
                    .remove("intensity")
                    .and_then(|v| v.as_f64())
                    .map(|v| v as f32),
            },
            "portrait" => Self::Portrait {
                variant: take_str(&mut obj, "variant"),
            },
            "shake" => Self::Shake {
                amp: take_f64(&mut obj, "amp") as f32,
                ms: take_u64(&mut obj, "ms") as u32,
            },
            "vts" => Self::Vts {
                action: obj.remove("action").unwrap_or(serde_json::Value::Null),
            },
            "chat_message" => Self::ChatMessage {
                platform: take_str(&mut obj, "platform"),
                author: take_str(&mut obj, "author"),
                text: take_str(&mut obj, "text"),
            },
            "danmaku" => Self::Danmaku {
                platform: take_str(&mut obj, "platform"),
                author: take_str(&mut obj, "author"),
                text: take_str(&mut obj, "text"),
                guard: take_u64(&mut obj, "guard") as u8,
            },
            "superchat" => Self::Superchat {
                platform: take_str(&mut obj, "platform"),
                author: take_str(&mut obj, "author"),
                text: take_str(&mut obj, "text"),
                price: take_f64(&mut obj, "price"),
            },
            "gift" => Self::Gift {
                platform: take_str(&mut obj, "platform"),
                author: take_str(&mut obj, "author"),
                text: take_str(&mut obj, "text"),
                gift: take_str(&mut obj, "gift"),
                num: take_u64(&mut obj, "num") as u32,
                coin: take_u64(&mut obj, "coin"),
                price: take_f64(&mut obj, "price"),
            },
            "media_update" => Self::MediaUpdate {
                has_track: take_bool(&mut obj, "has_track"),
                title: take_str(&mut obj, "title"),
                artist: take_str(&mut obj, "artist"),
                album: take_str(&mut obj, "album"),
                app_name: take_str(&mut obj, "app_name"),
                status: take_str(&mut obj, "status"),
                playing: take_bool(&mut obj, "playing"),
                duration_ms: take_u64(&mut obj, "duration_ms"),
                has_cover: take_bool(&mut obj, "has_cover"),
            },
            "lyric_line" => Self::LyricLine {
                text: take_str(&mut obj, "text"),
                secondary: take_str(&mut obj, "secondary"),
                is_interlude: take_bool(&mut obj, "is_interlude"),
            },
            "param_change" => Self::ParamChange {
                skin: take_str(&mut obj, "skin"),
            },
            _ => Self::Custom {
                event_type,
                fields: obj,
            },
        })
    }
}

impl Serialize for HostEvent {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;
        map.serialize_entry("type", self.event_type())?;
        match self {
            Self::Init => {}
            Self::Tick { now_ms } => {
                map.serialize_entry("now_ms", now_ms)?;
            }
            Self::Command { id, payload } => {
                map.serialize_entry("id", id)?;
                if let Some(p) = payload {
                    map.serialize_entry("payload", p)?;
                }
            }
            Self::LineStart {
                id,
                text,
                markup,
                speaker,
            } => {
                map.serialize_entry("id", id)?;
                map.serialize_entry("text", text)?;
                map.serialize_entry("markup", markup)?;
                map.serialize_entry("speaker", speaker)?;
            }
            Self::LineEnd { id } => {
                map.serialize_entry("id", id)?;
            }
            Self::Speaking { speaking } => {
                map.serialize_entry("speaking", speaking)?;
            }
            Self::Expression { name, intensity } => {
                map.serialize_entry("name", name)?;
                if let Some(i) = intensity {
                    map.serialize_entry("intensity", i)?;
                }
            }
            Self::Portrait { variant } => {
                map.serialize_entry("variant", variant)?;
            }
            Self::Shake { amp, ms } => {
                map.serialize_entry("amp", amp)?;
                map.serialize_entry("ms", ms)?;
            }
            Self::Vts { action } => {
                map.serialize_entry("action", action)?;
            }
            Self::ChatMessage {
                platform,
                author,
                text,
            } => {
                map.serialize_entry("platform", platform)?;
                map.serialize_entry("author", author)?;
                map.serialize_entry("text", text)?;
            }
            Self::Danmaku {
                platform,
                author,
                text,
                guard,
            } => {
                map.serialize_entry("platform", platform)?;
                map.serialize_entry("author", author)?;
                map.serialize_entry("text", text)?;
                map.serialize_entry("guard", guard)?;
            }
            Self::Superchat {
                platform,
                author,
                text,
                price,
            } => {
                map.serialize_entry("platform", platform)?;
                map.serialize_entry("author", author)?;
                map.serialize_entry("text", text)?;
                map.serialize_entry("price", price)?;
            }
            Self::Gift {
                platform,
                author,
                text,
                gift,
                num,
                coin,
                price,
            } => {
                map.serialize_entry("platform", platform)?;
                map.serialize_entry("author", author)?;
                map.serialize_entry("text", text)?;
                map.serialize_entry("gift", gift)?;
                map.serialize_entry("num", num)?;
                map.serialize_entry("coin", coin)?;
                map.serialize_entry("price", price)?;
            }
            Self::MediaUpdate {
                has_track,
                title,
                artist,
                album,
                app_name,
                status,
                playing,
                duration_ms,
                has_cover,
            } => {
                map.serialize_entry("has_track", has_track)?;
                map.serialize_entry("title", title)?;
                map.serialize_entry("artist", artist)?;
                map.serialize_entry("album", album)?;
                map.serialize_entry("app_name", app_name)?;
                map.serialize_entry("status", status)?;
                map.serialize_entry("playing", playing)?;
                map.serialize_entry("duration_ms", duration_ms)?;
                map.serialize_entry("has_cover", has_cover)?;
            }
            Self::LyricLine {
                text,
                secondary,
                is_interlude,
            } => {
                map.serialize_entry("text", text)?;
                map.serialize_entry("secondary", secondary)?;
                map.serialize_entry("is_interlude", is_interlude)?;
            }
            Self::ParamChange { skin } => {
                map.serialize_entry("skin", skin)?;
            }
            Self::Custom { fields, .. } => {
                for (k, v) in fields {
                    if k != "type" {
                        map.serialize_entry(k, v)?;
                    }
                }
            }
        }
        map.end()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum PluginScalar {
    Bool(bool),
    Number(f64),
    String(String),
}

/// Value exported by a plugin into the `state.<key>` / `plugin.<pkg>.<key>` namespace.
#[derive(Debug, Clone, PartialEq)]
pub enum PluginBindingValue {
    Bool(bool),
    Number(f64),
    String(String),
    List(Vec<BTreeMap<String, PluginScalar>>),
}

impl Serialize for PluginBindingValue {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Bool(b) => serializer.serialize_bool(*b),
            Self::Number(n) => serializer.serialize_f64(*n),
            Self::String(s) => serializer.serialize_str(s),
            Self::List(items) => items.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for PluginBindingValue {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = serde_json::Value::deserialize(deserializer)?;
        Self::from_json(value).map_err(serde::de::Error::custom)
    }
}

impl PluginBindingValue {
    pub fn from_json(value: serde_json::Value) -> Result<Self, String> {
        match value {
            serde_json::Value::Bool(b) => Ok(Self::Bool(b)),
            serde_json::Value::Number(n) => {
                let f = n
                    .as_f64()
                    .filter(|v| v.is_finite())
                    .ok_or_else(|| "non-finite plugin binding number".to_owned())?;
                Ok(Self::Number(f))
            }
            serde_json::Value::String(s) => Ok(Self::String(s)),
            serde_json::Value::Array(arr) => {
                let mut rows = Vec::with_capacity(arr.len());
                for item in arr {
                    let obj = item
                        .as_object()
                        .ok_or_else(|| "plugin binding list items must be objects".to_owned())?;
                    let mut row = BTreeMap::new();
                    for (k, v) in obj {
                        let scalar = serde_json::from_value::<PluginScalar>(v.clone())
                            .map_err(|e| e.to_string())?;
                        row.insert(k.clone(), scalar);
                    }
                    rows.push(row);
                }
                Ok(Self::List(rows))
            }
            _ => {
                Err("plugin binding value must be bool, number, string, or list of objects".into())
            }
        }
    }
}

/// A line a script wrote with `nana.log` or `console.*`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PluginLog {
    /// 0 debug, 1 info, 2 warn, 3 error.
    pub level: u8,
    pub message: String,
}

pub fn validate_logs(logs: &[PluginLog]) -> Result<(), String> {
    if logs.len() > MAX_LOG_LINES {
        return Err(format!("at most {MAX_LOG_LINES} log lines per update"));
    }
    if logs
        .iter()
        .any(|l| l.level > 3 || l.message.len() > MAX_LOG_BYTES)
    {
        return Err("invalid log line".into());
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PluginCommand {
    pub id: String,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum DrawCommand {
    Clear {
        color: [u8; 4],
    },
    Rect {
        rect: [f32; 4],
        color: [u8; 4],
    },
    RoundRect {
        rect: [f32; 4],
        radius: f32,
        color: [u8; 4],
    },
    Circle {
        center: [f32; 2],
        radius: f32,
        color: [u8; 4],
    },
    Line {
        from: [f32; 2],
        to: [f32; 2],
        width: f32,
        color: [u8; 4],
    },
    Polyline {
        points: Vec<[f32; 2]>,
        color: [u8; 4],
        closed: bool,
        width: f32,
    },
    Text {
        pos: [f32; 2],
        text: String,
        color: [u8; 4],
        size: f32,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CanvasBuffer {
    pub id: String,
    pub width: f32,
    pub height: f32,
    pub commands: Vec<DrawCommand>,
}

/// Script runtime update produced by a single dispatch.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PluginUpdate {
    /// Microtask-coalesced incremental `state` diff (`Some` = set, `None` = delete).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub state_diff: BTreeMap<String, Option<PluginBindingValue>>,
    /// Packed-binary decoded canvas draw buffers updated in this dispatch.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub canvases: Vec<CanvasBuffer>,
    /// Declared commands when registered or updated.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commands: Option<Vec<PluginCommand>>,
    /// Active subscribed event bitmask for pre-queue filtering.
    pub subscribed_events: EventMask,
}

fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

fn valid_state_key(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value.split('.').all(|seg| {
            !seg.is_empty()
                && seg.len() <= 48
                && seg
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        })
}

fn finite_coord(value: f32) -> bool {
    value.is_finite() && value.abs() <= 8192.0
}

fn unpack_rgba(packed: u32) -> [u8; 4] {
    packed.to_le_bytes()
}

pub(crate) fn validate_commands(commands: &[PluginCommand]) -> Result<(), String> {
    if commands.len() > 64 {
        return Err("too many commands".into());
    }
    let mut seen = BTreeSet::new();
    for command in commands {
        if !valid_id(&command.id) || command.label.len() > 256 || !seen.insert(&command.id) {
            return Err("invalid command".into());
        }
    }
    Ok(())
}

pub(crate) fn validate_binding_entry(
    key: &str,
    value: Option<&PluginBindingValue>,
    bindings_bytes: &mut usize,
) -> Result<(), String> {
    if !valid_state_key(key) {
        return Err(format!("invalid plugin state key `{key}`"));
    }
    *bindings_bytes += key.len();
    if let Some(val) = value {
        match val {
            PluginBindingValue::Bool(_) => *bindings_bytes += 5,
            PluginBindingValue::Number(n) => {
                if !n.is_finite() {
                    return Err("non-finite plugin binding number".into());
                }
                *bindings_bytes += 8;
            }
            PluginBindingValue::String(s) => {
                if s.len() > MAX_PLUGIN_BINDING_TEXT_BYTES {
                    return Err("plugin binding string exceeds budget".into());
                }
                *bindings_bytes += s.len();
            }
            PluginBindingValue::List(items) => {
                if items.len() > MAX_PLUGIN_BINDING_LIST_ITEMS {
                    return Err("plugin binding list exceeds item limit".into());
                }
                for item in items {
                    if item.len() > MAX_PLUGIN_BINDING_ITEM_FIELDS {
                        return Err("plugin binding list item exceeds field limit".into());
                    }
                    for (field, scalar) in item {
                        if !valid_state_key(field) {
                            return Err("invalid plugin binding list item key".into());
                        }
                        *bindings_bytes += field.len();
                        match scalar {
                            PluginScalar::Bool(_) => *bindings_bytes += 5,
                            PluginScalar::Number(n) => {
                                if !n.is_finite() {
                                    return Err("non-finite plugin binding list number".into());
                                }
                                *bindings_bytes += 8;
                            }
                            PluginScalar::String(s) => {
                                if s.len() > MAX_PLUGIN_BINDING_TEXT_BYTES {
                                    return Err("plugin binding string exceeds budget".into());
                                }
                                *bindings_bytes += s.len();
                            }
                        }
                    }
                }
            }
        }
    }
    if *bindings_bytes > MAX_PLUGIN_BINDINGS_BYTES {
        return Err("plugin bindings exceed budget".into());
    }
    Ok(())
}

struct Cursor<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, pos: 0 }
    }

    fn read_u32(&mut self) -> Result<u32, String> {
        let slice = self
            .bytes
            .get(self.pos..self.pos + 4)
            .ok_or_else(|| "truncated canvas binary buffer".to_owned())?;
        self.pos += 4;
        Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
    }

    fn read_f32(&mut self) -> Result<f32, String> {
        Ok(f32::from_bits(self.read_u32()?))
    }

    fn read_padded_utf8(&mut self, byte_len: usize, max_len: usize) -> Result<String, String> {
        if byte_len > max_len {
            return Err("canvas string exceeds budget".into());
        }
        let padded = (byte_len + 3) & !3;
        let slice = self
            .bytes
            .get(self.pos..self.pos + padded)
            .ok_or_else(|| "truncated canvas string".to_owned())?;
        self.pos += padded;
        std::str::from_utf8(&slice[..byte_len])
            .map(str::to_owned)
            .map_err(|_| "invalid UTF-8 in canvas buffer".to_owned())
    }
}

/// Decode and validate packed binary `f32`/`u32` canvas draw buffers read in a single `memory.read`.
pub fn decode_canvas_buffers(bytes: &[u8]) -> Result<Vec<CanvasBuffer>, String> {
    if bytes.is_empty() {
        return Ok(Vec::new());
    }
    if bytes.len() > MAX_MESSAGE_BYTES {
        return Err("canvas binary buffer exceeds budget".into());
    }
    let mut cur = Cursor::new(bytes);
    let magic = cur.read_u32()?;
    if magic != CANVAS_MAGIC {
        return Err("invalid canvas binary magic".into());
    }
    let canvas_count = cur.read_u32()? as usize;
    if canvas_count > 16 {
        return Err("too many canvases in single update".into());
    }
    let mut buffers = Vec::with_capacity(canvas_count);
    let mut total_commands = 0usize;
    let mut geometry_words = 0usize;

    for _ in 0..canvas_count {
        let id_len = cur.read_u32()? as usize;
        let id = cur.read_padded_utf8(id_len, 64)?;
        if !valid_id(&id) {
            return Err("invalid canvas ID".into());
        }
        let width = cur.read_f32()?;
        let height = cur.read_f32()?;
        if !finite_coord(width) || !finite_coord(height) || width < 0.0 || height < 0.0 {
            return Err("invalid canvas dimensions".into());
        }
        let cmd_count = cur.read_u32()? as usize;
        total_commands += cmd_count;
        if total_commands > MAX_DRAW_COMMANDS {
            return Err("too many drawing commands".into());
        }
        let mut commands = Vec::with_capacity(cmd_count);
        for _ in 0..cmd_count {
            let opcode = cur.read_u32()?;
            let cmd = match opcode {
                OP_CLEAR => {
                    geometry_words += 1;
                    let color = unpack_rgba(cur.read_u32()?);
                    DrawCommand::Clear { color }
                }
                OP_RECT => {
                    geometry_words += 4;
                    let x = cur.read_f32()?;
                    let y = cur.read_f32()?;
                    let w = cur.read_f32()?;
                    let h = cur.read_f32()?;
                    let color = unpack_rgba(cur.read_u32()?);
                    if ![x, y, w, h].into_iter().all(finite_coord) || w < 0.0 || h < 0.0 {
                        return Err("invalid rect draw command".into());
                    }
                    DrawCommand::Rect {
                        rect: [x, y, w, h],
                        color,
                    }
                }
                OP_ROUND_RECT => {
                    geometry_words += 5;
                    let x = cur.read_f32()?;
                    let y = cur.read_f32()?;
                    let w = cur.read_f32()?;
                    let h = cur.read_f32()?;
                    let radius = cur.read_f32()?;
                    let color = unpack_rgba(cur.read_u32()?);
                    if ![x, y, w, h, radius].into_iter().all(finite_coord)
                        || w < 0.0
                        || h < 0.0
                        || radius < 0.0
                    {
                        return Err("invalid round_rect draw command".into());
                    }
                    DrawCommand::RoundRect {
                        rect: [x, y, w, h],
                        radius,
                        color,
                    }
                }
                OP_CIRCLE => {
                    geometry_words += 3;
                    let cx = cur.read_f32()?;
                    let cy = cur.read_f32()?;
                    let radius = cur.read_f32()?;
                    let color = unpack_rgba(cur.read_u32()?);
                    if ![cx, cy, radius].into_iter().all(finite_coord) || radius < 0.0 {
                        return Err("invalid circle draw command".into());
                    }
                    DrawCommand::Circle {
                        center: [cx, cy],
                        radius,
                        color,
                    }
                }
                OP_LINE => {
                    geometry_words += 4;
                    let x1 = cur.read_f32()?;
                    let y1 = cur.read_f32()?;
                    let x2 = cur.read_f32()?;
                    let y2 = cur.read_f32()?;
                    let width = cur.read_f32()?;
                    let color = unpack_rgba(cur.read_u32()?);
                    if ![x1, y1, x2, y2, width].into_iter().all(finite_coord) || width < 0.0 {
                        return Err("invalid line draw command".into());
                    }
                    DrawCommand::Line {
                        from: [x1, y1],
                        to: [x2, y2],
                        width,
                        color,
                    }
                }
                OP_POLYLINE => {
                    let pt_count = cur.read_u32()? as usize;
                    if pt_count > 256 {
                        return Err("polyline exceeds 256 points".into());
                    }
                    geometry_words += pt_count.max(1);
                    let closed = cur.read_u32()? != 0;
                    let width = cur.read_f32()?;
                    let color = unpack_rgba(cur.read_u32()?);
                    if !finite_coord(width) || width < 0.0 {
                        return Err("invalid polyline width".into());
                    }
                    let mut points = Vec::with_capacity(pt_count);
                    for _ in 0..pt_count {
                        let px = cur.read_f32()?;
                        let py = cur.read_f32()?;
                        if !finite_coord(px) || !finite_coord(py) {
                            return Err("invalid polyline point".into());
                        }
                        points.push([px, py]);
                    }
                    DrawCommand::Polyline {
                        points,
                        color,
                        closed,
                        width,
                    }
                }
                OP_TEXT => {
                    geometry_words += 2;
                    let x = cur.read_f32()?;
                    let y = cur.read_f32()?;
                    let size = cur.read_f32()?;
                    let color = unpack_rgba(cur.read_u32()?);
                    let text_len = cur.read_u32()? as usize;
                    let text = cur.read_padded_utf8(text_len, MAX_PLUGIN_BINDING_TEXT_BYTES)?;
                    if ![x, y, size].into_iter().all(finite_coord) || size <= 0.0 {
                        return Err("invalid text draw command".into());
                    }
                    DrawCommand::Text {
                        pos: [x, y],
                        text,
                        color,
                        size,
                    }
                }
                other => return Err(format!("unknown canvas opcode {other}")),
            };
            if geometry_words > 16384 {
                return Err("plugin geometry budget exceeded".into());
            }
            commands.push(cmd);
        }
        buffers.push(CanvasBuffer {
            id,
            width,
            height,
            commands,
        });
    }
    if cur.pos != bytes.len() {
        return Err("trailing bytes in canvas binary buffer".into());
    }
    Ok(buffers)
}

impl PluginUpdate {
    pub fn validate(&self) -> Result<(), String> {
        if let Some(commands) = &self.commands {
            validate_commands(commands)?;
        }

        if self.state_diff.len() > MAX_PLUGIN_BINDINGS {
            return Err("too many plugin state diff entries".into());
        }
        let mut bindings_bytes = 0usize;
        for (key, value) in &self.state_diff {
            validate_binding_entry(key, value.as_ref(), &mut bindings_bytes)?;
        }

        let mut total_draws = 0usize;
        let mut geometry_words = 0usize;
        for canvas in &self.canvases {
            if !valid_id(&canvas.id)
                || !finite_coord(canvas.width)
                || !finite_coord(canvas.height)
                || canvas.width < 0.0
                || canvas.height < 0.0
            {
                return Err("invalid canvas metadata".into());
            }
            total_draws += canvas.commands.len();
            if total_draws > MAX_DRAW_COMMANDS {
                return Err("too many drawing commands".into());
            }
            for cmd in &canvas.commands {
                match cmd {
                    DrawCommand::Clear { .. } => geometry_words += 1,
                    DrawCommand::Rect { rect, .. } => {
                        geometry_words += 4;
                        if !rect.iter().copied().all(finite_coord) || rect[2] < 0.0 || rect[3] < 0.0
                        {
                            return Err("invalid rectangle".into());
                        }
                    }
                    DrawCommand::RoundRect { rect, radius, .. } => {
                        geometry_words += 5;
                        if !rect.iter().copied().all(finite_coord)
                            || rect[2] < 0.0
                            || rect[3] < 0.0
                            || !finite_coord(*radius)
                            || *radius < 0.0
                        {
                            return Err("invalid rounded rectangle".into());
                        }
                    }
                    DrawCommand::Circle { center, radius, .. } => {
                        geometry_words += 3;
                        if !center.iter().copied().all(finite_coord)
                            || !finite_coord(*radius)
                            || *radius < 0.0
                        {
                            return Err("invalid circle".into());
                        }
                    }
                    DrawCommand::Line {
                        from, to, width, ..
                    } => {
                        geometry_words += 4;
                        if !from.iter().copied().all(finite_coord)
                            || !to.iter().copied().all(finite_coord)
                            || !finite_coord(*width)
                            || *width < 0.0
                        {
                            return Err("invalid line".into());
                        }
                    }
                    DrawCommand::Polyline { points, width, .. } => {
                        geometry_words += points.len().max(1);
                        if points.len() > 256
                            || !points.iter().flatten().copied().all(finite_coord)
                            || !finite_coord(*width)
                            || *width < 0.0
                        {
                            return Err("invalid polyline".into());
                        }
                    }
                    DrawCommand::Text {
                        pos, text, size, ..
                    } => {
                        geometry_words += 2;
                        if !pos.iter().copied().all(finite_coord)
                            || !finite_coord(*size)
                            || *size <= 0.0
                            || text.len() > MAX_PLUGIN_BINDING_TEXT_BYTES
                        {
                            return Err("invalid text draw command".into());
                        }
                    }
                }
            }
        }
        if geometry_words > 16384 {
            return Err("plugin geometry budget exceeded".into());
        }
        Ok(())
    }
}

/// Outcome of delivering an event or lifecycle step to a plugin on the scheduler thread.
#[derive(Debug, Clone, PartialEq)]
pub enum ScriptResponse {
    Ready {
        subscribed_events: EventMask,
    },
    Update {
        update: PluginUpdate,
        logs: Vec<PluginLog>,
        dropped_logs: u32,
    },
    Error {
        message: String,
        circuit_open: bool,
    },
    CircuitBroken {
        failures: u32,
        reason: String,
    },
}

/// Reason an event could not be enqueued onto the plugin scheduler.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventError {
    Busy,
    Stopped,
    CircuitOpen,
    TooLarge,
}

impl std::fmt::Display for EventError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Busy => "plugin dropped events because it fell behind",
            Self::Stopped => "plugin is not running",
            Self::CircuitOpen => "plugin stopped after repeated faults",
            Self::TooLarge => "plugin event exceeded size budget",
        })
    }
}
