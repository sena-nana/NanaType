//! Runtime data state and type-safe binding/condition evaluation for
//! universal declarative templates.

use std::collections::BTreeMap;
use std::sync::Arc;

use nanatype_core::{DisplayView, HistoryRow};
use nanatype_lyrics::PlaybackState;
use nanatype_model::{Document, ParamValue, Rgba8};
use nanatype_plugins::{PluginBindingValue, PluginScalar, PluginUpdate};
use nanatype_theme::{
    BindingPath, Condition, ConditionLiteral, ShaderTexture, TextPart, TextTemplate,
    ValueFormatter,
};

use super::interact::{SongRequest, VoteScene};
use super::live::{ChatSceneItem, ChatSceneState, ClockSceneState, KeywordCount};
use super::stream::{StreamState, TodoScene};

/// A context value read only when a binding asks for it, so a node tracks
/// the signals it actually uses (the clock ticks every second).
pub struct LazyScene<'a, T> {
    cell: std::cell::OnceCell<T>,
    load: &'a dyn Fn() -> T,
}

impl<'a, T> LazyScene<'a, T> {
    pub fn new(load: &'a dyn Fn() -> T) -> Self {
        Self {
            cell: std::cell::OnceCell::new(),
            load,
        }
    }

    pub fn ready(value: T) -> Self {
        fn never<T>() -> T {
            unreachable!("LazyScene::ready is pre-filled")
        }
        let cell = std::cell::OnceCell::new();
        let _ = cell.set(value);
        Self {
            cell,
            load: &never::<T>,
        }
    }

    pub fn get(&self) -> &T {
        self.cell.get_or_init(|| (self.load)())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct MediaSceneState {
    pub has_track: bool,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub app_name: String,
    pub status: PlaybackState,
    pub playing: bool,
    pub paused: bool,
    pub position_ms: u64,
    pub duration_ms: u64,
    pub progress: f32,
    pub has_cover: bool,
    pub cover_url: Option<String>,
    pub cover_hash: Option<String>,
    pub cover_accent: Option<Rgba8>,
    pub cover_texture: Option<Arc<ShaderTexture>>,
    pub track_changed_ms: u64,
}

impl Default for MediaSceneState {
    fn default() -> Self {
        Self {
            has_track: false,
            title: String::new(),
            artist: String::new(),
            album: String::new(),
            app_name: String::new(),
            status: PlaybackState::Stopped,
            playing: false,
            paused: false,
            position_ms: 0,
            duration_ms: 0,
            progress: 0.0,
            has_cover: false,
            cover_url: None,
            cover_hash: None,
            cover_accent: None,
            cover_texture: None,
            track_changed_ms: 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LyricLineItem {
    pub text: String,
    pub secondary: String,
    pub active: bool,
    pub past: bool,
    pub index: usize,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct LyricsSceneState {
    pub has_lyrics: bool,
    pub has_synced: bool,
    pub has_secondary: bool,
    pub is_interlude: bool,
    pub current: String,
    pub secondary: String,
    pub next: String,
    pub lines: Arc<Vec<LyricLineItem>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PartnerSceneState {
    pub connected: bool,
    pub name: String,
    pub text: String,
    pub doc: Arc<Document>,
    pub speaking: bool,
    pub avatar_url: Option<String>,
    pub portrait_url: Option<String>,
    pub accent: Option<Rgba8>,
    pub typing: bool,
}

impl Default for PartnerSceneState {
    fn default() -> Self {
        Self {
            connected: false,
            name: String::new(),
            text: String::new(),
            doc: Arc::new(Document::new()),
            speaking: false,
            avatar_url: None,
            portrait_url: None,
            accent: None,
            typing: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum BindingValue {
    None,
    Bool(bool),
    Number(f64),
    String(String),
    Color(Rgba8),
    ImageUrl(String),
    RichDoc(Arc<Document>),
}

impl BindingValue {
    pub fn is_truthy(&self) -> bool {
        match self {
            Self::None => false,
            Self::Bool(b) => *b,
            Self::Number(n) => *n != 0.0 && n.is_finite(),
            Self::String(s) | Self::ImageUrl(s) => !s.trim().is_empty(),
            Self::Color(c) => c.a > 0,
            Self::RichDoc(d) => !d.plain_text().trim().is_empty(),
        }
    }

    pub fn as_number(&self) -> Option<f64> {
        match self {
            Self::Number(n) => Some(*n),
            Self::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
            Self::String(s) => s.trim().parse::<f64>().ok(),
            _ => None,
        }
    }

    pub fn as_text(&self) -> String {
        match self {
            Self::None => String::new(),
            Self::Bool(b) => b.to_string(),
            Self::Number(n) => {
                if (n - n.round()).abs() < 1e-6 {
                    format!("{}", n.round() as i64)
                } else {
                    format!("{n:.2}")
                }
            }
            Self::String(s) | Self::ImageUrl(s) => s.clone(),
            Self::Color(c) => c.to_hex(),
            Self::RichDoc(d) => d.plain_text(),
        }
    }
}

pub enum ListItemEval<'a> {
    Lyric(&'a LyricLineItem),
    History(&'a HistoryRow),
    Chat(&'a ChatSceneItem),
    Generic(&'a BTreeMap<String, BindingValue>),
}

pub struct SceneEvalCtx<'a> {
    pub media: &'a MediaSceneState,
    pub lyrics: &'a LyricsSceneState,
    pub display: &'a DisplayView,
    pub history: &'a [HistoryRow],
    pub partner: &'a PartnerSceneState,
    pub overlay_size: [f32; 2],
    pub is_single_line: bool,
    pub is_vertical: bool,
    pub params: &'a BTreeMap<String, ParamValue>,
    pub urls: &'a std::collections::HashMap<String, String>,
    pub plugins: &'a std::collections::HashMap<String, PluginUpdate>,
    pub chat: LazyScene<'a, Arc<ChatSceneState>>,
    pub clock: LazyScene<'a, ClockSceneState>,
    pub item: Option<ListItemEval<'a>>,
}

/// Resolve a `plugin.<pkg>.<field>` binding against active plugin outputs,
/// matching the longest installed package ID prefix (supporting dotted IDs).
pub fn resolve_plugin_binding<'a>(
    path: &str,
    plugins: &'a std::collections::HashMap<String, PluginUpdate>,
) -> Option<&'a PluginBindingValue> {
    let rest = path.strip_prefix("plugin.")?;
    let mut best: Option<(&str, &PluginUpdate, &str)> = None;
    for (pkg_id, update) in plugins {
        if let Some(field) = rest.strip_prefix(pkg_id).and_then(|s| s.strip_prefix('.'))
            && best.is_none_or(|(prev_id, _, _)| pkg_id.len() > prev_id.len())
        {
            best = Some((pkg_id.as_str(), update, field));
        }
    }
    let (_, update, field) = best?;
    update.bindings.get(field)
}

/// Resolve a `plugin.<pkg>.<list>` binding as item maps for `TemplateNode::List`.
pub fn eval_plugin_list(
    path: &str,
    plugins: &std::collections::HashMap<String, PluginUpdate>,
) -> Vec<BTreeMap<String, BindingValue>> {
    match resolve_plugin_binding(path, plugins) {
        Some(PluginBindingValue::List(items)) => items
            .iter()
            .map(|row| {
                row.iter()
                    .map(|(k, v)| {
                        let val = match v {
                            PluginScalar::Bool(b) => BindingValue::Bool(*b),
                            PluginScalar::Number(n) => BindingValue::Number(*n),
                            PluginScalar::String(s) => BindingValue::String(s.clone()),
                        };
                        (k.clone(), val)
                    })
                    .collect()
            })
            .collect(),
        _ => Vec::new(),
    }
}

pub fn format_value(val: &BindingValue, fmt: ValueFormatter) -> String {
    match fmt {
        ValueFormatter::None => val.as_text(),
        ValueFormatter::DurationMmSs => {
            let ms = val.as_number().unwrap_or(0.0).max(0.0).round() as u64;
            let total_secs = ms / 1000;
            let hours = total_secs / 3600;
            let mins = (total_secs % 3600) / 60;
            let secs = total_secs % 60;
            if hours > 0 {
                format!("{hours}:{mins:02}:{secs:02}")
            } else {
                format!("{mins}:{secs:02}")
            }
        }
        ValueFormatter::Percent => {
            let n = val.as_number().unwrap_or(0.0);
            let pct = if (0.0..=1.0).contains(&n) {
                n * 100.0
            } else {
                n
            };
            format!("{}%", pct.round() as i64)
        }
        ValueFormatter::Upper => val.as_text().to_uppercase(),
        ValueFormatter::Lower => val.as_text().to_lowercase(),
        ValueFormatter::Integer => val
            .as_number()
            .map(|n| format!("{}", n.round() as i64))
            .unwrap_or_else(|| val.as_text()),
    }
}

pub fn eval_binding(path: &BindingPath, ctx: &SceneEvalCtx<'_>) -> BindingValue {
    match path.as_str() {
        // dialogue
        "dialogue.document" => BindingValue::RichDoc(ctx.display.doc.clone()),
        "dialogue.text" => BindingValue::String(ctx.display.doc.plain_text()),
        "dialogue.speaker.name" => BindingValue::String(ctx.display.speaker.name.clone()),
        "dialogue.speaker.color" => ctx
            .display
            .speaker
            .color
            .map(BindingValue::Color)
            .unwrap_or(BindingValue::None),
        "dialogue.has_speaker" => {
            BindingValue::Bool(!ctx.display.speaker.name.trim().is_empty())
        }
        "dialogue.portrait" => ctx
            .display
            .speaker
            .avatar
            .as_deref()
            .and_then(|k| ctx.urls.get(k))
            .cloned()
            .map(BindingValue::ImageUrl)
            .unwrap_or(BindingValue::None),
        "dialogue.has_portrait" => BindingValue::Bool(
            ctx.display
                .speaker
                .avatar
                .as_deref()
                .is_some_and(|k| ctx.urls.contains_key(k)),
        ),
        "dialogue.reply.text" => BindingValue::String(
            ctx.display
                .reply
                .as_ref()
                .map(|r| r.text.clone())
                .unwrap_or_default(),
        ),
        "dialogue.reply.author" => BindingValue::String(
            ctx.display
                .reply
                .as_ref()
                .map(|r| r.user.name.clone())
                .unwrap_or_default(),
        ),
        "dialogue.reply.avatar" => ctx
            .display
            .reply
            .as_ref()
            .and_then(|r| r.user.avatar.as_ref())
            .map(|a| a.to_string())
            .and_then(|k| ctx.urls.get(&k).cloned())
            .map(BindingValue::ImageUrl)
            .unwrap_or(BindingValue::None),
        "dialogue.has_reply" => BindingValue::Bool(ctx.display.reply.is_some()),
        "dialogue.waiting" => BindingValue::Bool(ctx.display.continue_indicator),
        "dialogue.visible" => BindingValue::Bool(!ctx.display.empty),
        "dialogue.empty" => BindingValue::Bool(ctx.display.empty),

        // media
        "media.title" => BindingValue::String(ctx.media.title.clone()),
        "media.artist" => BindingValue::String(ctx.media.artist.clone()),
        "media.album" => BindingValue::String(ctx.media.album.clone()),
        "media.app_name" => BindingValue::String(ctx.media.app_name.clone()),
        "media.status" => BindingValue::String(
            match ctx.media.status {
                PlaybackState::Playing => "playing",
                PlaybackState::Paused => "paused",
                PlaybackState::Stopped => "stopped",
            }
            .into(),
        ),
        "media.playing" => BindingValue::Bool(ctx.media.playing),
        "media.paused" => BindingValue::Bool(ctx.media.paused),
        "media.has_track" => BindingValue::Bool(ctx.media.has_track),
        "media.position_ms" => BindingValue::Number(ctx.media.position_ms as f64),
        "media.duration_ms" => BindingValue::Number(ctx.media.duration_ms as f64),
        "media.progress" => BindingValue::Number(f64::from(ctx.media.progress)),
        "media.has_cover" => BindingValue::Bool(ctx.media.has_cover),
        "media.cover" => ctx
            .media
            .cover_url
            .clone()
            .map(BindingValue::ImageUrl)
            .unwrap_or(BindingValue::None),
        "media.cover_accent" => ctx
            .media
            .cover_accent
            .map(BindingValue::Color)
            .unwrap_or(BindingValue::None),

        // lyrics
        "lyrics.current" => BindingValue::String(ctx.lyrics.current.clone()),
        "lyrics.current_doc" => {
            if (ctx.display.empty || ctx.display.doc.plain_text().trim().is_empty())
                && !ctx.lyrics.current.trim().is_empty()
            {
                BindingValue::RichDoc(Arc::new(Document::plain(&ctx.lyrics.current)))
            } else {
                BindingValue::RichDoc(ctx.display.doc.clone())
            }
        }
        "lyrics.secondary" => BindingValue::String(ctx.lyrics.secondary.clone()),
        "lyrics.next" => BindingValue::String(ctx.lyrics.next.clone()),
        "lyrics.has_lyrics" => BindingValue::Bool(ctx.lyrics.has_lyrics),
        "lyrics.has_synced" => BindingValue::Bool(ctx.lyrics.has_synced),
        "lyrics.has_secondary" => BindingValue::Bool(ctx.lyrics.has_secondary),
        "lyrics.is_interlude" => BindingValue::Bool(ctx.lyrics.is_interlude),

        // history
        "history.has_items" => BindingValue::Bool(!ctx.history.is_empty()),
        "history.title" => BindingValue::String("HISTORY".into()),

        // overlay
        "overlay.width" => BindingValue::Number(f64::from(ctx.overlay_size[0])),
        "overlay.height" => BindingValue::Number(f64::from(ctx.overlay_size[1])),
        "overlay.is_portrait" => BindingValue::Bool(
            ctx.overlay_size[0] > 0.0 && ctx.overlay_size[1] > ctx.overlay_size[0],
        ),
        "overlay.is_single_line" => BindingValue::Bool(ctx.is_single_line),
        "overlay.is_vertical" => BindingValue::Bool(ctx.is_vertical),

        // partner
        "partner.connected" => BindingValue::Bool(ctx.partner.connected),
        "partner.name" | "partner.speaker.name" => BindingValue::String(ctx.partner.name.clone()),
        "partner.has_speaker" => BindingValue::Bool(!ctx.partner.name.trim().is_empty()),
        "partner.text" => BindingValue::String(ctx.partner.text.clone()),
        "partner.doc" | "partner.document" => BindingValue::RichDoc(ctx.partner.doc.clone()),
        "partner.speaking" => BindingValue::Bool(ctx.partner.speaking),
        "partner.visible" => BindingValue::Bool(
            ctx.partner.connected && (!ctx.partner.text.trim().is_empty() || ctx.partner.speaking),
        ),
        "partner.avatar" => ctx
            .partner
            .avatar_url
            .clone()
            .map(BindingValue::ImageUrl)
            .unwrap_or(BindingValue::None),
        "partner.portrait" => ctx
            .partner
            .portrait_url
            .clone()
            .map(BindingValue::ImageUrl)
            .unwrap_or(BindingValue::None),
        "partner.accent" | "partner.speaker.color" => ctx
            .partner
            .accent
            .map(BindingValue::Color)
            .unwrap_or(BindingValue::None),
        "partner.typing" | "partner.waiting" => BindingValue::Bool(ctx.partner.typing),
        "partner.seat" => BindingValue::Number(1.0),

        other if other.starts_with("chat.") => eval_chat(other, ctx),
        other if other.starts_with("clock.") => eval_clock(other, ctx.clock.get()),
        other if other.starts_with("stream.") => {
            eval_stream(other, &ctx.chat.get().stream, ctx.clock.get().unix_ms)
        }

        other => {
            if let Some(param_id) = path.param_id() {
                return match ctx.params.get(param_id) {
                    Some(ParamValue::Bool(b)) => BindingValue::Bool(*b),
                    Some(ParamValue::Number(n)) => BindingValue::Number(*n),
                    Some(ParamValue::Text(t)) => BindingValue::String(t.clone()),
                    None => BindingValue::None,
                };
            }
            if let Some(field) = other.strip_prefix("item.") {
                return match &ctx.item {
                    Some(ListItemEval::Lyric(line)) => match field {
                        "text" => BindingValue::String(line.text.clone()),
                        "secondary" => BindingValue::String(line.secondary.clone()),
                        "active" => BindingValue::Bool(line.active),
                        "past" => BindingValue::Bool(line.past),
                        "index" => BindingValue::Number(line.index as f64),
                        _ => BindingValue::None,
                    },
                    Some(ListItemEval::History(row)) => match field {
                        "speaker" => BindingValue::String(row.item.author.clone()),
                        "text" => BindingValue::String(row.doc().plain_text()),
                        "document" => BindingValue::RichDoc(Arc::new(row.doc().clone())),
                        _ => BindingValue::None,
                    },
                    Some(ListItemEval::Chat(it)) => {
                        chat_item_field(it, field, || ctx.clock.get().unix_ms)
                    }
                    Some(ListItemEval::Generic(map)) => {
                        map.get(field).cloned().unwrap_or(BindingValue::None)
                    }
                    None => BindingValue::None,
                };
            }
            if other.starts_with("plugin.")
                && let Some(binding) = resolve_plugin_binding(other, ctx.plugins)
            {
                return match binding {
                    PluginBindingValue::Bool(b) => BindingValue::Bool(*b),
                    PluginBindingValue::Number(n) => BindingValue::Number(*n),
                    PluginBindingValue::String(s) => BindingValue::String(s.clone()),
                    PluginBindingValue::List(items) => BindingValue::Bool(!items.is_empty()),
                };
            }
            BindingValue::None
        }
    }
}

fn eval_chat(path: &str, ctx: &SceneEvalCtx<'_>) -> BindingValue {
    let chat = ctx.chat.get();
    let now = || ctx.clock.get().unix_ms;
    let field = path.strip_prefix("chat.").unwrap_or("");
    let latest = |name: &str| -> Option<(&Option<ChatSceneItem>, &str)> {
        field
            .strip_prefix(name)
            .and_then(|f| f.strip_prefix('.'))
            .map(|f| {
                let slot = match name {
                    "gift" => &chat.last_gift,
                    "member" => &chat.last_member,
                    "latest" => &chat.last_supporter,
                    _ => &chat.last_superchat,
                };
                (slot, f)
            })
    };
    if let Some(f) = field.strip_prefix("vote.") {
        return eval_vote(chat.vote.as_deref(), f, now());
    }
    if let Some(f) = field.strip_prefix("now_song.") {
        return match &chat.now_song {
            Some(s) => song_field(s, f, 0),
            None => match f {
                "has_avatar" => BindingValue::Bool(false),
                _ => BindingValue::None,
            },
        };
    }
    for name in ["gift", "member", "superchat", "latest"] {
        if let Some((slot, f)) = latest(name) {
            return match slot {
                Some(it) => chat_item_field(it, f, now),
                None if f == "fresh" => BindingValue::Bool(false),
                None => BindingValue::None,
            };
        }
    }
    let n = |v: u64| BindingValue::Number(v as f64);
    match field {
        "has_superchats" => BindingValue::Bool(!chat.superchats.is_empty()),
        "has_supporters" => BindingValue::Bool(!chat.supporters.is_empty()),
        "has_messages" => BindingValue::Bool(!chat.messages.is_empty()),
        "has_gift" => BindingValue::Bool(chat.last_gift.is_some()),
        "has_member" => BindingValue::Bool(chat.last_member.is_some()),
        "has_superchat" => BindingValue::Bool(chat.last_superchat.is_some()),
        "has_latest" => BindingValue::Bool(chat.last_supporter.is_some()),
        "has_songs" | "songs" => BindingValue::Bool(!chat.songs.is_empty()),
        "song_count" => n(chat.songs.len() as u64),
        "has_now_song" => BindingValue::Bool(chat.now_song.is_some()),
        "has_keywords" | "keywords" => BindingValue::Bool(!chat.keywords.is_empty()),
        "keyword_total" => n(chat.keywords.iter().map(|k| k.count).sum()),
        "superchat_count" => n(chat.superchat_count),
        "superchat_total" => BindingValue::Number(chat.superchat_total),
        "gift_count" => n(chat.gift_count),
        "gift_total" => BindingValue::Number(chat.gift_total),
        "member_count" => n(chat.member_count),
        "member_total" => BindingValue::Number(chat.member_total),
        "revenue_total" => BindingValue::Number(chat.revenue_total()),
        "message_count" => n(chat.message_count),
        // Lists read as "has any" in conditions.
        "superchats" => BindingValue::Bool(!chat.superchats.is_empty()),
        "supporters" => BindingValue::Bool(!chat.supporters.is_empty()),
        "messages" => BindingValue::Bool(!chat.messages.is_empty()),
        _ => BindingValue::None,
    }
}

/// `item.*` (or `chat.gift.*` …) fields of one chat event.
pub fn chat_item_field(
    it: &ChatSceneItem,
    field: &str,
    now_unix_ms: impl Fn() -> u64,
) -> BindingValue {
    match field {
        "user" | "name" => BindingValue::String(it.user.clone()),
        "avatar" => it
            .avatar
            .clone()
            .map(BindingValue::ImageUrl)
            .unwrap_or(BindingValue::None),
        "has_avatar" => BindingValue::Bool(it.avatar.is_some()),
        "text" => BindingValue::String(it.text.clone()),
        "has_text" => BindingValue::Bool(!it.text.trim().is_empty()),
        "kind" => BindingValue::String(it.kind.as_str().into()),
        "platform" => BindingValue::String(it.platform.into()),
        "amount" => BindingValue::String(it.amount.clone()),
        "gift" => BindingValue::String(it.gift.clone()),
        "num" => BindingValue::Number(f64::from(it.num)),
        "price" => BindingValue::Number(it.price),
        "tier" => BindingValue::Number(f64::from(it.tier)),
        "guard" => BindingValue::Number(f64::from(it.guard)),
        "at_ms" => BindingValue::Number(it.at_ms as f64),
        "remaining_ms" => BindingValue::Number(it.remaining_ms(now_unix_ms()) as f64),
        "remaining" => BindingValue::Number(it.remaining(now_unix_ms())),
        "fresh" => BindingValue::Bool(it.fresh(now_unix_ms())),
        _ => BindingValue::None,
    }
}

fn eval_vote(vote: Option<&VoteScene>, field: &str, now_ms: u64) -> BindingValue {
    let Some(v) = vote else {
        return match field {
            "active" | "open" | "closed" | "has_timer" | "has_leader" | "options" => {
                BindingValue::Bool(false)
            }
            "total" | "remaining_ms" | "option_count" => BindingValue::Number(0.0),
            _ => BindingValue::None,
        };
    };
    match field {
        "active" => BindingValue::Bool(true),
        "open" => BindingValue::Bool(v.open),
        "closed" => BindingValue::Bool(!v.open),
        "has_timer" => BindingValue::Bool(v.open && v.ends_ms.is_some()),
        "has_leader" => BindingValue::Bool(v.leader().is_some()),
        "options" => BindingValue::Bool(true),
        "title" => BindingValue::String(v.title.clone()),
        "leader" => BindingValue::String(
            v.leader()
                .map(|i| v.options[i].clone())
                .unwrap_or_default(),
        ),
        "total" => BindingValue::Number(f64::from(v.total())),
        "option_count" => BindingValue::Number(v.options.len() as f64),
        "remaining_ms" => BindingValue::Number(v.remaining_ms(now_ms) as f64),
        _ => BindingValue::None,
    }
}

/// `item.*` of one vote option (`index` counts from 1, as viewers type it).
pub fn vote_option_row(v: &VoteScene, i: usize) -> BTreeMap<String, BindingValue> {
    let total = v.total();
    let count = v.counts.get(i).copied().unwrap_or(0);
    BTreeMap::from([
        ("index".to_owned(), BindingValue::Number((i + 1) as f64)),
        ("label".to_owned(), BindingValue::String(v.options[i].clone())),
        ("count".to_owned(), BindingValue::Number(f64::from(count))),
        (
            "share".to_owned(),
            BindingValue::Number(if total == 0 {
                0.0
            } else {
                f64::from(count) / f64::from(total)
            }),
        ),
        ("leading".to_owned(), BindingValue::Bool(v.leader() == Some(i))),
    ])
}

/// `item.*` (or `chat.now_song.*`) of one song request; `index` from 1.
pub fn song_field(s: &SongRequest, field: &str, index: usize) -> BindingValue {
    match field {
        "index" => BindingValue::Number(index as f64),
        "song" | "text" => BindingValue::String(s.song.clone()),
        "user" | "name" => BindingValue::String(s.user.clone()),
        "avatar" => s
            .avatar
            .clone()
            .map(BindingValue::ImageUrl)
            .unwrap_or(BindingValue::None),
        "has_avatar" => BindingValue::Bool(s.avatar.is_some()),
        "at_ms" => BindingValue::Number(s.at_ms as f64),
        _ => BindingValue::None,
    }
}

pub fn song_row(s: &SongRequest, index: usize) -> BTreeMap<String, BindingValue> {
    ["index", "song", "user", "avatar", "has_avatar", "at_ms"]
        .into_iter()
        .map(|f| (f.to_owned(), song_field(s, f, index)))
        .collect()
}

/// One counted keyword as a list row: `index`, `word`, `count`, `share`
/// (of all keyword hits) and `leading`.
pub fn keyword_row(all: &[KeywordCount], i: usize) -> BTreeMap<String, BindingValue> {
    let k = &all[i];
    let total: u64 = all.iter().map(|k| k.count).sum();
    let top = all.iter().map(|k| k.count).max().unwrap_or(0);
    let lead = top > 0 && k.count == top && all.iter().filter(|o| o.count == top).count() == 1;
    BTreeMap::from([
        ("index".to_owned(), BindingValue::Number((i + 1) as f64)),
        ("word".to_owned(), BindingValue::String(k.word.clone())),
        ("label".to_owned(), BindingValue::String(k.word.clone())),
        ("count".to_owned(), BindingValue::Number(k.count as f64)),
        (
            "share".to_owned(),
            BindingValue::Number(if total == 0 {
                0.0
            } else {
                k.count as f64 / total as f64
            }),
        ),
        ("leading".to_owned(), BindingValue::Bool(lead)),
    ])
}

/// One to-do as a list row: `index`, `text`, `done`.
pub fn todo_row(t: &TodoScene, i: usize) -> BTreeMap<String, BindingValue> {
    BTreeMap::from([
        ("index".to_owned(), BindingValue::Number((i + 1) as f64)),
        ("text".to_owned(), BindingValue::String(t.text.clone())),
        ("done".to_owned(), BindingValue::Bool(t.done)),
    ])
}

fn eval_stream(path: &str, s: &StreamState, now: u64) -> BindingValue {
    let c = &s.countdown;
    let todo_total = s.todos.len();
    match path.strip_prefix("stream.").unwrap_or("") {
        "counter.label" => BindingValue::String(s.counter_label.clone()),
        "counter.has_label" => BindingValue::Bool(!s.counter_label.trim().is_empty()),
        "counter.value" => BindingValue::Number(s.counter as f64),
        "countdown.label" => BindingValue::String(c.label.clone()),
        "countdown.has_label" => BindingValue::Bool(!c.label.trim().is_empty()),
        "countdown.remaining_ms" => BindingValue::Number(c.remaining_ms(now) as f64),
        "countdown.total_ms" => BindingValue::Number(c.total_ms as f64),
        "countdown.progress" => BindingValue::Number(c.progress(now)),
        "countdown.active" => BindingValue::Bool(c.started),
        "countdown.running" => BindingValue::Bool(c.running(now)),
        "countdown.paused" => {
            BindingValue::Bool(c.started && !c.running(now) && !c.done(now))
        }
        "countdown.done" => BindingValue::Bool(c.done(now)),
        "todos" | "has_todos" => BindingValue::Bool(todo_total > 0),
        "todo_count" => BindingValue::Number(todo_total as f64),
        "todo_done" => BindingValue::Number(s.todo_done() as f64),
        "todo_progress" => BindingValue::Number(if todo_total == 0 {
            0.0
        } else {
            s.todo_done() as f64 / todo_total as f64
        }),
        "caption.text" => BindingValue::String(s.caption.clone()),
        "caption.active" => BindingValue::Bool(!s.caption.is_empty()),
        "caption.partial" => BindingValue::Bool(s.caption_partial),
        "obs.connected" => BindingValue::Bool(s.obs_connected),
        "obs.scene" => BindingValue::String(s.obs_scene.clone()),
        _ => BindingValue::None,
    }
}

fn eval_clock(path: &str, clock: &ClockSceneState) -> BindingValue {
    let t = clock.local();
    match path {
        "clock.time" => BindingValue::String(format!("{:02}:{:02}", t.hour, t.minute)),
        "clock.time_seconds" => {
            BindingValue::String(format!("{:02}:{:02}:{:02}", t.hour, t.minute, t.second))
        }
        "clock.date" => BindingValue::String(format!("{:04}-{:02}-{:02}", t.year, t.month, t.day)),
        "clock.hour" => BindingValue::Number(f64::from(t.hour)),
        "clock.minute" => BindingValue::Number(f64::from(t.minute)),
        "clock.second" => BindingValue::Number(f64::from(t.second)),
        "clock.weekday" => BindingValue::Number(f64::from(t.weekday)),
        "clock.unix_ms" => BindingValue::Number(clock.unix_ms as f64),
        "clock.session_ms" => BindingValue::Number(clock.session_ms as f64),
        _ => BindingValue::None,
    }
}

pub fn eval_condition(cond: &Condition, ctx: &SceneEvalCtx<'_>) -> bool {
    match cond {
        Condition::All(list) => list.iter().all(|c| eval_condition(c, ctx)),
        Condition::Any(list) => list.iter().any(|c| eval_condition(c, ctx)),
        Condition::Not(inner) => !eval_condition(inner, ctx),
        Condition::Truthy(path) => eval_binding(path, ctx).is_truthy(),
        Condition::Eq(path, lit) => compare_literal(&eval_binding(path, ctx), lit),
        Condition::Ne(path, lit) => !compare_literal(&eval_binding(path, ctx), lit),
    }
}

fn compare_literal(val: &BindingValue, lit: &ConditionLiteral) -> bool {
    match lit {
        ConditionLiteral::Bool(b) => match val {
            BindingValue::Bool(vb) => *vb == *b,
            _ => val.is_truthy() == *b,
        },
        ConditionLiteral::Number(n) => val
            .as_number()
            .is_some_and(|vn| (vn - *n).abs() < 1e-6),
        ConditionLiteral::String(s) => val.as_text() == *s,
    }
}

pub fn eval_text_template(tmpl: &TextTemplate, ctx: &SceneEvalCtx<'_>) -> String {
    let Ok(parts) = tmpl.parse_parts() else {
        return tmpl.0.clone();
    };
    let mut out = String::new();
    for part in parts {
        match part {
            TextPart::Literal(lit) => out.push_str(&lit),
            TextPart::Binding { path, formatter } => {
                let val = eval_binding(&path, ctx);
                out.push_str(&format_value(&val, formatter));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use nanatype_model::{Entrance, EntranceKind};
    use std::collections::HashMap;

    #[test]
    fn binding_interpolation_formatters_and_conditions_evaluate_accurately() {
        let media = MediaSceneState {
            has_track: true,
            title: "Midnight City".into(),
            artist: "M83".into(),
            album: "Hurry Up".into(),
            app_name: "Spotify".into(),
            status: PlaybackState::Playing,
            playing: true,
            paused: false,
            position_ms: 84_000,
            duration_ms: 200_000,
            progress: 0.42,
            has_cover: true,
            cover_url: Some("file:///cover.jpg".into()),
            ..Default::default()
        };
        let lyrics = LyricsSceneState {
            has_lyrics: true,
            has_synced: true,
            has_secondary: true,
            is_interlude: false,
            current: "Waiting in a car".into(),
            secondary: "在车里等待".into(),
            next: "Waiting for a ride".into(),
            lines: Arc::new(vec![LyricLineItem {
                text: "Waiting in a car".into(),
                secondary: "在车里等待".into(),
                active: true,
                past: false,
                index: 0,
            }]),
        };
        let display = DisplayView::empty(Entrance {
            kind: EntranceKind::None,
            ms: 0,
        });
        let params = BTreeMap::from([
            ("show_cover".into(), ParamValue::Bool(true)),
            ("mode".into(), ParamValue::Text("dual".into())),
        ]);
        let urls = HashMap::new();
        let plugins = HashMap::from([(
            "example.music".to_owned(),
            PluginUpdate {
                bindings: BTreeMap::from([
                    ("bpm".to_owned(), PluginBindingValue::Number(124.0)),
                    ("tag".to_owned(), PluginBindingValue::String("FLAC".into())),
                    (
                        "items".to_owned(),
                        PluginBindingValue::List(vec![BTreeMap::from([(
                            "label".to_owned(),
                            PluginScalar::String("Ch1".into()),
                        )])]),
                    ),
                ]),
                ..Default::default()
            },
        )]);
        let partner = PartnerSceneState {
            connected: true,
            name: "Aria".into(),
            text: "Hello!".into(),
            doc: Arc::new(Document::plain("Hello rich")),
            speaking: true,
            avatar_url: Some("file:///aria.png".into()),
            portrait_url: Some("file:///aria_p.png".into()),
            accent: Some(Rgba8::rgb(120, 200, 255)),
            typing: false,
        };
        let ctx = SceneEvalCtx {
            media: &media,
            lyrics: &lyrics,
            display: &display,
            history: &[],
            partner: &partner,
            overlay_size: [460.0, 128.0],
            is_single_line: false,
            is_vertical: false,
            params: &params,
            urls: &urls,
            plugins: &plugins,
            chat: LazyScene::ready(Arc::new(ChatSceneState::default())),
            clock: LazyScene::ready(ClockSceneState::default()),
            item: None,
        };

        assert_eq!(
            eval_text_template(
                &TextTemplate::from("{media.position_ms|mm:ss} / {media.duration_ms|mm:ss}"),
                &ctx
            ),
            "1:24 / 3:20"
        );
        assert_eq!(
            eval_text_template(
                &TextTemplate::from("{media.progress|percent} {media.title|upper} {plugin.example.music.bpm} {plugin.example.music.tag}"),
                &ctx
            ),
            "42% MIDNIGHT CITY 124 FLAC"
        );
        let list_rows = eval_plugin_list("plugin.example.music.items", &plugins);
        assert_eq!(list_rows.len(), 1);
        assert_eq!(
            list_rows[0].get("label"),
            Some(&BindingValue::String("Ch1".into()))
        );
        assert!(eval_condition(
            &Condition::All(vec![
                Condition::parse_shorthand("media.has_cover").unwrap(),
                Condition::parse_shorthand("!media.paused").unwrap(),
                Condition::parse_shorthand("media.status == playing").unwrap(),
                Condition::parse_shorthand("param.mode != scroll").unwrap(),
                Condition::parse_shorthand("plugin.example.music.items").unwrap(),
                Condition::parse_shorthand("partner.connected").unwrap(),
                Condition::parse_shorthand("partner.speaking").unwrap(),
                Condition::parse_shorthand("!partner.typing").unwrap(),
            ]),
            &ctx
        ));
        assert_eq!(
            eval_text_template(
                &TextTemplate::from("{partner.name}: {partner.text}"),
                &ctx
            ),
            "Aria: Hello!"
        );
        assert_eq!(
            eval_binding(&BindingPath::parse("partner.avatar").unwrap(), &ctx),
            BindingValue::ImageUrl("file:///aria.png".into())
        );
        assert_eq!(
            eval_binding(&BindingPath::parse("partner.accent").unwrap(), &ctx),
            BindingValue::Color(Rgba8::rgb(120, 200, 255))
        );
    }

    #[test]
    fn chat_and_clock_bindings_read_the_live_digest() {
        use crate::ui::scene::live::{ChatItemKind, ChatSceneItem};
        let gift = ChatSceneItem {
            seq: 7,
            id: "g".into(),
            kind: ChatItemKind::Gift,
            platform: "blivechat",
            user: "Mio".into(),
            avatar: None,
            text: String::new(),
            amount: "小花花 ×10".into(),
            gift: "小花花".into(),
            num: 10,
            price: 1.0,
            tier: 0,
            guard: 3,
            at_ms: 1_796_907_905_000,
            expires_ms: None,
        };
        let chat = ChatSceneState {
            superchat_count: 2,
            superchat_total: 130.0,
            gift_total: 1.0,
            last_gift: Some(gift.clone()),
            ..ChatSceneState::default()
        };
        let clock = ClockSceneState {
            unix_ms: 1_796_907_909_000,
            session_ms: 3_725_000,
            offset_secs: 8 * 3600,
        };
        let media = MediaSceneState::default();
        let lyrics = LyricsSceneState::default();
        let display = DisplayView::empty(Entrance {
            kind: EntranceKind::None,
            ms: 0,
        });
        let partner = PartnerSceneState::default();
        let (params, urls, plugins) = (BTreeMap::new(), HashMap::new(), HashMap::new());
        let ctx = |item| SceneEvalCtx {
            media: &media,
            lyrics: &lyrics,
            display: &display,
            history: &[],
            partner: &partner,
            overlay_size: [0.0; 2],
            is_single_line: false,
            is_vertical: false,
            params: &params,
            urls: &urls,
            plugins: &plugins,
            chat: LazyScene::ready(Arc::new(chat.clone())),
            clock: LazyScene::ready(clock),
            item,
        };
        let text = |t: &str, item| eval_text_template(&TextTemplate::from(t), &ctx(item));
        assert_eq!(
            text(
                "{clock.date} {clock.time_seconds} · {clock.session_ms|mm:ss}",
                None
            ),
            "2026-12-10 21:05:09 · 1:02:05"
        );
        assert_eq!(
            text("{chat.superchat_count} SC ¥{chat.revenue_total|int}", None),
            "2 SC ¥131"
        );
        assert_eq!(
            text("{chat.gift.user}: {chat.gift.amount}", None),
            "Mio: 小花花 ×10"
        );
        assert!(eval_condition(
            &Condition::parse_shorthand("chat.gift.fresh").unwrap(),
            &ctx(None)
        ));
        assert!(!eval_condition(
            &Condition::parse_shorthand("chat.member.fresh").unwrap(),
            &ctx(None)
        ));
        assert_eq!(
            text(
                "{item.user} {item.kind} {item.guard}",
                Some(ListItemEval::Chat(&gift))
            ),
            "Mio gift 3"
        );
    }
}
