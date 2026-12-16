//! History rows of live chat, so a moderator's removal reaches
//! them, and the Twitch lines NanaType sent itself, so they are not kept twice.
use crate::{
    app::{App, session::SessionController},
    chat::{ChatKind, ChatMessage, Platform},
    domain::{ChatSceneTracker, live::ChatItemKind},
};
use nanatype_core::{Cmd, Core, Effects, ExternalDelete, ExternalDeleteScope};
use nanatype_model::SourceId;
use std::collections::{HashSet, VecDeque};
use std::sync::Arc;

const CAP: usize = 16384;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum DeleteScope {
    Any,
    SuperChatOnly,
}

impl DeleteScope {
    fn core_scope(self) -> ExternalDeleteScope {
        match self {
            Self::Any => ExternalDeleteScope::Any,
            Self::SuperChatOnly => ExternalDeleteScope::SuperChatOnly,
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
    sent: HashSet<String>,
    order: VecDeque<String>,
}

impl LiveChat {
    /// Remember a Twitch line id that NanaType sent itself so echoes are skipped.
    pub fn record_sent(&mut self, id: &str) -> bool {
        if id.is_empty() {
            return false;
        }
        if self.sent.insert(id.to_owned()) {
            self.order.push_back(id.to_owned());
        }
        while self.order.len() > CAP {
            if let Some(old) = self.order.pop_front() {
                self.sent.remove(&old);
            }
        }
        true
    }

    /// Our own Twitch line coming back through chat.
    pub fn echo(&self, message: &ChatMessage) -> bool {
        message.platform == Platform::Twitch
            && matches!(message.kind, ChatKind::Text)
            && self.sent.contains(&message.id)
    }
}

pub(super) struct DeleteOutcome {
    pub(super) core_fx: Option<Effects>,
    pub(super) scene_changed: bool,
    pub(super) chat_changed: bool,
    pub(super) removed_target: bool,
}

impl SessionController {
    pub(super) fn delete_live_chat(
        &mut self,
        target: Option<u64>,
        now_ms: u64,
        req: &ChatDelete<'_>,
    ) -> DeleteOutcome {
        delete_across_surfaces(
            &mut self.core,
            &mut self.chat_scene,
            &mut self.chat,
            target,
            now_ms,
            req,
        )
    }

    pub(super) fn record_live_sent(&mut self, ids: &[String]) -> Vec<String> {
        ids.iter()
            .filter(|id| self.live_chat.record_sent(id))
            .cloned()
            .collect()
    }
}

fn delete_across_surfaces(
    core: &mut Core,
    chat_scene: &mut ChatSceneTracker,
    chat: &mut VecDeque<Arc<ChatMessage>>,
    target: Option<u64>,
    now_ms: u64,
    req: &ChatDelete<'_>,
) -> DeleteOutcome {
    let fx = core.handle(
        Cmd::DeleteExternal(ExternalDelete {
            source: SourceId(req.platform.source().into()),
            room: req.room.map(str::to_owned),
            scope: req.scope.core_scope(),
            ids: req.ids.to_vec(),
        }),
        now_ms,
    );
    let core_fx = (fx.history_changed || fx.danmaku_changed).then_some(fx);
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
        let outcome = self
            .session
            .delete_live_chat(target, crate::clock::now_ms(), &req);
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
        let recorded = self.session.record_live_sent(ids);
        if !recorded.is_empty() {
            // Delivery receipts carry numeric room IDs while chat/deletion events carry
            // channel login names, so echo matching keys on `(Platform::Twitch, id)`
            // and `TextOnly` without requiring room string equality.
            self.run(Cmd::DeleteExternal(ExternalDelete {
                source: SourceId(Platform::Twitch.source().into()),
                room: None,
                scope: ExternalDeleteScope::TextOnly,
                ids: recorded,
            }));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat::ChatMessageUiExt as _;
    use nanatype_chat::blive::chat::Guard;
    use nanatype_model::{ChatUser, Document, HistoryItem, SourceId, SourceKind};
    use nanatype_settings::Settings;
    use nanatype_skin::SkinRegistry;

    fn test_skin() -> Arc<nanatype_skin::PreparedSkin> {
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
        chat_scene: &mut ChatSceneTracker,
        chat: &mut VecDeque<Arc<ChatMessage>>,
        msg: Arc<ChatMessage>,
        include_in_history: bool,
        now: u64,
    ) {
        if include_in_history {
            let item = msg.history_item(crate::i18n::Locale::ZhCn);
            core.handle(
                Cmd::External(nanatype_core::ExternalItem::with_meta(
                    item,
                    msg.external_meta(),
                )),
                now,
            );
        }
        chat_scene.push(&msg, None, now, true);
        chat.push_back(msg);
    }

    #[test]
    fn a_confirmed_line_skips_echo_and_deletes_already_pushed_twitch_row() {
        let mut settings = Settings::default();
        settings.history.chat.separate = true;
        let mut core = crate::core_bridge::core_from_settings(&settings, &test_skin());
        let mut live = LiveChat::default();
        let tw = chat_msg(Platform::Twitch, "chan", 1, "m1", ChatKind::Text, "hi");
        let bl = chat_msg(Platform::Blivechat, "", 2, "m1", ChatKind::Text, "hi");
        core.handle(
            Cmd::ExternalBatch(vec![
                nanatype_core::ExternalItem::with_meta(
                    tw.history_item(crate::i18n::Locale::ZhCn),
                    tw.external_meta(),
                ),
                nanatype_core::ExternalItem::with_meta(
                    bl.history_item(crate::i18n::Locale::ZhCn),
                    bl.external_meta(),
                ),
            ]),
            1,
        );
        assert!(live.record_sent("m1"));
        assert!(live.echo(&tw));
        assert!(!live.echo(&bl));
        assert!(!live.record_sent(""));
        core.handle(
            Cmd::DeleteExternal(ExternalDelete {
                source: SourceId(Platform::Twitch.source().into()),
                room: None,
                scope: ExternalDeleteScope::TextOnly,
                ids: vec!["m1".into()],
            }),
            2,
        );
        assert_eq!(core.danmaku().len(), 1);
        assert_eq!(core.danmaku()[0].item.source.0, "blivechat");
    }

    #[test]
    fn unified_deletion_synchronizes_all_surfaces_across_modes_platforms_and_filters() {
        for separate in [false, true] {
            let mut settings = Settings::default();
            settings.history.chat.separate = separate;
            let mut core = crate::core_bridge::core_from_settings(&settings, &test_skin());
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
            // 4) Message excluded by history filter (in panel & scene, not in Core)
            let filtered_out = chat_msg(
                Platform::Twitch,
                "room_a",
                6,
                "filtered-1",
                ChatKind::Text,
                "filtered",
            );

            push_and_record(&mut core, &mut scene, &mut panel, tw_a, true, 10);
            push_and_record(&mut core, &mut scene, &mut panel, tw_b, true, 11);
            push_and_record(&mut core, &mut scene, &mut panel, tw_cheer, true, 12);
            push_and_record(&mut core, &mut scene, &mut panel, bl_sc, true, 13);
            push_and_record(&mut core, &mut scene, &mut panel, bl_text, true, 14);
            push_and_record(&mut core, &mut scene, &mut panel, filtered_out, false, 15);

            // Withdraw room_a's "shared-id": leaves room_b's "shared-id" intact everywhere.
            let out = delete_across_surfaces(
                &mut core,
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
            let _ = local_line_item("unused");
        }
    }
}
