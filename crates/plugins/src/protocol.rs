use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::collections::{BTreeMap, BTreeSet};

pub const MAX_MESSAGE_BYTES: usize = 256 * 1024;
pub const MAX_SCRIPT_BYTES: usize = 128 * 1024;
pub const MAX_QUEUED_EVENTS: usize = 32;
pub const MAX_NODES: usize = 512;
pub const MAX_DRAW_COMMANDS: usize = 2048;
/// Data requests one dispatch may queue.
pub const MAX_DATA_REQUESTS: usize = 8;
/// Chained request/answer rounds per host event; later requests are dropped.
pub const MAX_DATA_ROUNDS: usize = 4;
/// Serialized bytes of one answered value.
pub const MAX_DATA_RESULT_BYTES: usize = 64 * 1024;
/// Serialized bytes of all answers delivered together.
pub const MAX_DATA_EVENT_BYTES: usize = 120 * 1024;
/// Serialized bytes of one request's query.
pub const MAX_DATA_QUERY_BYTES: usize = 1024;
/// `nana.log` lines one dispatch may carry; later ones are only counted.
pub const MAX_LOG_LINES: usize = 16;
/// Bytes of one `nana.log` message.
pub const MAX_LOG_BYTES: usize = 512;
/// Maximum plugin-exported binding entries per update.
pub const MAX_PLUGIN_BINDINGS: usize = 64;
/// Maximum plugin-registered named scene components per update.
pub const MAX_PLUGIN_COMPONENTS: usize = 16;
/// Maximum bytes of a single plugin binding string value.
pub const MAX_PLUGIN_BINDING_TEXT_BYTES: usize = 2048;
/// Maximum items in a plugin binding list.
pub const MAX_PLUGIN_BINDING_LIST_ITEMS: usize = 64;
/// Maximum fields in a single list item inside a plugin binding list.
pub const MAX_PLUGIN_BINDING_ITEM_FIELDS: usize = 16;
/// Maximum combined serialized bytes across all plugin bindings in an update.
pub const MAX_PLUGIN_BINDINGS_BYTES: usize = 32 * 1024;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum PluginScalar {
    Bool(bool),
    Number(f64),
    String(String),
}

/// Value exported by a plugin into the `plugin.<pkg>.<key>` binding namespace.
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
        match value {
            serde_json::Value::Bool(b) => Ok(Self::Bool(b)),
            serde_json::Value::Number(n) => {
                let f = n
                    .as_f64()
                    .filter(|v| v.is_finite())
                    .ok_or_else(|| serde::de::Error::custom("non-finite plugin binding number"))?;
                Ok(Self::Number(f))
            }
            serde_json::Value::String(s) => Ok(Self::String(s)),
            serde_json::Value::Array(arr) => {
                let mut rows = Vec::with_capacity(arr.len());
                for item in arr {
                    let obj = item.as_object().ok_or_else(|| {
                        serde::de::Error::custom("plugin binding list items must be objects")
                    })?;
                    let mut row = BTreeMap::new();
                    for (k, v) in obj {
                        let scalar = serde_json::from_value::<PluginScalar>(v.clone())
                            .map_err(serde::de::Error::custom)?;
                        row.insert(k.clone(), scalar);
                    }
                    rows.push(row);
                }
                Ok(Self::List(rows))
            }
            // In Lua, an empty table `{}` serializes as `{}` (rawlen == 0).
            serde_json::Value::Object(map) if map.is_empty() => Ok(Self::List(Vec::new())),
            _ => Err(serde::de::Error::custom(
                "plugin binding value must be bool, number, string, or list of objects",
            )),
        }
    }
}

/// Named scene component exported by a plugin for `TemplateNode::Component`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PluginComponent {
    pub name: String,
    pub root: Node,
}

/// A line a script wrote with `nana.log`.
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

/// A script's request for a declared data resource. Tokens are chosen by the
/// script; answers arrive later as a `data` event.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DataRequest {
    pub token: u32,
    pub id: String,
    pub query: serde_json::Value,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DataReply {
    pub token: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}
impl DataReply {
    pub fn error(token: u32, message: impl Into<String>) -> Self {
        Self {
            token,
            value: None,
            error: Some(message.into()),
        }
    }
}

pub fn validate_requests(requests: &[DataRequest]) -> Result<(), String> {
    if requests.len() > MAX_DATA_REQUESTS {
        return Err(format!(
            "at most {MAX_DATA_REQUESTS} data requests per update"
        ));
    }
    let mut tokens = BTreeSet::new();
    for request in requests {
        if !tokens.insert(request.token) {
            return Err("duplicate data request token".into());
        }
        if request.id.is_empty() || request.id.len() > 128 || !request.query.is_object() {
            return Err("data requests need a short ID and a query table".into());
        }
        if serde_json::to_vec(&request.query).map_or(usize::MAX, |b| b.len()) > MAX_DATA_QUERY_BYTES
        {
            return Err("data query exceeds budget".into());
        }
    }
    Ok(())
}

/// Replace answers over the value or combined budget with errors.
pub fn bound_replies(mut replies: Vec<DataReply>) -> Vec<DataReply> {
    let size = |reply: &DataReply| serde_json::to_vec(reply).map_or(usize::MAX, |b| b.len());
    let mut total = 0;
    for reply in &mut replies {
        let mut len = size(reply);
        if len > MAX_DATA_RESULT_BYTES + 256 {
            *reply = DataReply::error(reply.token, "data result exceeds budget");
            len = size(reply);
        }
        total += len;
    }
    // Count the final errors too; replacing a later value makes room for them.
    for reply in replies.iter_mut().rev() {
        if total <= MAX_DATA_EVENT_BYTES {
            break;
        }
        total -= size(reply);
        *reply = DataReply::error(reply.token, "data results exceed the per-event budget");
        total += size(reply);
    }
    replies
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PluginUpdate {
    #[serde(default)]
    pub views: Vec<PluginView>,
    #[serde(default)]
    pub commands: Vec<PluginCommand>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub bindings: BTreeMap<String, PluginBindingValue>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub components: Vec<PluginComponent>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mount {
    Display,
    History,
    Input,
    Panel,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PluginView {
    pub slot: Mount,
    pub root: Node,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PluginCommand {
    pub id: String,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Node {
    Column {
        id: String,
        #[serde(default)]
        children: Vec<Node>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        gap: Option<f32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        surface: Option<String>,
    },
    Row {
        id: String,
        #[serde(default)]
        children: Vec<Node>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        gap: Option<f32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        surface: Option<String>,
    },
    Text {
        id: String,
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        role: Option<String>,
    },
    Button {
        id: String,
        text: String,
        command: String,
    },
    Progress {
        id: String,
        value: f32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        width: Option<f32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        height: Option<f32>,
    },
    Canvas {
        id: String,
        width: f32,
        height: f32,
        #[serde(default)]
        draw: Vec<DrawCommand>,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum DrawCommand {
    Rect {
        rect: [f32; 4],
        color: [u8; 4],
        #[serde(default)]
        radius: f32,
    },
    Path {
        points: Vec<[f32; 2]>,
        color: [u8; 4],
        #[serde(default)]
        closed: bool,
        #[serde(default)]
        width: f32,
    },
}

impl PluginUpdate {
    /// Host painting cost of this update: draw commands, with long paths
    /// weighing more. Used to pace repaints of heavy canvases.
    pub fn paint_cost(&self) -> usize {
        fn cost(node: &Node) -> usize {
            match node {
                Node::Column { children, .. } | Node::Row { children, .. } => {
                    children.iter().map(cost).sum()
                }
                Node::Canvas { draw, .. } => draw
                    .iter()
                    .map(|d| match d {
                        DrawCommand::Rect { .. } => 1,
                        DrawCommand::Path { points, .. } => 1 + points.len() / 16,
                    })
                    .sum(),
                Node::Progress { .. } => 1,
                Node::Text { .. } | Node::Button { .. } => 0,
            }
        }
        self.views.iter().map(|v| cost(&v.root)).sum::<usize>()
            + self
                .components
                .iter()
                .map(|c| cost(&c.root))
                .sum::<usize>()
    }
    pub fn validate(&self) -> Result<(), String> {
        fn id(value: &str) -> bool {
            !value.is_empty()
                && value.len() <= 64
                && value
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        }
        fn dotted_key(value: &str) -> bool {
            !value.is_empty()
                && value.len() <= 64
                && value.split('.').all(|seg| {
                    !seg.is_empty()
                        && seg.len() <= 48
                        && seg.bytes().all(|b| {
                            b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-'
                        })
                })
        }
        fn surface_role(value: &str) -> bool {
            let trimmed = value.trim();
            if matches!(
                trimmed,
                "primary" | "card" | "pill" | "panel" | "track" | "fill" | "transparent"
            ) {
                return true;
            }
            let Some(custom) = trimmed.strip_prefix("custom:") else {
                return false;
            };
            (1..=32).contains(&custom.len())
                && custom
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
        }
        fn text_role(value: &str) -> bool {
            let trimmed = value.trim();
            if matches!(trimmed, "body" | "heading" | "caption" | "meta") {
                return true;
            }
            let Some(custom) = trimmed.strip_prefix("custom:") else {
                return false;
            };
            (1..=32).contains(&custom.len())
                && custom
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
        }
        fn finite(value: f32) -> bool {
            value.is_finite() && value.abs() <= 8192.0
        }
        fn node(
            n: &Node,
            depth: usize,
            count: &mut usize,
            draws: &mut usize,
            payload: &mut (usize, usize),
            ids: &mut BTreeSet<String>,
        ) -> Result<(), String> {
            *count += 1;
            let key = match n {
                Node::Column { id, .. }
                | Node::Row { id, .. }
                | Node::Text { id, .. }
                | Node::Button { id, .. }
                | Node::Progress { id, .. }
                | Node::Canvas { id, .. } => id,
            };
            if depth > 32 || *count > MAX_NODES || !id(key) || !ids.insert(key.clone()) {
                return Err("invalid, duplicate or excessive component IDs".into());
            }
            if let Node::Text { text, .. } | Node::Button { text, .. } = n {
                payload.0 += text.len();
            }
            match n {
                Node::Column {
                    children,
                    gap,
                    surface,
                    ..
                }
                | Node::Row {
                    children,
                    gap,
                    surface,
                    ..
                } => {
                    if let Some(g) = gap
                        && (!g.is_finite() || *g < 0.0 || *g > 128.0)
                    {
                        return Err("invalid container gap".into());
                    }
                    if let Some(s) = surface
                        && !surface_role(s)
                    {
                        return Err("invalid container surface role".into());
                    }
                    for child in children {
                        node(child, depth + 1, count, draws, payload, ids)?;
                    }
                }
                Node::Text { text, role, .. } => {
                    if text.len() > 8192 {
                        return Err("component text exceeds 8 KiB".into());
                    }
                    if let Some(r) = role
                        && !text_role(r)
                    {
                        return Err("invalid text role".into());
                    }
                }
                Node::Button { text, command, .. } => {
                    if text.len() > 8192 {
                        return Err("component text exceeds 8 KiB".into());
                    }
                    if !id(command) {
                        return Err("invalid command ID".into());
                    }
                }
                Node::Progress {
                    value,
                    width,
                    height,
                    ..
                } => {
                    if !value.is_finite() || !(0.0..=1.0).contains(value) {
                        return Err("invalid progress value".into());
                    }
                    if let Some(w) = width
                        && (!w.is_finite() || *w <= 0.0 || *w > 4096.0)
                    {
                        return Err("invalid progress width".into());
                    }
                    if let Some(h) = height
                        && (!h.is_finite() || *h <= 0.0 || *h > 4096.0)
                    {
                        return Err("invalid progress height".into());
                    }
                }
                Node::Canvas {
                    width,
                    height,
                    draw,
                    ..
                } => {
                    if !finite(*width) || !finite(*height) || *width <= 0. || *height <= 0. {
                        return Err("invalid canvas dimensions".into());
                    }
                    *draws += draw.len();
                    if *draws > MAX_DRAW_COMMANDS {
                        return Err("too many drawing commands".into());
                    }
                    for d in draw {
                        payload.1 += match d {
                            DrawCommand::Rect { .. } => 4,
                            DrawCommand::Path { points, .. } => points.len(),
                        };
                        match d {
                            DrawCommand::Rect { rect, radius, .. }
                                if !rect.iter().copied().all(finite)
                                    || rect[2] < 0.
                                    || rect[3] < 0.
                                    || !finite(*radius)
                                    || *radius < 0. =>
                            {
                                return Err("invalid rectangle".into());
                            }
                            DrawCommand::Path { points, width, .. }
                                if points.len() > 256
                                    || !points.iter().flatten().copied().all(finite)
                                    || !finite(*width)
                                    || *width < 0. =>
                            {
                                return Err("invalid path".into());
                            }
                            _ => {}
                        }
                    }
                }
            }
            if payload.0 > 16 * 1024 || payload.1 > 8192 {
                return Err("plugin text/geometry budget exceeded".into());
            }
            Ok(())
        }
        if self.views.len() > 8 || self.commands.len() > 64 {
            return Err("too many views/commands".into());
        }
        if self.components.len() > MAX_PLUGIN_COMPONENTS {
            return Err("too many plugin components".into());
        }
        if self.bindings.len() > MAX_PLUGIN_BINDINGS {
            return Err("too many plugin bindings".into());
        }
        let mut ids = BTreeSet::new();
        let mut count = 0;
        let mut draws = 0;
        let mut payload = (0, 0);
        for view in &self.views {
            node(
                &view.root,
                0,
                &mut count,
                &mut draws,
                &mut payload,
                &mut ids,
            )?;
        }
        let mut component_names = BTreeSet::new();
        for comp in &self.components {
            if !id(&comp.name) || !component_names.insert(&comp.name) {
                return Err("invalid or duplicate plugin component name".into());
            }
            let mut comp_ids = BTreeSet::new();
            node(
                &comp.root,
                0,
                &mut count,
                &mut draws,
                &mut payload,
                &mut comp_ids,
            )?;
        }
        let mut commands = BTreeSet::new();
        for command in &self.commands {
            if !id(&command.id) || command.label.len() > 256 || !commands.insert(&command.id) {
                return Err("invalid command".into());
            }
        }
        let mut bindings_bytes = 0usize;
        for (key, value) in &self.bindings {
            if !dotted_key(key) {
                return Err("invalid plugin binding key".into());
            }
            bindings_bytes += key.len();
            match value {
                PluginBindingValue::Bool(_) => bindings_bytes += 5,
                PluginBindingValue::Number(n) => {
                    if !n.is_finite() {
                        return Err("non-finite plugin binding number".into());
                    }
                    bindings_bytes += 8;
                }
                PluginBindingValue::String(s) => {
                    if s.len() > MAX_PLUGIN_BINDING_TEXT_BYTES {
                        return Err("plugin binding string exceeds budget".into());
                    }
                    bindings_bytes += s.len();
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
                            if !dotted_key(field) {
                                return Err("invalid plugin binding list item key".into());
                            }
                            bindings_bytes += field.len();
                            match scalar {
                                PluginScalar::Bool(_) => bindings_bytes += 5,
                                PluginScalar::Number(n) => {
                                    if !n.is_finite() {
                                        return Err("non-finite plugin binding list number".into());
                                    }
                                    bindings_bytes += 8;
                                }
                                PluginScalar::String(s) => {
                                    if s.len() > MAX_PLUGIN_BINDING_TEXT_BYTES {
                                        return Err("plugin binding string exceeds budget".into());
                                    }
                                    bindings_bytes += s.len();
                                }
                            }
                        }
                    }
                }
            }
            if bindings_bytes > MAX_PLUGIN_BINDINGS_BYTES {
                return Err("plugin bindings exceed budget".into());
            }
        }
        Ok(())
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum WorkerRequest {
    Check {
        source: String,
    },
    Init {
        source: String,
    },
    Event {
        event: serde_json::Value,
    },
    /// Answers to the requests of the previous update.
    Data {
        results: Vec<DataReply>,
    },
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum WorkerResponse {
    Ready,
    Update {
        update: PluginUpdate,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        requests: Vec<DataRequest>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        logs: Vec<PluginLog>,
        #[serde(default, skip_serializing_if = "is_zero")]
        dropped_logs: u32,
    },
    Error {
        message: String,
    },
    /// `nana.log` lines, posted by the supervisor as soon as they arrive:
    /// views are throttled and superseded, logs are not.
    Log {
        lines: Vec<PluginLog>,
        dropped: u32,
    },
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

pub fn read_message<T: serde::de::DeserializeOwned>(
    reader: &mut impl std::io::Read,
) -> std::io::Result<T> {
    let mut length = [0u8; 4];
    reader.read_exact(&mut length)?;
    let length = u32::from_le_bytes(length) as usize;
    if length > MAX_MESSAGE_BYTES {
        return Err(std::io::Error::other("oversized plugin message"));
    }
    let mut bytes = vec![0; length];
    reader.read_exact(&mut bytes)?;
    serde_json::from_slice(&bytes).map_err(std::io::Error::other)
}
pub fn write_message<T: serde::Serialize>(
    writer: &mut impl std::io::Write,
    value: &T,
) -> std::io::Result<()> {
    let bytes = serde_json::to_vec(value).map_err(std::io::Error::other)?;
    if bytes.len() > MAX_MESSAGE_BYTES {
        return Err(std::io::Error::other("oversized plugin response"));
    }
    writer.write_all(&(bytes.len() as u32).to_le_bytes())?;
    writer.write_all(&bytes)?;
    writer.flush()
}
