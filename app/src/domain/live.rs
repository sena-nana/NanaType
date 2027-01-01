//! Live-stream scene data: the wall clock and a running digest of the live
//! chat (Super Chats, paid gifts, memberships, danmaku) for `clock.*` and
//! `chat.*` template bindings.

use std::collections::VecDeque;
use std::sync::Arc;

use nanatype_chat::blive::chat::Guard;

use super::interact::{ChatLine, Interaction, SongRequest, VoteScene};
use super::stream::StreamState;
use crate::chat::{ChatKind, ChatMessage, Platform};

/// How long `chat.gift.fresh` and friends stay true after the event.
pub const ALERT_MS: u64 = 8_000;
/// Most recent paid events kept for `chat.supporters`.
const SUPPORTERS_CAP: usize = 20;
/// Most recent danmaku kept for `chat.messages`.
const MESSAGES_CAP: usize = 20;
/// Super Chats kept while they are still on screen.
const SUPERCHATS_CAP: usize = 64;

/// Wall-clock reading for `clock.*` bindings, refreshed once a second.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ClockSceneState {
    /// Unix milliseconds.
    pub unix_ms: u64,
    /// Milliseconds since the app started.
    pub session_ms: u64,
    /// Local offset east of UTC, in seconds.
    pub offset_secs: i64,
}

/// Broken-down local time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalTime {
    pub year: i64,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
    /// 1 = Monday … 7 = Sunday (ISO 8601).
    pub weekday: u32,
}

impl ClockSceneState {
    pub fn now() -> Self {
        let session_ms = crate::clock::now_ms();
        Self {
            unix_ms: crate::clock::unix_of(session_ms),
            session_ms,
            offset_secs: crate::localtime::offset_seconds(),
        }
    }

    pub fn local(&self) -> LocalTime {
        let secs = (self.unix_ms / 1000) as i64 + self.offset_secs;
        let days = secs.div_euclid(86_400);
        let sod = secs.rem_euclid(86_400);
        let (year, month, day) = civil(days);
        LocalTime {
            year,
            month,
            day,
            hour: (sod / 3600) as u32,
            minute: (sod % 3600 / 60) as u32,
            second: (sod % 60) as u32,
            // 1970-01-01 was a Thursday.
            weekday: ((days + 3).rem_euclid(7) + 1) as u32,
        }
    }
}

/// Days since 1970-01-01 to (year, month, day), proleptic Gregorian.
fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ChatItemKind {
    #[default]
    Message,
    SuperChat,
    Gift,
    Member,
    /// Another platform's paid message, such as Twitch Bits.
    Paid,
}

impl ChatItemKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Message => "message",
            Self::SuperChat => "superchat",
            Self::Gift => "gift",
            Self::Member => "member",
            Self::Paid => "paid",
        }
    }
}

/// One chat event as templates see it (`item.*` inside `chat.*` lists).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ChatSceneItem {
    pub seq: u64,
    /// The platform's message id (Super Chats are taken down by it).
    pub id: String,
    pub kind: ChatItemKind,
    pub platform: &'static str,
    /// The platform room/channel login (empty when the feed has no room).
    pub room: String,
    pub user: String,
    pub avatar: Option<String>,
    pub text: String,
    /// Ready-made label: `¥30`, `小心心 ×10`, `1月`, `100 Bits`.
    pub amount: String,
    pub gift: String,
    pub num: u32,
    /// Yuan; 0 when the platform gave no price.
    pub price: f64,
    /// Bilibili Super Chat colour tier, 1 (¥30) … 6 (¥2000); 0 otherwise.
    pub tier: u8,
    /// 0 none, 1 总督, 2 提督, 3 舰长 (Bilibili's own numbering).
    pub guard: u8,
    /// Local unix milliseconds the event arrived.
    pub at_ms: u64,
    /// Super Chats: when the pin ends.
    pub expires_ms: Option<u64>,
}

impl ChatSceneItem {
    pub fn remaining_ms(&self, now_unix_ms: u64) -> u64 {
        self.expires_ms
            .map(|end| end.saturating_sub(now_unix_ms))
            .unwrap_or(0)
    }

    /// Share of the pin time left, 1 → 0.
    pub fn remaining(&self, now_unix_ms: u64) -> f64 {
        match self.expires_ms {
            Some(end) if end > self.at_ms => {
                self.remaining_ms(now_unix_ms) as f64 / (end - self.at_ms) as f64
            }
            _ => 0.0,
        }
    }

    pub fn fresh(&self, now_unix_ms: u64) -> bool {
        now_unix_ms.saturating_sub(self.at_ms) < ALERT_MS
    }
}

/// Everything `chat.*` bindings read.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ChatSceneState {
    /// Super Chats still pinned, newest first.
    pub superchats: Arc<Vec<ChatSceneItem>>,
    /// Latest paid events (Super Chats, paid gifts, memberships), newest first.
    pub supporters: Arc<Vec<ChatSceneItem>>,
    /// Latest danmaku, newest first.
    pub messages: Arc<Vec<ChatSceneItem>>,
    pub last_gift: Option<ChatSceneItem>,
    pub last_member: Option<ChatSceneItem>,
    pub last_superchat: Option<ChatSceneItem>,
    /// The latest paid event of any kind (for thank-you alerts).
    pub last_supporter: Option<ChatSceneItem>,
    pub superchat_count: u64,
    pub superchat_total: f64,
    pub gift_count: u64,
    pub gift_total: f64,
    pub member_count: u64,
    pub member_total: f64,
    pub message_count: u64,
    /// The running or last vote.
    pub vote: Option<Arc<VoteScene>>,
    /// Waiting song requests, oldest first.
    pub songs: Arc<Vec<SongRequest>>,
    /// The request being played.
    pub now_song: Option<SongRequest>,
    /// How many danmaku held each counted keyword this session.
    pub keywords: Arc<Vec<KeywordCount>>,
    /// The counter, countdown, to-do list, captions and OBS scene.
    pub stream: Arc<StreamState>,
}

/// A keyword counted in danmaku.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct KeywordCount {
    pub word: String,
    pub count: u64,
}

impl ChatSceneState {
    pub fn revenue_total(&self) -> f64 {
        self.superchat_total + self.gift_total + self.member_total
    }
}

/// Bilibili's pin time and colour tier for a Super Chat of `price` yuan.
pub fn superchat_tier(price: u64) -> (u8, u64) {
    match price {
        p if p >= 2000 => (6, 7_200_000),
        p if p >= 1000 => (5, 3_600_000),
        p if p >= 500 => (4, 1_800_000),
        p if p >= 100 => (3, 300_000),
        p if p >= 50 => (2, 120_000),
        _ => (1, 60_000),
    }
}

fn guard_level(guard: Guard) -> u8 {
    match guard {
        Guard::None => 0,
        Guard::Governor => 1,
        Guard::Admiral => 2,
        Guard::Captain => 3,
    }
}

/// `舰长`, or `提督 ×3月` for several months; Bilibili's own words.
fn member_label(guard: Guard, num: u32, unit: &str) -> String {
    let name = match guard {
        Guard::Governor => "总督",
        Guard::Admiral => "提督",
        Guard::Captain => "舰长",
        Guard::None => return format!("{num}{unit}"),
    };
    if num <= 1 {
        name.to_owned()
    } else {
        format!("{name} ×{num}{unit}")
    }
}

fn yuan(price: f64) -> String {
    if (price - price.round()).abs() < 1e-6 {
        format!("¥{}", price.round() as i64)
    } else {
        format!("¥{price:.1}")
    }
}

/// Running digest of the session's live chat. Totals count from app start
/// and do not shrink when the chat buffer drops old messages.
#[derive(Debug, Default)]
pub struct ChatSceneTracker {
    state: ChatSceneState,
    superchats: VecDeque<ChatSceneItem>,
    supporters: VecDeque<ChatSceneItem>,
    messages: VecDeque<ChatSceneItem>,
    interaction: Interaction,
    keywords: Vec<KeywordCount>,
    stream: StreamState,
    /// When the last finished caption leaves, unix milliseconds.
    caption_until: Option<u64>,
    dirty: bool,
}

impl ChatSceneTracker {
    /// Take in one new chat message. `counted` is false for our own echoed
    /// lines, which still show but do not count as viewer danmaku.
    pub fn push(
        &mut self,
        message: &ChatMessage,
        avatar: Option<String>,
        now_unix_ms: u64,
        counted: bool,
    ) {
        let platform = message.platform.source();
        let item =
            |kind, text: String, amount: String, gift: String, num, price, tier| ChatSceneItem {
                seq: message.seq,
                id: message.id.clone(),
                kind,
                platform,
                room: message.room.clone(),
                user: message.user.name.clone(),
                avatar: avatar.clone(),
                text,
                amount,
                gift,
                num,
                price,
                tier,
                guard: guard_level(message.guard),
                at_ms: now_unix_ms,
                expires_ms: None,
            };
        let text = message.doc.plain_text();
        match &message.kind {
            ChatKind::Text => {
                if !counted {
                    return;
                }
                self.state.message_count += 1;
                if !self.keywords.is_empty() {
                    let lower = text.to_lowercase();
                    for k in &mut self.keywords {
                        if lower.contains(&k.word.to_lowercase()) {
                            k.count += 1;
                        }
                    }
                }
                let key = if message.user.uid.is_empty() {
                    &message.user.name
                } else {
                    &message.user.uid
                };
                self.interaction.take(ChatLine {
                    seq: message.seq,
                    user: &message.user.name,
                    user_key: format!("{platform}:{key}"),
                    avatar: avatar.clone(),
                    text: &text,
                    now_ms: now_unix_ms,
                });
                let it = item(
                    ChatItemKind::Message,
                    text,
                    String::new(),
                    String::new(),
                    0,
                    0.0,
                    0,
                );
                push_capped(&mut self.messages, it, MESSAGES_CAP);
            }
            ChatKind::SuperChat { price } => {
                let (tier, pin_ms) = superchat_tier(*price);
                let mut it = item(
                    ChatItemKind::SuperChat,
                    text,
                    yuan(*price as f64),
                    String::new(),
                    1,
                    *price as f64,
                    tier,
                );
                it.expires_ms = Some(now_unix_ms + pin_ms);
                self.state.superchat_count += 1;
                self.state.superchat_total += *price as f64;
                self.state.last_superchat = Some(it.clone());
                push_capped(&mut self.superchats, it.clone(), SUPERCHATS_CAP);
                self.support(it);
            }
            ChatKind::Gift { name, num, coin } => {
                // Free gifts (silver seeds) would drown the paid ones.
                if *coin == 0 {
                    return;
                }
                let price = *coin as f64 / 1000.0;
                let it = item(
                    ChatItemKind::Gift,
                    text,
                    format!("{name} ×{num}"),
                    name.clone(),
                    *num,
                    price,
                    0,
                );
                self.state.gift_count += 1;
                self.state.gift_total += price;
                self.state.last_gift = Some(it.clone());
                self.support(it);
            }
            ChatKind::Member { num, unit, coin } => {
                let price = *coin as f64 / 1000.0;
                let it = item(
                    ChatItemKind::Member,
                    text,
                    member_label(message.guard, *num, unit),
                    String::new(),
                    *num,
                    price,
                    0,
                );
                self.state.member_count += u64::from(*num.max(&1));
                self.state.member_total += price;
                self.state.last_member = Some(it.clone());
                self.support(it);
            }
            ChatKind::Paid { amount, .. } => {
                let it = item(
                    ChatItemKind::Paid,
                    text,
                    amount.clone(),
                    String::new(),
                    1,
                    0.0,
                    0,
                );
                self.support(it);
            }
            ChatKind::Notice { .. } => return,
        }
        self.dirty = true;
    }

    fn support(&mut self, item: ChatSceneItem) {
        self.state.last_supporter = Some(item.clone());
        push_capped(&mut self.supporters, item, SUPPORTERS_CAP);
    }

    /// Start a new session: totals, counts and the latest events go back to
    /// nothing. Super Chats still pinned in the room stay pinned.
    /// Votes and the song queue are left as they are.
    pub fn reset_stats(&mut self) {
        let pinned = std::mem::take(&mut self.superchats);
        let interaction = std::mem::take(&mut self.interaction);
        let mut keywords = std::mem::take(&mut self.keywords);
        for k in &mut keywords {
            k.count = 0;
        }
        let stream = std::mem::take(&mut self.stream);
        let caption_until = self.caption_until;
        *self = Self {
            superchats: pinned,
            interaction,
            keywords,
            stream,
            caption_until,
            dirty: true,
            ..Self::default()
        };
    }

    /// The words to count; a word kept from before keeps its count.
    pub fn set_keywords(&mut self, words: Vec<String>) {
        if self.keywords.iter().map(|k| &k.word).eq(words.iter()) {
            return;
        }
        let old = std::mem::take(&mut self.keywords);
        self.keywords = words
            .into_iter()
            .map(|word| {
                let count = old.iter().find(|k| k.word == word).map_or(0, |k| k.count);
                KeywordCount { word, count }
            })
            .collect();
        self.dirty = true;
    }

    /// Change the counter, countdown, to-do list or OBS scene; `f` says
    /// whether it changed.
    pub fn stream(&mut self, f: impl FnOnce(&mut StreamState) -> bool) -> bool {
        let changed = f(&mut self.stream);
        self.dirty |= changed;
        changed
    }

    pub fn stream_state(&self) -> &StreamState {
        &self.stream
    }

    /// Dictation said `text`; a finished line stays `linger_ms` after it.
    pub fn caption(&mut self, text: &str, partial: bool, now_unix_ms: u64, linger_ms: u64) {
        let text = text.trim();
        if text.is_empty() && partial {
            return;
        }
        self.caption_until = (!partial).then_some(now_unix_ms + linger_ms);
        if self.stream.caption != text || self.stream.caption_partial != partial {
            self.stream.caption = text.to_owned();
            self.stream.caption_partial = partial;
            self.dirty = true;
        }
    }

    /// Something on screen needs a wall-clock tick (`clock_scene` advancing
    /// or a timed widget/alert/Super Chat pin finishing or expiring).
    pub fn needs_tick(&self, now_unix_ms: u64, published_clock_ms: u64) -> bool {
        let alert_live = [
            &self.state.last_supporter,
            &self.state.last_gift,
            &self.state.last_member,
            &self.state.last_superchat,
        ]
        .into_iter()
        .flatten()
        .any(|it| {
            let end = it.at_ms.saturating_add(ALERT_MS);
            end > now_unix_ms || published_clock_ms < end
        });
        let countdown_live = self
            .stream
            .countdown
            .ends_ms
            .is_some_and(|end| end > now_unix_ms || published_clock_ms < end);
        self.vote_timed()
            || countdown_live
            || self.caption_until.is_some()
            || !self.superchats.is_empty()
            || alert_live
    }

    pub fn vote_open(&self) -> bool {
        self.interaction.vote.as_ref().is_some_and(|v| v.open)
    }

    /// A vote is open and closes by itself.
    pub fn vote_timed(&self) -> bool {
        self.interaction
            .vote
            .as_ref()
            .is_some_and(|v| v.open && v.ends_ms.is_some())
    }

    /// Change the vote or the song queue; `f` says whether it changed.
    pub fn interact(&mut self, f: impl FnOnce(&mut Interaction) -> bool) -> bool {
        let changed = f(&mut self.interaction);
        self.dirty |= changed;
        changed
    }

    /// Super Chats the room took down.
    pub fn delete_superchats(&mut self, platform: Platform, ids: &[String]) {
        self.delete_messages(platform, None, Some(ChatItemKind::SuperChat), ids);
    }

    /// Remove messages withdrawn by a moderator or room (`room` and `kind`
    /// narrow the match when supplied). Returns `true` when anything changed.
    pub fn delete_messages(
        &mut self,
        platform: Platform,
        room: Option<&str>,
        kind: Option<ChatItemKind>,
        ids: &[String],
    ) -> bool {
        if ids.is_empty() {
            return false;
        }
        let platform_str = platform.source();
        let has_id = |id: &str| ids.iter().any(|target| target == id);
        let gone = |s: &ChatSceneItem| {
            s.platform == platform_str
                && room.is_none_or(|r| s.room == r)
                && kind.is_none_or(|k| s.kind == k)
                && has_id(&s.id)
        };
        let before = self.messages.len() + self.superchats.len() + self.supporters.len();
        if kind.is_none_or(|k| k == ChatItemKind::Message) {
            self.messages.retain(|s| !gone(s));
        }
        if kind.is_none_or(|k| k == ChatItemKind::SuperChat) {
            self.superchats.retain(|s| !gone(s));
        }
        self.supporters.retain(|s| !gone(s));
        let mut changed =
            self.messages.len() + self.superchats.len() + self.supporters.len() != before;
        for slot in [
            &mut self.state.last_superchat,
            &mut self.state.last_supporter,
            &mut self.state.last_gift,
            &mut self.state.last_member,
        ] {
            if slot.as_ref().is_some_and(gone) {
                *slot = None;
                changed = true;
            }
        }
        if changed {
            self.dirty = true;
        }
        changed
    }

    /// The state to publish, or `None` when nothing changed since the last
    /// call. Expired Super Chats leave here.
    pub fn snapshot(&mut self, now_unix_ms: u64) -> Option<Arc<ChatSceneState>> {
        let before = self.superchats.len();
        self.superchats
            .retain(|s| s.expires_ms.is_none_or(|end| end > now_unix_ms));
        if self.superchats.len() != before {
            self.dirty = true;
        }
        self.dirty |= self.interaction.expire(now_unix_ms);
        if self.caption_until.is_some_and(|end| end <= now_unix_ms) {
            self.caption_until = None;
            self.stream.caption.clear();
            self.dirty = true;
        }
        if !std::mem::take(&mut self.dirty) {
            return None;
        }
        // A list that did not change keeps its `Arc`, so its view is not rebuilt.
        refresh(&mut self.state.superchats, &self.superchats);
        refresh(&mut self.state.supporters, &self.supporters);
        refresh(&mut self.state.messages, &self.messages);
        let it = &self.interaction;
        if self.state.vote.as_deref() != it.vote.as_ref() {
            self.state.vote = it.vote.clone().map(Arc::new);
        }
        if *self.state.songs != it.songs {
            self.state.songs = Arc::new(it.songs.clone());
        }
        self.state.now_song = it.now_song.clone();
        if *self.state.keywords != self.keywords {
            self.state.keywords = Arc::new(self.keywords.clone());
        }
        if *self.state.stream != self.stream {
            self.state.stream = Arc::new(self.stream.clone());
        }
        Some(Arc::new(self.state.clone()))
    }
}

fn refresh(out: &mut Arc<Vec<ChatSceneItem>>, items: &VecDeque<ChatSceneItem>) {
    if out.len() != items.len() || !out.iter().zip(items.iter().rev()).all(|(a, b)| a == b) {
        *out = Arc::new(items.iter().rev().cloned().collect());
    }
}

fn push_capped(list: &mut VecDeque<ChatSceneItem>, item: ChatSceneItem, cap: usize) {
    list.push_back(item);
    while list.len() > cap {
        list.pop_front();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nanatype_model::{ChatUser, Document};

    fn message(seq: u64, kind: ChatKind, text: &str) -> ChatMessage {
        ChatMessage {
            platform: Platform::Blivechat,
            epoch: 0,
            room: String::new(),
            seq,
            id: format!("id{seq}"),
            kind,
            user: ChatUser {
                uid: String::new(),
                name: format!("user{seq}"),
                avatar: None,
            },
            guard: Guard::Captain,
            owner: false,
            admin: false,
            medal_level: 0,
            medal_name: String::new(),
            doc: Document::plain(text),
            at: 0,
        }
    }

    #[test]
    fn superchats_pin_by_tier_expire_and_can_be_taken_down() {
        let mut t = ChatSceneTracker::default();
        t.push(
            &message(1, ChatKind::SuperChat { price: 30 }, "hi"),
            None,
            1_000,
            true,
        );
        t.push(
            &message(2, ChatKind::SuperChat { price: 100 }, "yo"),
            None,
            2_000,
            true,
        );
        let s = t.snapshot(2_000).unwrap();
        assert_eq!(s.superchats.len(), 2);
        // Newest first.
        assert_eq!(s.superchats[0].text, "yo");
        assert_eq!(s.superchats[0].tier, 3);
        assert_eq!(s.superchats[0].amount, "¥100");
        assert_eq!(s.superchat_total, 130.0);
        assert!(
            t.snapshot(2_000).is_none(),
            "unchanged state is not republished"
        );

        // The ¥30 one ends after a minute, the ¥100 one stays five.
        let s = t.snapshot(61_001).unwrap();
        assert_eq!(s.superchats.len(), 1);
        assert!((s.superchats[0].remaining(61_001) - 0.8033).abs() < 1e-3);
        assert_eq!(s.superchat_count, 2, "totals outlive the pin");

        t.delete_superchats(Platform::Blivechat, &["id2".into()]);
        let s = t.snapshot(61_002).unwrap();
        assert!(s.superchats.is_empty());
        assert!(s.last_superchat.is_none());
    }

    #[test]
    fn free_gifts_and_echoes_are_left_out_of_the_totals() {
        let mut t = ChatSceneTracker::default();
        let free = ChatKind::Gift {
            name: "辣条".into(),
            num: 5,
            coin: 0,
        };
        let paid = ChatKind::Gift {
            name: "小花花".into(),
            num: 10,
            coin: 1_000,
        };
        let member = ChatKind::Member {
            num: 1,
            unit: "月".into(),
            coin: 198_000,
        };
        t.push(&message(1, free, ""), None, 0, true);
        t.push(&message(2, paid, ""), None, 0, true);
        t.push(&message(3, member, ""), None, 0, true);
        t.push(&message(4, ChatKind::Text, "own line"), None, 0, false);
        t.push(&message(5, ChatKind::Text, "viewer"), None, 0, true);
        let s = t.snapshot(0).unwrap();
        assert_eq!(s.gift_count, 1);
        assert_eq!(s.gift_total, 1.0);
        assert_eq!(s.member_count, 1);
        assert_eq!(s.revenue_total(), 199.0);
        assert_eq!(s.message_count, 1);
        assert_eq!(s.messages.len(), 1);
        assert_eq!(s.supporters.len(), 2);
        assert_eq!(s.supporters[0].kind, ChatItemKind::Member);
        assert_eq!(s.supporters[0].amount, "舰长");
        assert_eq!(s.last_supporter.as_ref().unwrap().seq, 3);
        assert_eq!(s.last_gift.as_ref().unwrap().amount, "小花花 ×10");
        assert!(s.last_gift.as_ref().unwrap().fresh(ALERT_MS - 1));
        assert!(!s.last_gift.as_ref().unwrap().fresh(ALERT_MS));
    }

    #[test]
    fn reset_zeroes_the_session_but_keeps_pinned_superchats() {
        let mut t = ChatSceneTracker::default();
        let gift = ChatKind::Gift {
            name: "花".into(),
            num: 1,
            coin: 5_000,
        };
        t.push(&message(1, gift, ""), None, 0, true);
        t.push(
            &message(2, ChatKind::SuperChat { price: 50 }, "pin"),
            None,
            0,
            true,
        );
        t.push(&message(3, ChatKind::Text, "hi"), None, 0, true);
        t.snapshot(0);
        t.reset_stats();
        let s = t.snapshot(1).unwrap();
        assert_eq!(s.revenue_total(), 0.0);
        assert_eq!(
            (s.gift_count, s.superchat_count, s.message_count),
            (0, 0, 0)
        );
        assert!(s.last_supporter.is_none() && s.messages.is_empty() && s.supporters.is_empty());
        assert_eq!(s.superchats.len(), 1, "the room still shows it");
    }

    #[test]
    fn clock_breaks_down_local_time() {
        // 2026-12-10 13:05:09 UTC, a Thursday; read at UTC+8.
        let c = ClockSceneState {
            unix_ms: 1_796_907_909_000,
            session_ms: 0,
            offset_secs: 8 * 3600,
        };
        let t = c.local();
        assert_eq!((t.year, t.month, t.day), (2026, 12, 10));
        assert_eq!((t.hour, t.minute, t.second), (21, 5, 9));
        assert_eq!(t.weekday, 4);
    }

    #[test]
    fn keywords_count_danmaku_and_captions_fade() {
        let mut t = ChatSceneTracker::default();
        t.set_keywords(vec!["草".into(), "www".into()]);
        t.push(&message(1, ChatKind::Text, "草草草 WWW"), None, 0, true);
        t.push(&message(2, ChatKind::Text, "草"), None, 0, true);
        t.push(&message(3, ChatKind::Text, "草"), None, 0, false);
        let s = t.snapshot(0).unwrap();
        let counts: Vec<_> = s
            .keywords
            .iter()
            .map(|k| (k.word.as_str(), k.count))
            .collect();
        assert_eq!(counts, [("草", 2), ("www", 1)]);
        t.set_keywords(vec!["www".into()]);
        assert_eq!(t.snapshot(0).unwrap().keywords[0].count, 1);
        t.reset_stats();
        assert_eq!(t.snapshot(0).unwrap().keywords[0].count, 0);

        t.caption("你好", true, 1_000, 5_000);
        assert!(t.snapshot(1_000).unwrap().stream.caption_partial);
        t.caption("你好世界", false, 2_000, 5_000);
        assert!(t.needs_tick(2_000, 2_000));
        assert_eq!(t.snapshot(6_000).unwrap().stream.caption, "你好世界");
        assert_eq!(t.snapshot(7_000).unwrap().stream.caption, "");
        assert!(!t.needs_tick(7_000, 7_000));
    }

    #[test]
    fn moderator_deletion_clears_messages_and_cheers_and_isolates_rooms() {
        let mut t = ChatSceneTracker::default();
        let mut m1 = message(1, ChatKind::Text, "bad words");
        m1.platform = Platform::Twitch;
        m1.room = "room_a".into();
        m1.id = "same-id".into();

        let mut m2 = message(2, ChatKind::Text, "safe words");
        m2.platform = Platform::Twitch;
        m2.room = "room_b".into();
        m2.id = "same-id".into();

        let mut cheer = message(
            3,
            ChatKind::Paid {
                amount: "100 Bits".into(),
                color: 0xff9146ff,
            },
            "cheer!",
        );
        cheer.platform = Platform::Twitch;
        cheer.room = "room_a".into();
        cheer.id = "cheer-1".into();

        t.push(&m1, None, 10, true);
        t.push(&m2, None, 20, true);
        t.push(&cheer, None, 30, true);
        let snap = t.snapshot(30).unwrap();
        assert_eq!(snap.messages.len(), 2);
        assert_eq!(snap.supporters.len(), 1);
        assert!(snap.last_supporter.is_some());

        // Deleting room_a's "same-id" removes only room_a's message.
        assert!(t.delete_messages(Platform::Twitch, Some("room_a"), None, &["same-id".into()]));
        let snap = t.snapshot(31).unwrap();
        assert_eq!(snap.messages.len(), 1);
        assert_eq!(snap.messages[0].room, "room_b");

        // Duplicate withdrawal returns false and does not re-dirty.
        assert!(!t.delete_messages(Platform::Twitch, Some("room_a"), None, &["same-id".into()]));
        assert!(t.snapshot(32).is_none());

        // Deleting a Twitch Cheer clears supporters and last_supporter.
        assert!(t.delete_messages(Platform::Twitch, Some("room_a"), None, &["cheer-1".into()]));
        let snap = t.snapshot(33).unwrap();
        assert!(snap.supporters.is_empty());
        assert!(snap.last_supporter.is_none());
    }

    #[test]
    fn needs_tick_covers_countdown_completion_gift_alert_and_superchat_expiry() {
        let mut t = ChatSceneTracker::default();
        // Countdown crosses end boundary: must tick once more when published_clock < end.
        t.stream(|s| {
            s.countdown.set_total(5_000);
            s.countdown.toggle(10_000); // ends at 15_000
            true
        });
        assert!(t.needs_tick(14_000, 14_000));
        assert!(t.needs_tick(15_050, 14_000));
        assert!(!t.needs_tick(15_050, 15_050));

        // Reset countdown; test gift 8s alert window.
        t.stream(|s| {
            s.countdown.reset();
            true
        });
        t.push(
            &message(
                10,
                ChatKind::Gift {
                    name: "花".into(),
                    num: 1,
                    coin: 1000,
                },
                "",
            ),
            None,
            20_000,
            true,
        );
        assert!(t.needs_tick(20_000, 10_000));
        assert!(t.needs_tick(27_999, 27_000));
        assert!(t.needs_tick(28_050, 27_000));
        assert!(!t.needs_tick(28_050, 28_050));

        // SuperChat stays ticking until snapshot expires it past pin_ms (60s for ¥30).
        t.push(
            &message(11, ChatKind::SuperChat { price: 30 }, "sc"),
            None,
            30_000,
            true,
        );
        assert!(t.needs_tick(89_000, 89_000));
        assert!(t.needs_tick(90_000, 90_000));
        let snap = t.snapshot(90_000).unwrap();
        assert!(snap.superchats.is_empty());
        assert!(!t.needs_tick(90_000, 90_000));
    }
}
