//! History rows of live chat, so a moderator's removal reaches
//! them, and the Twitch lines NanaType sent itself, so they are not kept twice.
use crate::{
    app::App,
    chat::{ChatKind, ChatMessage, Platform},
    ui::scene::{ChatSceneTracker, live::ChatItemKind},
};
use nanatype_core::{Cmd, Core, Effects};
use std::collections::{HashMap, HashSet, VecDeque, hash_map::Entry};
use std::sync::Arc;

const CAP: usize = 16384;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LiveMsgKind {
    Text,
    SuperChat,
    Other,
}

impl LiveMsgKind {
    fn of(kind: &ChatKind) -> Self {
        match kind {
            ChatKind::Text => Self::Text,
            ChatKind::SuperChat { .. } => Self::SuperChat,
            _ => Self::Other,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct RowEntry {
    row_key: u64,
    room: String,
    kind: LiveMsgKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum DeleteScope {
    Any,
    SuperChatOnly,
}

impl DeleteScope {
    fn matches_entry(self, kind: LiveMsgKind) -> bool {
        match self {
            Self::Any => true,
            Self::SuperChatOnly => kind == LiveMsgKind::SuperChat,
        }
    }

    fn matches_chat_kind(self, kind: &ChatKind) -> bool {
        match self {
            Self::Any => true,
            Self::SuperChatOnly => matches!(kind, ChatKind::SuperChat { .. }),
        }
    }

    fn scene_kind(self) -> Option<ChatItemKind> {
        match self {
            Self::Any => None,
            Self::SuperChatOnly => Some(ChatItemKind::SuperChat),
        }
    }
}

pub(super) struct ChatDelete<'a> {
    pub platform: Platform,
    pub room: Option<&'a str>,
    pub scope: DeleteScope,
    pub ids: &'a [String],
}

#[derive(Default)]
pub(super) struct LiveChat {
    by_id: HashMap<(Platform, String), Vec<RowEntry>>,
    by_row: HashMap<u64, (Platform, String)>,
    sent: HashSet<String>,
    order: VecDeque<String>,
}

impl LiveChat {
    /// Record an external row key assigned by `Core` for `message`.
    pub fn record(&mut self, row_key: u64, message: &ChatMessage) {
        let key = (message.platform, message.id.clone());
        let entry = RowEntry {
            row_key,
            room: message.room.clone(),
            kind: LiveMsgKind::of(&message.kind),
        };
        self.by_row.insert(row_key, key.clone());
        self.by_id.entry(key).or_default().push(entry);
    }

    /// Drop index mappings for rows evicted, cleared, or removed from `Core`.
    pub fn retire_rows(&mut self, rows: &[u64]) {
        for &row_key in rows {
            if let Some(key) = self.by_row.remove(&row_key)
                && let Entry::Occupied(mut slot) = self.by_id.entry(key)
            {
                slot.get_mut().retain(|e| e.row_key != row_key);
                if slot.get().is_empty() {
                    slot.remove();
                }
            }
        }
    }

    fn take_by_id(
        &mut self,
        platform: Platform,
        id: &str,
        pred: impl Fn(&RowEntry) -> bool,
        out: &mut Vec<u64>,
    ) {
        if let Entry::Occupied(mut slot) = self.by_id.entry((platform, id.to_owned())) {
            slot.get_mut().retain(|entry| {
                if pred(entry) {
                    self.by_row.remove(&entry.row_key);
                    out.push(entry.row_key);
                    false
                } else {
                    true
                }
            });
            if slot.get().is_empty() {
                slot.remove();
            }
        }
    }

    /// Take all row keys matching `(platform, room, scope, ids)`.
    pub fn take_matching(
        &mut self,
        platform: Platform,
        room: Option<&str>,
        scope: DeleteScope,
        ids: &[String],
    ) -> Vec<u64> {
        let mut out = Vec::new();
        for id in ids {
            self.take_by_id(
                platform,
                id,
                |entry| room.is_none_or(|r| entry.room == r) && scope.matches_entry(entry.kind),
                &mut out,
            );
        }
        out
    }

    /// Twitch confirmed one of our lines; any rows its echo already made go.
    /// Delivery receipts carry numeric room IDs while chat/deletion events carry
    /// channel login names, so echo matching keys on `(Platform::Twitch, id)`
    /// and `LiveMsgKind::Text` without requiring room string equality.
    pub fn sent(&mut self, id: &str) -> Vec<u64> {
        if id.is_empty() {
            return Vec::new();
        }
        if self.sent.insert(id.to_owned()) {
            self.order.push_back(id.to_owned());
        }
        while self.order.len() > CAP {
            if let Some(old) = self.order.pop_front() {
                self.sent.remove(&old);
            }
        }
        let mut out = Vec::new();
        self.take_by_id(
            Platform::Twitch,
            id,
            |entry| entry.kind == LiveMsgKind::Text,
            &mut out,
        );
        out
    }

    /// Our own Twitch line coming back through chat.
    pub fn echo(&self, message: &ChatMessage) -> bool {
        message.platform == Platform::Twitch
            && matches!(message.kind, ChatKind::Text)
            && self.sent.contains(&message.id)
    }
}

struct DeleteOutcome {
    core_fx: Option<Effects>,
    scene_changed: bool,
    chat_changed: bool,
    removed_target: bool,
}

fn delete_across_surfaces(
    core: &mut Core,
    live_chat: &mut LiveChat,
    chat_scene: &mut ChatSceneTracker,
    chat: &mut VecDeque<Arc<ChatMessage>>,
    target: Option<u64>,
    now_ms: u64,
    req: &ChatDelete<'_>,
) -> DeleteOutcome {
    let rows = live_chat.take_matching(req.platform, req.room, req.scope, req.ids);
    let core_fx = (!rows.is_empty()).then(|| core.handle(Cmd::RemoveHistoryRows(rows), now_ms));
    let scene_changed =
        chat_scene.delete_messages(req.platform, req.room, req.scope.scene_kind(), req.ids);
    let mut removed_target = false;
    let before = chat.len();
    chat.retain(|m| {
        let remove = m.platform == req.platform
            && req.room.is_none_or(|r| m.room == r)
            && req.scope.matches_chat_kind(&m.kind)
            && req.ids.iter().any(|id| id == &m.id);
        if remove && target == Some(m.seq) {
            removed_target = true;
        }
        !remove
    });
    let chat_changed = chat.len() != before;
    DeleteOutcome {
        core_fx,
        scene_changed,
        chat_changed,
        removed_target,
    }
}

impl App {
    /// Unified moderator/platform withdrawal across history/danmaku (`Core`),
    /// scene state (`chat.*`), and the chat panel (`ui.chat.messages`).
    pub(super) fn live_delete(&mut self, req: ChatDelete<'_>) {
        if req.ids.is_empty() {
            return;
        }
        let target = self.ui.chat.target.get_untracked();
        let outcome = delete_across_surfaces(
            &mut self.session.core,
            &mut self.session.live_chat,
            &mut self.session.chat_scene,
            &mut self.session.chat,
            target,
            crate::clock::now_ms(),
            &req,
        );
        if let Some(fx) = outcome.core_fx {
            self.apply_effects(fx);
        }
        if outcome.scene_changed {
            self.publish_chat_scene();
        }
        if outcome.removed_target {
            self.ui.chat.target.set(None);
        }
        if outcome.chat_changed {
            self.publish_chat();
        }
    }

    /// Our own Twitch lines, confirmed by Twitch's message ids.
    pub(super) fn live_sent(&mut self, ids: &[String]) {
        let rows: Vec<u64> = ids
            .iter()
            .flat_map(|id| self.session.live_chat.sent(id))
            .collect();
        if !rows.is_empty() {
            self.run(Cmd::RemoveHistoryRows(rows));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nanatype_blive::chat::Guard;
    use nanatype_core::CoreConfig;
    use nanatype_model::{ChatUser, Document, HistoryItem, SourceId, SourceKind};
    use nanatype_settings::Settings;
    use nanatype_theme::SkinRegistry;

    fn test_skin() -> Arc<nanatype_theme::Skin> {
        SkinRegistry::new(None, "1.0.0")
            .load("nanatype.halo")
            .unwrap()
            .skin
    }

    fn chat_msg(
        platform: Platform,
        room: &str,
        seq: u64,
        id: &str,
        kind: ChatKind,
        text: &str,
    ) -> Arc<ChatMessage> {
        Arc::new(ChatMessage {
            platform,
            epoch: 1,
            room: room.to_owned(),
            seq,
            id: id.to_owned(),
            kind,
            user: ChatUser {
                uid: format!("u{seq}"),
                name: format!("user{seq}"),
                avatar: None,
            },
            guard: Guard::None,
            owner: false,
            admin: false,
            medal_level: 0,
            medal_name: String::new(),
            doc: Document::plain(text),
            at: 1_700_000_000_000 + seq,
        })
    }

    fn local_line_item(text: &str) -> HistoryItem {
        HistoryItem {
            source: SourceId::local(),
            kind: SourceKind::Typewriter,
            line: Some(nanatype_model::LineId::next()),
            author: "Host".into(),
            avatar: None,
            doc: Document::plain(text),
            at: 1_700_000_000_000,
            uid: None,
            reply: None,
            event: None,
        }
    }

    fn push_and_record(
        core: &mut Core,
        live_chat: &mut LiveChat,
        chat_scene: &mut ChatSceneTracker,
        chat: &mut VecDeque<Arc<ChatMessage>>,
        msg: Arc<ChatMessage>,
        include_in_history: bool,
        now: u64,
    ) {
        if include_in_history {
            let item = msg.history_item(crate::i18n::Locale::ZhCn);
            let fx = core.handle(Cmd::External(item), now);
            for &row_key in &fx.pushed_external_rows {
                live_chat.record(row_key, &msg);
            }
            live_chat.retire_rows(&fx.retired_rows);
        }
        chat_scene.push(&msg, None, now, true);
        chat.push_back(msg);
    }

    #[test]
    fn a_confirmed_line_hands_back_the_row_its_echo_made() {
        let mut live = LiveChat::default();
        let tw = chat_msg(Platform::Twitch, "chan", 1, "m1", ChatKind::Text, "hi");
        let bl = chat_msg(Platform::Blivechat, "", 2, "m1", ChatKind::Text, "hi");
        live.record(7, &tw);
        live.record(8, &bl);
        assert_eq!(live.sent("m1"), vec![7]);
        assert!(live.sent("m1").is_empty());
        assert!(live.sent("").is_empty());
        assert_eq!(
            live.by_row.len(),
            1,
            "chat ids are kept in platform namespaces"
        );
    }

    #[test]
    fn separate_danmaku_index_stays_bounded_at_cap_and_handles_clears_and_duplicates() {
        let mut settings = Settings::default();
        settings.history.max_items = 200;
        settings.history.chat.separate = true;
        let skin = test_skin();
        let mut core = Core::from_settings(&settings, &skin);
        let mut live = LiveChat::default();

        // Keep one local typewriter line permanently in `history`.
        core.handle(Cmd::DraftChanged(Document::plain("host anchor")), 0);
        core.handle(Cmd::Send, 1);
        assert_eq!(core.history().len(), 1);
        let local_key = core.history()[0].key;

        // Push 20,000 distinct external messages into separate danmaku.
        for i in 1..=20_000u64 {
            let msg = chat_msg(
                Platform::Blivechat,
                "",
                i,
                &format!("ext-{i}"),
                ChatKind::Text,
                "danmaku",
            );
            let fx = core.handle(
                Cmd::External(msg.history_item(crate::i18n::Locale::ZhCn)),
                i,
            );
            for &rk in &fx.pushed_external_rows {
                live.record(rk, &msg);
            }
            live.retire_rows(&fx.retired_rows);
        }
        assert_eq!(core.history().len(), 1);
        assert_eq!(core.danmaku().len(), 200);
        assert_eq!(live.by_row.len(), 200);
        assert_eq!(live.by_id.len(), 200);

        // Clearing danmaku drops the index to zero while keeping the local line.
        let fx_clear = core.handle(Cmd::ClearDanmaku, 20_001);
        live.retire_rows(&fx_clear.retired_rows);
        assert!(core.danmaku().is_empty());
        assert!(live.by_row.is_empty());
        assert!(live.by_id.is_empty());
        assert_eq!(core.history().len(), 1);

        // Duplicate IDs: evicting the older row preserves the newer row's mapping.
        let dup1 = chat_msg(Platform::Twitch, "r", 1, "dup", ChatKind::Text, "first");
        let dup2 = chat_msg(Platform::Twitch, "r", 2, "dup", ChatKind::Text, "second");
        let fx_d1 = core.handle(
            Cmd::External(dup1.history_item(crate::i18n::Locale::ZhCn)),
            20_002,
        );
        live.record(fx_d1.pushed_external_rows[0], &dup1);
        let k_old = fx_d1.pushed_external_rows[0];
        let fx_d2 = core.handle(
            Cmd::External(dup2.history_item(crate::i18n::Locale::ZhCn)),
            20_003,
        );
        live.record(fx_d2.pushed_external_rows[0], &dup2);
        let k_new = fx_d2.pushed_external_rows[0];
        assert_eq!(live.by_row.len(), 2);

        // Shrink cap to 1 so Core itself evicts k_old while keeping k_new mapped for "dup".
        settings.history.max_items = 1;
        let fx_evict_old = core.handle(
            Cmd::SetConfig(Box::new(CoreConfig::from(&settings))),
            20_004,
        );
        assert_eq!(fx_evict_old.retired_rows, vec![k_old]);
        live.retire_rows(&fx_evict_old.retired_rows);
        assert_eq!(core.danmaku().len(), 1);
        assert_eq!(live.by_row.len(), 1);
        assert!(live.by_row.contains_key(&k_new));

        // Switch to mixed mode, adjust cap, and verify local line cannot be withdrawn.
        settings.history.chat.separate = false;
        settings.history.max_items = 50;
        let fx_cfg = core.handle(
            Cmd::SetConfig(Box::new(CoreConfig::from(&settings))),
            20_005,
        );
        live.retire_rows(&fx_cfg.retired_rows);
        assert_eq!(core.history().len(), 2);
        assert_eq!(core.history()[0].key, local_key);
        let drop_keys = live.take_matching(
            Platform::Twitch,
            Some("r"),
            DeleteScope::Any,
            &["dup".into()],
        );
        assert_eq!(drop_keys, vec![k_new]);
        let fx_rm = core.handle(
            Cmd::RemoveHistoryRows(vec![local_key, drop_keys[0]]),
            20_006,
        );
        live.retire_rows(&fx_rm.retired_rows);
        assert_eq!(core.history().len(), 1);
        assert_eq!(core.history()[0].key, local_key);
        assert!(live.by_row.is_empty());
        assert!(live.by_id.is_empty());

        // Sanity check local_item helper unused warning suppression if not needed.
        let _ = local_line_item("unused");
    }

    #[test]
    fn unified_deletion_synchronizes_all_surfaces_across_modes_platforms_and_filters() {
        for separate in [false, true] {
            let mut settings = Settings::default();
            settings.history.chat.separate = separate;
            let mut core = Core::from_settings(&settings, &test_skin());
            let mut live = LiveChat::default();
            let mut scene = ChatSceneTracker::default();
            let mut panel = VecDeque::new();

            // 1) Twitch text in room_a & same ID in room_b
            let tw_a = chat_msg(
                Platform::Twitch,
                "room_a",
                1,
                "shared-id",
                ChatKind::Text,
                "bad",
            );
            let tw_b = chat_msg(
                Platform::Twitch,
                "room_b",
                2,
                "shared-id",
                ChatKind::Text,
                "ok",
            );
            // 2) Twitch Cheer
            let tw_cheer = chat_msg(
                Platform::Twitch,
                "room_a",
                3,
                "cheer-1",
                ChatKind::Paid {
                    amount: "100 Bits".into(),
                    color: 0xff9146ff,
                },
                "bits!",
            );
            // 3) Bilibili SuperChat + non-SC with same id
            let bl_sc = chat_msg(
                Platform::Blivechat,
                "",
                4,
                "sc-99",
                ChatKind::SuperChat { price: 50 },
                "sc msg",
            );
            let bl_text = chat_msg(
                Platform::Blivechat,
                "",
                5,
                "sc-99",
                ChatKind::Text,
                "keep normal msg",
            );
            // 4) Message excluded by history filter (in panel & scene, not in Core/LiveChat)
            let filtered_out = chat_msg(
                Platform::Twitch,
                "room_a",
                6,
                "filtered-1",
                ChatKind::Text,
                "filtered",
            );

            push_and_record(&mut core, &mut live, &mut scene, &mut panel, tw_a, true, 10);
            push_and_record(&mut core, &mut live, &mut scene, &mut panel, tw_b, true, 11);
            push_and_record(
                &mut core, &mut live, &mut scene, &mut panel, tw_cheer, true, 12,
            );
            push_and_record(
                &mut core, &mut live, &mut scene, &mut panel, bl_sc, true, 13,
            );
            push_and_record(
                &mut core, &mut live, &mut scene, &mut panel, bl_text, true, 14,
            );
            push_and_record(
                &mut core,
                &mut live,
                &mut scene,
                &mut panel,
                filtered_out,
                false,
                15,
            );

            // Withdraw room_a's "shared-id": leaves room_b's "shared-id" intact everywhere.
            let out = delete_across_surfaces(
                &mut core,
                &mut live,
                &mut scene,
                &mut panel,
                Some(1),
                20,
                &ChatDelete {
                    platform: Platform::Twitch,
                    room: Some("room_a"),
                    scope: DeleteScope::Any,
                    ids: &["shared-id".into()],
                },
            );
            assert!(out.core_fx.is_some());
            assert!(out.scene_changed);
            assert!(out.chat_changed);
            assert!(out.removed_target);

            // Duplicate withdrawal is a clean no-op.
            let dup = delete_across_surfaces(
                &mut core,
                &mut live,
                &mut scene,
                &mut panel,
                None,
                21,
                &ChatDelete {
                    platform: Platform::Twitch,
                    room: Some("room_a"),
                    scope: DeleteScope::Any,
                    ids: &["shared-id".into()],
                },
            );
            assert!(dup.core_fx.is_none());
            assert!(!dup.scene_changed);
            assert!(!dup.chat_changed);

            // Withdraw Twitch Cheer.
            let out_cheer = delete_across_surfaces(
                &mut core,
                &mut live,
                &mut scene,
                &mut panel,
                None,
                22,
                &ChatDelete {
                    platform: Platform::Twitch,
                    room: Some("room_a"),
                    scope: DeleteScope::Any,
                    ids: &["cheer-1".into()],
                },
            );
            assert!(
                out_cheer.core_fx.is_some() && out_cheer.scene_changed && out_cheer.chat_changed
            );

            // Withdraw Bilibili SuperChat "sc-99" (must keep normal text "sc-99").
            let out_sc = delete_across_surfaces(
                &mut core,
                &mut live,
                &mut scene,
                &mut panel,
                None,
                23,
                &ChatDelete {
                    platform: Platform::Blivechat,
                    room: None,
                    scope: DeleteScope::SuperChatOnly,
                    ids: &["sc-99".into()],
                },
            );
            assert!(out_sc.core_fx.is_some() && out_sc.scene_changed && out_sc.chat_changed);

            // Withdraw history-filtered message (present only in panel & scene).
            let out_filt = delete_across_surfaces(
                &mut core,
                &mut live,
                &mut scene,
                &mut panel,
                None,
                24,
                &ChatDelete {
                    platform: Platform::Twitch,
                    room: Some("room_a"),
                    scope: DeleteScope::Any,
                    ids: &["filtered-1".into()],
                },
            );
            assert!(out_filt.core_fx.is_none());
            assert!(out_filt.scene_changed && out_filt.chat_changed);

            // Verify all 4 surfaces match: only room_b's "shared-id" and bl_text remain.
            let feed = if separate {
                core.danmaku()
            } else {
                core.history()
            };
            let feed_texts: Vec<_> = feed.iter().map(|r| r.doc().plain_text()).collect();
            assert_eq!(feed_texts, ["ok", "keep normal msg"]);
            let panel_seqs: Vec<_> = panel.iter().map(|m| m.seq).collect();
            assert_eq!(panel_seqs, [2, 5]);
            let snap = scene.snapshot(25).unwrap();
            assert!(snap.superchats.is_empty());
            assert!(snap.supporters.is_empty());
            assert!(snap.last_superchat.is_none());
            assert!(snap.last_supporter.is_none());
            let scene_texts: Vec<_> = snap.messages.iter().map(|m| m.text.as_str()).collect();
            assert_eq!(scene_texts, ["keep normal msg", "ok"]);
        }
    }
}
