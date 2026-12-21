use nanatype_markup::parse;
use nanatype_model::{AfterLine, Document, Entrance, EntranceKind};
use nanatype_playback::{CueKind, Phase, QueuePolicy, WakeReason};
use nanatype_settings::{HistorySync, InputMode, InputPresence, Settings};

use crate::*;

fn skin() -> SkinCapabilities {
    SkinCapabilities {
        default_entrance: Entrance {
            kind: EntranceKind::Fade,
            ms: 140,
        },
        ..SkinCapabilities::default()
    }
}

fn crayon_skin() -> SkinCapabilities {
    SkinCapabilities {
        default_entrance: Entrance {
            kind: EntranceKind::Fade,
            ms: 180,
        },
        exit_ms: Some(320),
        ..SkinCapabilities::default()
    }
}

fn core_with(f: impl FnOnce(&mut Settings)) -> Core {
    let mut s = Settings::default();
    s.playback.punctuation_pauses = false;
    s.general.characters[0].name = "奈奈".into();
    f(&mut s);
    Core::new(CoreConfig::from(&s), skin())
}

fn type_and_send(core: &mut Core, markup: &str, now: Millis) -> Effects {
    core.handle(Cmd::DraftChanged(parse(markup).doc), now);
    core.handle(Cmd::Send, now)
}

#[test]
fn account_identity_is_snapshotted_for_queued_lines_and_history() {
    let mut core = core_with(|s| {
        s.history.sync = HistorySync::OnSubmit;
        s.playback.queue = QueuePolicy::Queue;
    });
    let speaker = nanatype_model::Speaker {
        name: "account one".into(),
        avatar: Some("blob:one".into()),
        ..Default::default()
    };
    core.handle(Cmd::SetSpeaker(Some(speaker.clone())), 0);
    let first = type_and_send(&mut core, "first", 0);
    let second = type_and_send(&mut core, "second", 1);
    let submitted: Vec<_> = first
        .events
        .iter()
        .chain(&second.events)
        .filter_map(|e| {
            if let Event::LineSubmitted(line) = e {
                Some(line)
            } else {
                None
            }
        })
        .collect();
    assert_eq!(submitted.len(), 2);
    assert!(submitted.iter().all(|line| line.speaker == speaker));
    core.handle(
        Cmd::SetSpeaker(Some(nanatype_model::Speaker {
            name: "account two".into(),
            ..Default::default()
        })),
        2,
    );
    for row in core.history() {
        assert_eq!(row.item.author, "account one");
        assert_eq!(row.item.avatar.as_deref(), Some("blob:one"));
    }
    core.handle(Cmd::SetSpeaker(None), 3);
    let fx = type_and_send(&mut core, "custom", 4);
    assert!(
        fx.events
            .iter()
            .any(|e| matches!(e,Event::LineSubmitted(line) if line.speaker.name=="奈奈"))
    );
}

#[test]
fn echo_removal_cannot_delete_local_typewriter_rows() {
    let mut core = core_with(|s| s.history.sync = HistorySync::OnSubmit);
    type_and_send(&mut core, "local", 0);
    let local = core.history().back().unwrap().key;
    core.handle(
        Cmd::External(ExternalItem::with_meta(
            nanatype_model::HistoryItem {
                source: nanatype_model::SourceId("blivechat".into()),
                kind: nanatype_model::SourceKind::Chat,
                line: None,
                author: "viewer".into(),
                avatar: None,
                doc: Document::plain("echo"),
                at: 0,
                uid: Some("7".into()),
                reply: None,
                event: None,
            },
            ExternalMessageMeta {
                source: nanatype_model::SourceId("blivechat".into()),
                room: String::new(),
                id: "m1".into(),
                kind: ExternalMessageKind::Text,
            },
        )),
        1,
    );
    core.handle(
        Cmd::DeleteExternal(ExternalDelete {
            source: nanatype_model::SourceId("blivechat".into()),
            room: None,
            scope: ExternalDeleteScope::Any,
            ids: vec!["m1".into()],
        }),
        2,
    );
    assert_eq!(core.history().len(), 1);
    assert_eq!(core.history()[0].key, local);
}

/// Deliver every wake due by `until`, in order.
fn run_until(core: &mut Core, mut pending: Vec<Wake>, until: Millis) -> Vec<Effects> {
    let mut out = Vec::new();
    loop {
        pending.sort_by_key(|w| w.at_ms);
        let Some(pos) = pending.iter().position(|w| w.at_ms <= until) else {
            return out;
        };
        let w = pending.remove(pos);
        let fx = core.handle(
            Cmd::Wake {
                epoch: w.epoch,
                reason: w.reason,
            },
            w.at_ms,
        );
        pending.extend(fx.wakes.iter().copied());
        out.push(fx);
    }
}

#[test]
fn sending_starts_the_reveal_clears_the_draft_and_adds_a_following_row() {
    let mut core = core_with(|_| {});
    let fx = type_and_send(&mut core, "你好", 1_000);
    assert_eq!(fx.replace_draft, Some(Draft::default()));
    assert!(core.draft().is_blank());
    let d = core.display();
    assert!(!d.empty);
    assert_eq!(d.speaker.name, "奈奈");
    assert_eq!(d.reveal.unit_at(0), Some(1_000));
    assert_eq!(d.reveal.unit_at(1), Some(1_100), "CJK waits two beats");
    assert_eq!(core.history().len(), 1);
    assert!(core.history()[0].reveal.is_some(), "row types along");
    assert!(fx.events.iter().any(|e| matches!(e, Event::LineStarted(_))));
    let fx = run_until(&mut core, fx.wakes, 10_000);
    assert!(
        fx.iter()
            .any(|f| f.events.iter().any(|e| matches!(e, Event::LineRevealed(_))))
    );
    assert!(
        core.history()[0]
            .reveal
            .as_ref()
            .is_none_or(|r| r.hidden_from == 2)
    );
    assert_eq!(core.phase(), Some(Phase::Done));
}

#[test]
fn blank_drafts_do_not_send() {
    let mut core = core_with(|_| {});
    let fx = type_and_send(&mut core, "  [wait=100]", 0);
    assert!(fx.replace_draft.is_none());
    assert!(core.display().empty);
    assert!(core.history().is_empty());
}

#[test]
fn submission_events_include_queued_quick_phrases_and_mirror_commits_once() {
    let mut core = core_with(|s| s.playback.queue = QueuePolicy::Queue);
    type_and_send(&mut core, "first", 0);
    let fx = core.handle(Cmd::SendMarkup("queued".into()), 1);
    assert_eq!(
        fx.events
            .iter()
            .filter(|e| matches!(e, Event::LineSubmitted(_)))
            .count(),
        1
    );
    assert!(!fx.events.iter().any(|e| matches!(e, Event::LineStarted(_))));
    let mut mirror = core_with(|s| s.general.input_mode = InputMode::Mirror);
    let fx = type_and_send(&mut mirror, "mirror", 10);
    assert_eq!(
        fx.events
            .iter()
            .filter(|e| matches!(e, Event::LineSubmitted(_)))
            .count(),
        1
    );
}

#[test]
fn continue_passes_a_pause_and_skips_a_segment() {
    let mut core = core_with(|_| {});
    let fx = type_and_send(&mut core, "abcdef[pause]gh", 0);
    // Mid-reveal: continue completes the segment and gates.
    let fx2 = core.handle(Cmd::Continue, 60);
    assert!(fx2.cancel_epochs.len() <= 1);
    assert_eq!(core.phase(), Some(Phase::Gated));
    assert!(core.display().continue_indicator);
    // Old wakes are now stale.
    run_until(&mut core, fx.wakes, 10_000);
    assert_eq!(core.phase(), Some(Phase::Gated));
    let fx3 = core.handle(Cmd::Continue, 5_000);
    assert_eq!(core.phase(), Some(Phase::Revealing));
    assert_eq!(core.display().reveal.unit_at(6), Some(5_000));
    run_until(&mut core, fx3.wakes, 20_000);
    assert_eq!(core.phase(), Some(Phase::Done));
}

#[test]
fn summon_mode_hides_the_input_after_sending() {
    let mut core = core_with(|s| s.general.input_presence = InputPresence::Summon);
    assert!(type_and_send(&mut core, "x", 0).hide_input);
}

#[test]
fn fade_after_line_blanks_the_display() {
    let mut core = core_with(|s| {
        s.playback.after = AfterLine::Fade {
            delay_ms: 500,
            per_unit_ms: 0,
        }
    });
    let fx = type_and_send(&mut core, "a", 0);
    let all = run_until(&mut core, fx.wakes, 100_000);
    assert!(
        all.iter()
            .any(|f| f.events.iter().any(|e| matches!(e, Event::LineFinished(_))))
    );
    assert!(core.display().empty);
    assert_eq!(core.history().len(), 1, "history keeps the line");
}

#[test]
fn queue_policy_holds_lines_until_continue() {
    let mut core = core_with(|s| s.playback.queue = QueuePolicy::Queue);
    let fx = type_and_send(&mut core, "first", 0);
    let fx2 = type_and_send(&mut core, "second", 10);
    assert!(
        fx2.events
            .iter()
            .any(|e| matches!(e, Event::Queued { position: 1 }))
    );
    assert_eq!(
        core.history().len(),
        1,
        "queued lines are not in history yet"
    );
    run_until(&mut core, fx.wakes, 10_000);
    assert_eq!(core.phase(), Some(Phase::Done));
    core.handle(Cmd::Continue, 20_000);
    assert_eq!(core.display().doc.plain_text(), "second");
    assert_eq!(core.history().len(), 2);
}

#[test]
fn replace_policy_interrupts_and_completes_the_old_row() {
    let mut core = core_with(|_| {});
    type_and_send(&mut core, "long line here", 0);
    let fx = type_and_send(&mut core, "next", 10);
    assert!(!fx.cancel_epochs.is_empty() || fx.cues.is_empty());
    assert_eq!(core.display().doc.plain_text(), "next");
    let first = &core.history()[0];
    assert_eq!(
        first.reveal.as_ref().map(|r| r.hidden_from),
        first.reveal.as_ref().map(|_| 14),
        "the interrupted row shows its whole text"
    );
    let reveal = first.reveal.as_ref().unwrap();
    assert!(reveal.unit_at(13).is_some(), "the tail is not hidden");
}

#[test]
fn an_interrupted_multi_segment_line_shows_its_tail_in_history() {
    let mut core = core_with(|_| {});
    type_and_send(&mut core, "ab[pause]cd", 0);
    type_and_send(&mut core, "next", 10);
    let reveal = core.history()[0].reveal.clone();
    if let Some(r) = reveal {
        assert!(r.unit_at(3).is_some());
    }
}

#[test]
fn history_sync_on_submit_and_on_complete() {
    let mut core = core_with(|s| s.history.sync = HistorySync::OnSubmit);
    type_and_send(&mut core, "x", 0);
    assert!(core.history()[0].reveal.is_none());

    let mut core = core_with(|s| s.history.sync = HistorySync::OnComplete);
    let fx = type_and_send(&mut core, "xy", 0);
    assert!(core.history().is_empty());
    run_until(&mut core, fx.wakes, 10_000);
    assert_eq!(core.history().len(), 1);
}

fn viewer() -> nanatype_model::ChatRef {
    nanatype_model::ChatRef::new(
        nanatype_model::ChatUser {
            uid: "42".into(),
            name: "观众".into(),
            avatar: None,
        },
        "主播  晚上好\n呀",
        nanatype_model::SourceKind::Chat,
    )
}

#[test]
fn a_reply_rides_on_the_next_sent_line_only() {
    let mut core = core_with(|_| {});
    let fx = core.handle(Cmd::SetReply(Some(viewer())), 0);
    assert!(fx.reply_changed);
    assert_eq!(core.pending_reply().unwrap().text, "主播 晚上好 呀");
    let fx = type_and_send(&mut core, "晚上好", 100);
    assert!(fx.reply_changed, "the send used the reply");
    assert!(core.pending_reply().is_none());
    assert_eq!(core.display().reply.as_ref().unwrap().user.name, "观众");
    assert_eq!(
        core.history()[0].item.reply.as_ref().unwrap().user.uid,
        "42"
    );
    let fx = type_and_send(&mut core, "下一句", 5_000);
    assert!(!fx.reply_changed);
    assert!(core.display().reply.is_none());
    assert!(core.history()[1].item.reply.is_none());
}

#[test]
fn quick_phrases_and_a_dropped_reply_send_without_a_quote() {
    let mut core = core_with(|_| {});
    core.handle(Cmd::SetReply(Some(viewer())), 0);
    core.handle(Cmd::SendMarkup("你好".into()), 10);
    assert!(core.display().reply.is_none());
    assert!(
        core.pending_reply().is_some(),
        "a phrase leaves the reply pending"
    );
    let fx = core.handle(Cmd::SetReply(None), 20);
    assert!(fx.reply_changed);
    type_and_send(&mut core, "嗯", 5_000);
    assert!(core.display().reply.is_none());
}

#[test]
fn mirror_mode_shows_the_pending_reply_while_typing() {
    let mut core = core_with(|s| s.general.input_mode = InputMode::Mirror);
    core.handle(Cmd::DraftChanged(Document::plain("哈")), 0);
    core.handle(Cmd::SetReply(Some(viewer())), 10);
    assert!(core.display().reply.is_some());
    core.handle(Cmd::Send, 20);
    assert!(
        core.display().reply.is_some(),
        "the committed line keeps it"
    );
    assert!(core.history()[0].item.reply.is_some());
}

#[test]
fn chat_rows_join_the_history_with_their_uid() {
    let mut core = core_with(|_| {});
    let fx = core.handle(
        Cmd::External(ExternalItem::bare(nanatype_model::HistoryItem {
            source: nanatype_model::SourceId("blivechat".into()),
            kind: nanatype_model::SourceKind::Chat,
            line: None,
            author: "观众".into(),
            avatar: Some("blob:blive-face-42".into()),
            doc: Document::plain("草"),
            at: 0,
            uid: Some("42".into()),
            reply: None,
            event: None,
        })),
        0,
    );
    assert!(fx.history_changed);
    assert_eq!(core.history()[0].item.uid.as_deref(), Some("42"));
}

#[test]
fn mirror_mode_follows_typing_including_repeats_and_commits_on_send() {
    let mut core = core_with(|s| s.general.input_mode = InputMode::Mirror);
    core.handle(Cmd::DraftChanged(Document::plain("哈")), 0);
    assert_eq!(core.display().reveal.unit_at(0), Some(0));
    core.handle(Cmd::DraftChanged(Document::plain("哈哈")), 100);
    let r = &core.display().reveal;
    assert_eq!(r.shown, 1, "first character stays");
    assert_eq!(r.unit_at(1), Some(100), "the repeat reveals");
    let fx = core.handle(Cmd::Send, 200);
    assert_eq!(fx.replace_draft, Some(Draft::default()));
    assert_eq!(core.history().len(), 1);
    // The editor echoes the cleared draft; the committed line stays.
    core.handle(Cmd::DraftChanged(Document::new()), 210);
    assert_eq!(core.display().doc.plain_text(), "哈哈");
    // New typing replaces it.
    core.handle(Cmd::DraftChanged(Document::plain("嗯")), 300);
    assert_eq!(core.display().doc.plain_text(), "嗯");
}

#[test]
fn recall_walks_sent_lines_and_restores_the_stash() {
    let mut core = core_with(|_| {});
    type_and_send(&mut core, "one", 0);
    type_and_send(&mut core, "two", 10);
    core.handle(Cmd::DraftChanged(Document::plain("draft")), 20);
    let fx = core.handle(Cmd::Recall(-1), 30);
    assert_eq!(fx.replace_draft.unwrap().doc.plain_text(), "two");
    let fx = core.handle(Cmd::Recall(-1), 31);
    assert_eq!(fx.replace_draft.unwrap().doc.plain_text(), "one");
    let fx = core.handle(Cmd::Recall(-1), 32);
    assert_eq!(
        fx.replace_draft.unwrap().doc.plain_text(),
        "one",
        "stays at the oldest"
    );
    core.handle(Cmd::Recall(1), 33);
    let fx = core.handle(Cmd::Recall(1), 34);
    assert_eq!(fx.replace_draft.unwrap().doc.plain_text(), "draft");
}

#[test]
fn expression_cues_switch_portraits_and_shakes_show() {
    let mut core = core_with(|_| {});
    type_and_send(&mut core, "a", 0);
    let fx = core.handle(
        Cmd::CueFired(CueKind::Expression {
            name: "smile".into(),
            intensity: None,
        }),
        10,
    );
    assert!(
        fx.events
            .iter()
            .any(|e| matches!(e, Event::Expression { .. }))
    );
    assert_eq!(
        core.display().portrait,
        None,
        "halo has no portrait variants"
    );
    core.handle(
        Cmd::CueFired(CueKind::Portrait {
            variant: "happy".into(),
        }),
        20,
    );
    assert_eq!(core.display().portrait.as_deref(), Some("happy"));
    core.handle(CmdShake::cmd(), 30);
    assert!(core.display().shake.is_some());
}

struct CmdShake;
impl CmdShake {
    fn cmd() -> Cmd {
        Cmd::CueFired(CueKind::Shake { amp: 4.0, ms: 200 })
    }
}

#[test]
fn skip_reveals_everything_and_clear_blanks() {
    let mut core = core_with(|_| {});
    type_and_send(&mut core, "abc[pause]def", 0);
    core.handle(Cmd::Skip, 5);
    assert_eq!(core.phase(), Some(Phase::Done));
    assert_eq!(core.display().reveal.unit_at(5), Some(5));
    core.handle(Cmd::ClearDisplay, 6);
    assert!(core.display().empty);
    assert_eq!(core.phase(), None);
}

#[test]
fn quick_phrases_send_markup_with_line_meta() {
    let mut core = core_with(|_| {});
    core.handle(Cmd::DraftChanged(Document::plain("keep me")), 0);
    core.handle(Cmd::SendMarkup("[@after=clear delay=100]谢谢！".into()), 1);
    assert_eq!(core.display().doc.plain_text(), "谢谢！");
    assert_eq!(core.draft().plain_text(), "keep me");
}

fn set_mode(core: &mut Core, mode: InputMode, now: Millis) -> Effects {
    let mut c = core.config().clone();
    c.input_mode = mode;
    core.handle(Cmd::SetConfig(Box::new(c)), now)
}

#[test]
fn entering_mirror_keeps_the_playing_line_the_queue_and_the_draft_private() {
    let mut core = core_with(|s| s.playback.queue = QueuePolicy::Queue);
    type_and_send(&mut core, "正在播放的台词", 0);
    type_and_send(&mut core, "排队", 1);
    core.handle(Cmd::DraftChanged(Document::plain("还没检查的草稿")), 2);
    set_mode(&mut core, InputMode::Mirror, 5);
    assert_eq!(core.phase(), Some(Phase::Revealing));
    assert_eq!(core.display().doc.plain_text(), "正在播放的台词");
    assert_eq!(core.queued(), 1);
    // Editing the draft is what puts it on screen.
    core.handle(Cmd::DraftChanged(Document::plain("还没检查的草稿！")), 6);
    assert_eq!(core.display().doc.plain_text(), "还没检查的草稿！");
    assert!(core.display().line.is_none());
}

#[test]
fn an_unseen_draft_sent_in_mirror_plays_like_a_composed_line() {
    let mut core = core_with(|_| {});
    core.handle(Cmd::DraftChanged(Document::plain("带过来的草稿")), 0);
    set_mode(&mut core, InputMode::Mirror, 1);
    assert!(core.display().empty);
    let fx = core.handle(Cmd::Send, 2);
    assert!(
        fx.events
            .iter()
            .any(|e| matches!(e, Event::LineSubmitted(l) if l.doc.plain_text() == "带过来的草稿"))
    );
    assert_eq!(core.phase(), Some(Phase::Revealing));
    assert_eq!(core.history().len(), 1);
}

#[test]
fn leaving_mirror_retires_only_the_uncommitted_draft() {
    let mut core = core_with(|s| s.general.input_mode = InputMode::Mirror);
    core.handle(Cmd::DraftChanged(Document::plain("镜像中")), 0);
    assert!(!core.display().empty);
    set_mode(&mut core, InputMode::Compose, 1);
    assert!(core.display().empty || core.display().exit.is_some());
    assert_eq!(core.draft().plain_text(), "镜像中");

    let mut core = core_with(|s| s.general.input_mode = InputMode::Mirror);
    type_and_send(&mut core, "已发送", 0);
    set_mode(&mut core, InputMode::Compose, 1);
    assert_eq!(core.display().doc.plain_text(), "已发送");
}

#[test]
fn mirror_recall_and_restore_publish_the_editor_contents_without_submitting() {
    let mut core = core_with(|s| s.general.input_mode = InputMode::Mirror);
    type_and_send(&mut core, "上一句", 0);
    core.handle(Cmd::DraftChanged(Document::plain("新草稿")), 1);
    for (direction, expected) in [(-1, "上一句"), (1, "新草稿")] {
        let fx = core.handle(Cmd::Recall(direction), 2);
        assert!(fx.display_changed);
        assert!(
            fx.events
                .iter()
                .all(|e| !matches!(e, Event::LineSubmitted(_)))
        );
        assert_eq!(core.draft().plain_text(), expected);
        assert_eq!(core.display().doc.plain_text(), expected);
        assert!(core.display().line.is_none());
        core.handle(Cmd::DraftChanged(fx.replace_draft.unwrap().doc), 3);
        assert_eq!(core.display().doc.plain_text(), expected);
    }
    assert_eq!(core.history().len(), 1);
}

#[test]
fn recall_restores_line_headers_and_the_stashed_drafts_header() {
    let mut core = core_with(|_| {});
    let original = parse("[@auto=200 after=clear delay=100][b]清屏台词[/b]");
    core.handle(Cmd::DraftMeta(original.meta.clone()), 0);
    core.handle(Cmd::DraftChanged(original.doc.clone()), 0);
    core.handle(Cmd::Send, 1);
    let stashed = parse("[@after=fade delay=500 per=20]暂存草稿");
    core.handle(Cmd::DraftMeta(stashed.meta.clone()), 2);
    core.handle(Cmd::DraftChanged(stashed.doc.clone()), 2);
    for (direction, expected) in [(-1, &original), (1, &stashed), (-1, &original)] {
        let fx = core.handle(Cmd::Recall(direction), 3);
        let replaced = fx.replace_draft.unwrap();
        let source = nanatype_markup::serialize_line(&replaced.doc, &replaced.meta);
        let restored = parse(&source);
        assert_eq!(restored.doc, expected.doc);
        assert_eq!(restored.meta, expected.meta);
        // Same host handoff as App::apply_effects -> reparse.
        core.handle(Cmd::DraftMeta(restored.meta), 4);
        core.handle(Cmd::DraftChanged(restored.doc), 4);
    }
    let fx = core.handle(Cmd::Send, 5);
    assert!(
        fx.events
            .iter()
            .any(|e| matches!(e, Event::LineSubmitted(line) if line.meta == original.meta))
    );
    assert_eq!(core.draft_meta(), Default::default());
}

#[test]
fn mode_round_trips_and_edited_recall_preserve_sends_and_headers() {
    let mut core = core_with(|_| {});
    let original = parse("[@auto=250 after=clear delay=100][b]初稿[/b][pause]尾声");
    core.handle(Cmd::DraftMeta(original.meta.clone()), 0);
    core.handle(Cmd::DraftChanged(original.doc.clone()), 0);
    for (at, mode) in [InputMode::Mirror, InputMode::Compose, InputMode::Mirror]
        .into_iter()
        .enumerate()
    {
        let mut c = core.config().clone();
        c.input_mode = mode;
        core.handle(Cmd::SetConfig(Box::new(c)), at as u64 + 1);
        assert_eq!(core.draft(), &original.doc);
        assert_eq!(core.draft_meta(), original.meta);
        // The carried-over draft stays private until it is edited.
        assert!(core.display().empty || core.display().exit.is_some());
    }
    let fx = core.handle(Cmd::Send, 4);
    assert!(fx.events.iter().any(|e| matches!(e, Event::LineSubmitted(line) if line.doc == original.doc && line.meta == original.meta)));
    assert_eq!(
        fx.events
            .iter()
            .filter(|e| matches!(e, Event::LineSubmitted(_)))
            .count(),
        1
    );
    assert_eq!(core.history().len(), 1);
    assert!(core.draft().is_blank());
    assert!(core.handle(Cmd::Send, 4).events.is_empty());
    core.handle(Cmd::DraftChanged(Document::plain("暂存草稿")), 5);
    core.handle(Cmd::Recall(-1), 6);
    let edited = parse("[i]回调后修改[/i]").doc;
    core.handle(Cmd::DraftChanged(edited.clone()), 7);
    assert_eq!(core.display().doc.as_ref(), &edited);
    assert!(
        core.handle(Cmd::Recall(1), 8).replace_draft.is_none(),
        "editing should leave recall navigation"
    );
    let fx = core.handle(Cmd::Send, 9);
    assert!(fx.events.iter().any(|e| matches!(e, Event::LineSubmitted(line) if line.doc == edited && line.meta == original.meta)));
    assert_eq!(core.history().len(), 2);
    assert!(core.draft().is_blank());
}

#[test]
fn stale_wakes_from_an_older_line_are_ignored() {
    let mut core = core_with(|_| {});
    let fx = type_and_send(&mut core, "aaaa", 0);
    type_and_send(&mut core, "bbbbbbbbbbbbbbbbbbb", 10);
    for w in fx.wakes {
        let out = core.handle(
            Cmd::Wake {
                epoch: w.epoch,
                reason: WakeReason::SegmentEnd,
            },
            w.at_ms,
        );
        assert!(out == Effects::default());
    }
    assert_eq!(core.phase(), Some(Phase::Revealing));
}

#[test]
fn a_page_break_starts_the_next_page_at_the_top() {
    let mut core = core_with(|_| {});
    type_and_send(&mut core, "abc[page]\ndef", 0);
    core.handle(Cmd::Continue, 10);
    assert_eq!(core.phase(), Some(Phase::Gated));
    core.handle(Cmd::Continue, 1_000);
    let (doc, reveal) = core.display().page();
    assert_eq!(doc.plain_text(), "def");
    assert_eq!(reveal.visible_from, 0);
    assert_eq!(reveal.unit_at(0), core.display().reveal.unit_at(3));
    assert_eq!(reveal.unit_at(2), core.display().reveal.unit_at(5));
}

#[test]
fn rebasing_a_reveal_shifts_every_unit_by_the_page_start() {
    let reveal = Reveal {
        visible_from: 3,
        shown: 4,
        segment: Some(SegmentReveal {
            origin_ms: 100,
            start: 2,
            reveal_ms: vec![0, 10, 20, 30, 40].into(),
        }),
        unit_times: None,
        hidden_from: 7,
    };
    let page = reveal.rebased();
    for u in 3..9 {
        assert_eq!(page.unit_at(u - 3), reveal.unit_at(u), "unit {u}");
    }
    let full = Reveal::full(5);
    assert_eq!(full.rebased(), full);
}

#[test]
fn skip_fires_the_expressions_it_jumps_over() {
    let mut core = core_with(|_| {});
    type_and_send(&mut core, "abc[expr=smile]def[pause]gh[expr=sad]i", 0);
    let fx = core.handle(Cmd::Skip, 5);
    let names: Vec<_> = fx
        .fire_now
        .iter()
        .filter_map(|c| match &c.kind {
            CueKind::Expression { name, .. } => Some(name.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(names, ["smile", "sad"]);
}

#[test]
fn cancelled_lines_stop_speaking() {
    let mut core = core_with(|_| {});
    type_and_send(&mut core, "abcdef", 0);
    let fx = core.handle(Cmd::CueFired(CueKind::SpeakingStart), 1);
    assert!(fx.events.contains(&Event::Speaking(true)));
    let again = core.handle(Cmd::CueFired(CueKind::SpeakingStart), 2);
    assert!(again.events.is_empty(), "no repeat while already speaking");
    let fx = core.handle(Cmd::Skip, 3);
    assert!(fx.events.contains(&Event::Speaking(false)));
    let fx = core.handle(Cmd::ClearDisplay, 4);
    assert!(
        !fx.events.contains(&Event::Speaking(false)),
        "already stopped"
    );
}

#[test]
fn typed_line_headers_reach_the_sent_line() {
    let mut core = core_with(|_| {});
    let parsed = parse("[@after=clear delay=100]hi");
    core.handle(Cmd::DraftMeta(parsed.meta.clone()), 0);
    core.handle(Cmd::DraftChanged(parsed.doc), 0);
    let fx = core.handle(Cmd::Send, 1);
    let line = fx
        .events
        .iter()
        .find_map(|e| match e {
            Event::LineStarted(l) => Some(l.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!(line.meta, parsed.meta);
    assert_ne!(line.meta, Default::default());
    // Used once.
    let fx = type_and_send(&mut core, "again", 2);
    assert!(fx.events.iter().any(|e| matches!(
        e,
        Event::LineStarted(l) if l.meta == Default::default()
    )));
}

fn paged_core(overflow: nanatype_model::Overflow) -> Core {
    let mut s = Settings::default();
    s.playback.punctuation_pauses = false;
    let mut caps = skin();
    caps.overflow = overflow;
    caps.overflow_auto_ms = None;
    Core::new(CoreConfig::from(&s), caps)
}

fn started_line(fx: &Effects) -> nanatype_model::LineId {
    fx.events
        .iter()
        .find_map(|e| match e {
            Event::LineStarted(l) => Some(l.id),
            _ => None,
        })
        .unwrap()
}

#[test]
fn a_full_box_turns_the_page_where_the_host_measured_it() {
    let mut core = paged_core(nanatype_model::Overflow::Page);
    let fx = type_and_send(&mut core, "abcdefgh", 0);
    let line = started_line(&fx);
    let other = core.handle(
        Cmd::PageBreaks {
            line: nanatype_model::LineId(line.0 + 100),
            breaks: vec![4],
        },
        10,
    );
    assert!(other.wakes.is_empty(), "another line's breaks are ignored");
    let fx2 = core.handle(
        Cmd::PageBreaks {
            line,
            breaks: vec![4],
        },
        10,
    );
    assert_eq!(fx2.cancel_epochs.len(), fx.cues.len().min(1));
    assert_eq!(core.display().reveal.hidden_from, 4);
    run_until(&mut core, fx2.wakes, 10_000);
    assert_eq!(core.phase(), Some(Phase::Gated));
    assert!(core.display().continue_indicator);
    core.handle(Cmd::Continue, 20_000);
    assert_eq!(core.display().reveal.visible_from, 4);
    assert_eq!(core.display().page().0.plain_text(), "efgh");
}

#[test]
fn page_breaks_need_the_page_overflow() {
    let mut core = paged_core(nanatype_model::Overflow::Scroll);
    let fx = type_and_send(&mut core, "abcdefgh", 0);
    let line = started_line(&fx);
    core.handle(
        Cmd::PageBreaks {
            line,
            breaks: vec![4],
        },
        10,
    );
    assert_eq!(core.display().reveal.hidden_from, 8);
}

fn crayon_core() -> Core {
    Core::new(CoreConfig::from(&Settings::default()), crayon_skin())
}
fn retire_wake(fx: &Effects) -> Wake {
    *fx.wakes
        .iter()
        .find(|w| w.reason == WakeReason::ExitDone)
        .expect("finite retirement deadline")
}
#[test]
fn crayon_replacement_defers_all_new_events_and_cancels_old_cues() {
    let mut core = crayon_core();
    type_and_send(&mut core, "旧台词很长", 1000);
    let old = core.display().line;
    let fx = type_and_send(&mut core, "新[ruby=しん]台词[/ruby]", 1050);
    let wake = retire_wake(&fx);
    assert_eq!(wake.at_ms, 1370);
    assert_eq!(core.display().line, old);
    assert!(core.display().exit.is_some());
    assert!(fx.cues.is_empty());
    assert!(!fx.events.iter().any(|e| matches!(e, Event::LineStarted(_))));
    assert!(!fx.cancel_epochs.is_empty());
    let fx = core.handle(
        Cmd::Wake {
            epoch: wake.epoch,
            reason: wake.reason,
        },
        1370,
    );
    assert_ne!(core.display().line, old);
    assert!(core.display().exit.is_none());
    assert!(fx.events.iter().any(|e| matches!(e, Event::LineStarted(_))));
    assert!(fx.cues.iter().all(|c| c.origin_ms >= 1370));
    assert_eq!(core.display().reveal.unit_at(0), Some(1370));
    let current = core.display().clone();
    core.handle(
        Cmd::Wake {
            epoch: wake.epoch,
            reason: wake.reason,
        },
        1500,
    );
    assert_eq!(
        *core.display(),
        current,
        "stale retirement changed the new line"
    );
}
#[test]
fn crayon_clear_is_idempotent_and_continue_finishes_retirement() {
    let mut core = crayon_core();
    type_and_send(&mut core, "保留到擦完", 1000);
    let fx = core.handle(Cmd::ClearDisplay, 1080);
    let wake = retire_wake(&fx);
    let exit = core.display().exit;
    assert!(!core.display().empty);
    let fx = core.handle(Cmd::ClearDisplay, 1100);
    assert!(fx.wakes.is_empty());
    assert_eq!(core.display().exit, exit);
    core.handle(Cmd::Continue, 1110);
    assert!(core.display().empty);
    core.handle(
        Cmd::Wake {
            epoch: wake.epoch,
            reason: wake.reason,
        },
        wake.at_ms,
    );
    assert!(core.display().empty);
}
#[test]
fn crayon_repeated_replacements_keep_deadline_and_only_start_latest() {
    let mut core = crayon_core();
    type_and_send(&mut core, "第一句", 1000);
    let fx = type_and_send(&mut core, "第二句", 1050);
    let wake = retire_wake(&fx);
    let fx = type_and_send(&mut core, "第三句", 1100);
    assert!(fx.cues.is_empty());
    assert!(fx.wakes.is_empty());
    let fx = core.handle(Cmd::Skip, 1110);
    assert_eq!(core.display().doc.plain_text(), "第三句");
    assert_eq!(
        fx.events
            .iter()
            .filter(|e| matches!(e, Event::LineStarted(_)))
            .count(),
        1
    );
    assert!(
        core.handle(
            Cmd::Wake {
                epoch: wake.epoch,
                reason: wake.reason
            },
            1370
        )
        .events
        .is_empty()
    );
}
#[test]
fn crayon_page_waits_for_erase_and_accessibility_removes_wait() {
    let mut core = crayon_core();
    type_and_send(&mut core, "甲[page]乙", 1000);
    core.handle(Cmd::Continue, 1100); // complete first segment
    let fx = core.handle(Cmd::Continue, 1200);
    let wake = retire_wake(&fx);
    assert_eq!(core.display().reveal.visible_from, 0);
    let fx = core.handle(
        Cmd::Wake {
            epoch: wake.epoch,
            reason: wake.reason,
        },
        1520,
    );
    assert_eq!(core.display().reveal.visible_from, 1);
    assert_eq!(core.display().reveal.unit_at(1), Some(1520));
    assert!(fx.cues.iter().all(|c| c.origin_ms >= 1520));
    core.handle(Cmd::SetReducedMotion(true), 1600);
    assert!(core.handle(Cmd::ClearDisplay, 1610).wakes.is_empty());
    assert!(core.display().empty);
}

#[test]
fn crayon_completion_waits_for_last_glyph_mask_and_after_line_erase() {
    let mut core = crayon_core();
    let fx = type_and_send(&mut core, "字", 1000);
    let wake = *fx
        .wakes
        .iter()
        .find(|w| w.reason == WakeReason::SegmentEnd)
        .unwrap();
    let fx = core.handle(
        Cmd::Wake {
            epoch: wake.epoch,
            reason: wake.reason,
        },
        wake.at_ms,
    );
    assert_eq!(core.phase(), Some(Phase::Settling));
    let tail = fx.wakes[0];
    assert_eq!(tail.reason, WakeReason::Settled);
    assert_eq!(tail.at_ms, 1180);
    let fx = core.handle(
        Cmd::Wake {
            epoch: tail.epoch,
            reason: tail.reason,
        },
        tail.at_ms,
    );
    assert!(
        fx.events
            .iter()
            .any(|e| matches!(e, Event::LineRevealed(_)))
    );
    let mut c = core.config().clone();
    c.playback.after = AfterLine::Clear { delay_ms: 10 };
    core.handle(Cmd::SetConfig(Box::new(c)), 1200);
    let fx = type_and_send(&mut core, "下一句", 1210);
    let retirement = retire_wake(&fx);
    let fx = core.handle(
        Cmd::Wake {
            epoch: retirement.epoch,
            reason: retirement.reason,
        },
        retirement.at_ms,
    );
    assert!(fx.events.iter().any(|e| matches!(e, Event::LineStarted(_))));
}

#[test]
fn crayon_skip_finishes_glyph_entry_and_stale_auto_page_wakes_are_ignored() {
    let mut core = crayon_core();
    type_and_send(&mut core, "旧[page]页", 1000);
    core.handle(Cmd::Continue, 1010);
    core.handle(
        Cmd::Wake {
            epoch: 0,
            reason: WakeReason::AutoContinue,
        },
        1020,
    );
    assert!(core.display().exit.is_none());
    core.handle(Cmd::Skip, 1030);
    assert_eq!(
        core.display().entrance.kind,
        nanatype_model::EntranceKind::None
    );
}

#[test]
fn crayon_queue_does_not_replace_the_line_already_waiting_for_erasure() {
    let mut settings = Settings::default();
    settings.playback.queue = QueuePolicy::Queue;
    settings.history.sync = HistorySync::OnSubmit;
    let mut core = Core::new(CoreConfig::from(&settings), crayon_skin());
    type_and_send(&mut core, "甲", 1000);
    core.handle(Cmd::Skip, 1010);
    let fx = type_and_send(&mut core, "乙", 1100);
    let wake = retire_wake(&fx);
    let fx = type_and_send(&mut core, "丙", 1150);
    assert!(fx.events.iter().any(|e| matches!(e, Event::Queued { .. })));
    assert_eq!(core.history().len(), 1);
    core.handle(
        Cmd::Wake {
            epoch: wake.epoch,
            reason: wake.reason,
        },
        1420,
    );
    assert_eq!(core.display().doc.plain_text(), "乙");
    assert_eq!(core.queued(), 1);
    assert_eq!(core.history().len(), 2);
}
#[test]
fn crayon_mirror_edit_cancels_old_retirement_and_deletes_immediately() {
    let mut settings = Settings::default();
    settings.general.input_mode = InputMode::Mirror;
    let mut core = Core::new(CoreConfig::from(&settings), crayon_skin());
    core.handle(Cmd::DraftChanged(parse("蜡笔文字").doc), 1000);
    let fx = core.handle(Cmd::ClearDisplay, 1100);
    let wake = retire_wake(&fx);
    core.handle(Cmd::DraftChanged(parse("蜡笔").doc), 1110);
    assert!(core.display().exit.is_none());
    assert_eq!(core.display().doc.plain_text(), "蜡笔");
    core.handle(
        Cmd::Wake {
            epoch: wake.epoch,
            reason: wake.reason,
        },
        1420,
    );
    assert_eq!(core.display().doc.plain_text(), "蜡笔");
    assert!(!core.display().empty);
}

#[test]
fn saving_skin_typography_and_dimensions_preserves_playback_progress() {
    let mut core = core_with(|s| s.general.input_mode = InputMode::Compose);
    type_and_send(&mut core, "保留逐字播放进度 Hello NanaType!", 1000);
    let before = core.display().page();
    let before = (before.0.clone(), before.1.clone());
    let phase = core.phase();
    let rev_before = core.display().revision;
    let mut settings = Settings::default();
    settings.playback.punctuation_pauses = false;
    settings.general.characters[0].name = "奈奈".into();
    settings.overlays.display.size = Some([160.0, 96.0]);
    let mut profile = nanatype_settings::SkinPersonalization::default();
    profile
        .surface_mut(nanatype_settings::SURFACE_DISPLAY)
        .text_size = Some(48.0);
    profile
        .surface_mut(nanatype_settings::SURFACE_HISTORY)
        .line_height = Some(2.0);
    settings
        .skin
        .personalizations
        .insert(settings.skin.id.clone(), profile);
    let fx = core.handle(Cmd::SetConfig(Box::new(CoreConfig::from(&settings))), 1010);
    assert!(
        !fx.display_changed,
        "unrelated skin personalization edit must not bump revision"
    );
    let fx = core.handle(Cmd::SetSkin(Box::new(skin())), 1010);
    assert!(
        !fx.display_changed,
        "unchanged SkinCapabilities must not bump revision"
    );
    assert_eq!(core.display().revision, rev_before);
    let after = core.display().page();
    assert_eq!(after.0, before.0);
    assert_eq!(after.1, before.1);
    assert_eq!(core.phase(), phase);
}

#[test]
fn a_line_s_entrance_tags_set_the_display_entrance() {
    use nanatype_model::{Entrance, EntranceKind};
    let mut core = core_with(|s| s.playback.entrance = Some(EntranceKind::Fade));
    type_and_send(&mut core, "[pop=90]你好[/pop]呀", 0);
    assert_eq!(
        core.display().entrance,
        Entrance {
            kind: EntranceKind::Pop,
            ms: 90
        },
        "the line's own tag wins over the setting"
    );
    core.handle(Cmd::Skip, 10);
    assert_eq!(
        core.display().entrance.ms,
        0,
        "skipping still shows it at once"
    );
    core.handle(Cmd::ClearDisplay, 20);
    type_and_send(&mut core, "plain", 30);
    assert_eq!(core.display().entrance.kind, EntranceKind::Fade);
}

/// Deliver the wake `fx` asks for with `reason`, at its time.
fn deliver(core: &mut Core, fx: &Effects, reason: WakeReason) -> (Wake, Effects) {
    let wake = *fx
        .wakes
        .iter()
        .find(|w| w.reason == reason)
        .expect("the wake is scheduled");
    let out = core.handle(
        Cmd::Wake {
            epoch: wake.epoch,
            reason: wake.reason,
        },
        wake.at_ms,
    );
    (wake, out)
}

#[test]
fn a_line_ends_when_its_last_character_has_finished_entering() {
    // halo: a plain 140 ms fade, no entrance material.
    let mut core = core_with(|_| {});
    let fx = type_and_send(&mut core, "ab[pause]cd", 1000);
    let last = core.display().reveal.unit_at(1).unwrap();
    let (wake, fx) = deliver(&mut core, &fx, WakeReason::SegmentEnd);
    assert!(wake.at_ms < last + 140);
    assert_eq!(
        core.phase(),
        Some(Phase::Settling),
        "`b` is still fading in at the pause"
    );
    let (wake, fx) = deliver(&mut core, &fx, WakeReason::Settled);
    assert_eq!(wake.at_ms, last + 140);
    assert_eq!(core.phase(), Some(Phase::Gated));
    assert!(fx.wakes.is_empty());

    let fx = core.handle(Cmd::Continue, 2000);
    let last = core.display().reveal.unit_at(3).unwrap();
    let (_, fx) = deliver(&mut core, &fx, WakeReason::SegmentEnd);
    assert_eq!(core.phase(), Some(Phase::Settling));
    assert!(
        !fx.events
            .iter()
            .any(|e| matches!(e, Event::LineRevealed(_)))
    );
    let (wake, fx) = deliver(&mut core, &fx, WakeReason::Settled);
    assert_eq!(wake.at_ms, last + 140);
    assert_eq!(core.phase(), Some(Phase::Done));
    assert!(
        fx.events
            .iter()
            .any(|e| matches!(e, Event::LineRevealed(_)))
    );
}

#[test]
fn without_an_entrance_a_line_ends_with_its_last_character() {
    let settings: [fn(&mut Settings); 2] = [
        |s| s.playback.reduced_motion = true,
        |s| s.playback.entrance = Some(nanatype_model::EntranceKind::None),
    ];
    for settings in settings {
        let mut core = core_with(settings);
        let fx = type_and_send(&mut core, "ab", 1000);
        deliver(&mut core, &fx, WakeReason::SegmentEnd);
        assert_eq!(core.phase(), Some(Phase::Done));
    }
}

fn submitted(fx: &Effects) -> Vec<&nanatype_model::Line> {
    fx.events
        .iter()
        .filter_map(|e| match e {
            Event::LineSubmitted(line) => Some(line),
            _ => None,
        })
        .collect()
}

#[test]
fn switching_characters_changes_who_the_next_line_is_said_by() {
    let mut core = core_with(|s| {
        s.history.sync = HistorySync::OnSubmit;
        s.general.characters.push(nanatype_settings::Character {
            name: "Two".into(),
            avatar: Some("C:/two.png".into()),
            color: Some(nanatype_model::Rgba8::rgb(255, 0, 0)),
            ..nanatype_settings::Character::default()
        });
    });
    let fx = type_and_send(&mut core, "first", 0);
    assert_eq!(submitted(&fx)[0].speaker.name, "奈奈");
    let mut next = core.config().clone();
    next.active_character = 1;
    core.handle(Cmd::SetConfig(Box::new(next)), 1);
    let fx = type_and_send(&mut core, "second", 2);
    let line = submitted(&fx)[0];
    assert_eq!(line.speaker.name, "Two");
    assert_eq!(line.speaker.avatar.as_deref(), Some("C:/two.png"));
    assert_eq!(
        line.speaker.color,
        Some(nanatype_model::Rgba8::rgb(255, 0, 0))
    );
    assert_eq!(core.display().speaker.name, "Two");
    let authors: Vec<_> = core
        .history()
        .iter()
        .map(|r| r.item.author.clone())
        .collect();
    assert_eq!(authors, ["奈奈", "Two"], "earlier rows keep their speaker");
}

#[test]
fn a_mirrored_draft_follows_the_character_switch() {
    let mut core = core_with(|s| {
        s.general.input_mode = InputMode::Mirror;
        s.general.characters.push(nanatype_settings::Character {
            name: "Two".into(),
            ..Default::default()
        });
    });
    core.handle(Cmd::DraftChanged(parse("hi").doc), 0);
    assert_eq!(core.display().speaker.name, "奈奈");
    let mut next = core.config().clone();
    next.active_character = 1;
    let fx = core.handle(Cmd::SetConfig(Box::new(next)), 1);
    assert!(fx.display_changed);
    assert_eq!(core.display().speaker.name, "Two");
}

#[test]
fn replay_shows_the_last_line_again_without_sending_or_recording_it() {
    let mut core = core_with(|s| s.history.sync = HistorySync::OnSubmit);
    assert!(
        core.handle(Cmd::Replay, 0).events.is_empty(),
        "nothing sent yet"
    );
    let fx = type_and_send(&mut core, "hello", 0);
    let sent = submitted(&fx)[0].clone();
    core.handle(Cmd::ClearDisplay, 1);
    let mut next = core.config().clone();
    next.characters[0].name = "renamed".into();
    core.handle(Cmd::SetConfig(Box::new(next)), 2);
    let fx = core.handle(Cmd::Replay, 3);
    assert!(submitted(&fx).is_empty(), "a replay is not a new line");
    let started = fx
        .events
        .iter()
        .find_map(|e| match e {
            Event::LineStarted(line) => Some(line),
            _ => None,
        })
        .expect("the replay starts on the display");
    assert_ne!(started.id, sent.id);
    assert_eq!(started.doc, sent.doc);
    assert_eq!(started.speaker.name, "奈奈", "said as it was");
    assert_eq!(core.display().line, Some(started.id));
    assert_eq!(core.history().len(), 1);
}

#[test]
fn typing_paced_by_speech_hides_what_the_voice_has_not_reached() {
    let mut core = core_with(|_| {});
    type_and_send(&mut core, "hello world", 0);
    let line = core.display().line.unwrap();
    let fx = core.handle(Cmd::SpeechPaced(line), 0);
    assert!(
        fx.wakes
            .iter()
            .any(|w| w.reason == WakeReason::SpeechTimeout)
    );
    let reveal = &core.display().reveal;
    assert_eq!(reveal.hidden_from, 1, "only the first unit is out");
    assert_eq!(reveal.unit_at(5), None);
    core.handle(Cmd::SpeechReached { line, through: 5 }, 100);
    let reveal = core.display().reveal.clone();
    assert_eq!(reveal.hidden_from, 5);
    assert!(reveal.unit_at(4).is_some_and(|at| at >= 100));
    // Another line's speech changes nothing.
    core.handle(
        Cmd::SpeechReached {
            line: nanatype_model::LineId(line.0 + 99),
            through: 11,
        },
        150,
    );
    assert_eq!(core.display().reveal.hidden_from, 5);
    // The voice is done: the rest types on.
    core.handle(Cmd::SpeechEnded(line), 200);
    assert_eq!(core.display().reveal.hidden_from, 11);
}

#[test]
fn a_line_can_be_said_by_another_character() {
    let mut core = core_with(|s| {
        s.general.characters.push(nanatype_settings::Character {
            name: "Guest".into(),
            avatar: Some("blob:guest".into()),
            ..Default::default()
        });
    });
    let said_by = |fx: &Effects| {
        fx.events.iter().find_map(|e| match e {
            Event::LineSubmitted(line) => Some(line.speaker.name.clone()),
            _ => None,
        })
    };
    // By name (any case), or by number; only that line.
    let parsed = parse("[@speaker=guest]hi");
    core.handle(Cmd::DraftMeta(parsed.meta.clone()), 0);
    core.handle(Cmd::DraftChanged(parsed.doc.clone()), 0);
    let fx = core.handle(Cmd::Send, 0);
    assert_eq!(said_by(&fx).as_deref(), Some("Guest"));
    assert_eq!(core.display().speaker.avatar.as_deref(), Some("blob:guest"));
    let fx = core.handle(Cmd::SendMarkup("[speaker=1]back".into()), 10);
    assert_eq!(said_by(&fx).as_deref(), Some("奈奈"));
    let fx = type_and_send(&mut core, "plain", 20);
    assert_eq!(said_by(&fx).as_deref(), Some("奈奈"));
    // A name not in the list falls back to the active character.
    let fx = core.handle(Cmd::SendMarkup("[speaker=Nobody]x".into()), 30);
    assert_eq!(said_by(&fx).as_deref(), Some("奈奈"));
    let fx = core.handle(Cmd::SendMarkup("[speaker=9]x".into()), 40);
    assert_eq!(said_by(&fx).as_deref(), Some("奈奈"));
}

#[test]
fn typing_over_a_mirrored_quick_phrase_survives_its_fade() {
    let mut core = core_with(|s| {
        s.general.input_mode = InputMode::Mirror;
        s.playback.after = AfterLine::Fade {
            delay_ms: 500,
            per_unit_ms: 0,
        }
    });
    let fx = core.handle(Cmd::SendMarkup("quick".into()), 0);
    let mut wakes = fx.wakes;
    let typed = core.handle(Cmd::DraftChanged(Document::plain("嗯")), 50);
    wakes.extend(typed.wakes);
    run_until(&mut core, wakes, 100_000);
    assert_eq!(core.display().doc.plain_text(), "嗯", "the draft stays");
}

fn chat_item(text: &str, at: u64) -> nanatype_model::HistoryItem {
    nanatype_model::HistoryItem {
        source: nanatype_model::SourceId("blivechat".into()),
        kind: nanatype_model::SourceKind::Chat,
        line: None,
        author: "viewer".into(),
        avatar: None,
        doc: Document::plain(text),
        at,
        uid: Some("42".into()),
        reply: None,
        event: None,
    }
}

#[test]
fn separate_danmaku_routes_external_rows_and_isolates_max_items() {
    let mut settings = Settings::default();
    settings.history.sync = HistorySync::OnSubmit;
    settings.history.max_items = 3;
    settings.history.chat.separate = true;
    let mut core = Core::new(CoreConfig::from(&settings), skin());

    type_and_send(&mut core, "host-1", 0);
    type_and_send(&mut core, "host-2", 1);
    for i in 0..8 {
        let fx = core.handle(
            Cmd::External(ExternalItem::with_meta(
                chat_item(&format!("chat-{i}"), i),
                ExternalMessageMeta {
                    source: nanatype_model::SourceId("blivechat".into()),
                    room: String::new(),
                    id: format!("id-{i}"),
                    kind: ExternalMessageKind::Text,
                },
            )),
            10 + i,
        );
        assert!(!fx.history_changed);
        assert!(fx.danmaku_changed);
    }

    let history_texts: Vec<_> = core
        .history()
        .iter()
        .map(|r| r.doc().plain_text())
        .collect();
    let danmaku_texts: Vec<_> = core
        .danmaku()
        .iter()
        .map(|r| r.doc().plain_text())
        .collect();
    assert_eq!(history_texts, ["host-1", "host-2"]);
    assert_eq!(danmaku_texts, ["chat-5", "chat-6", "chat-7"]);

    // Echo/mod removal works on danmaku rows, and ClearDanmaku clears only danmaku.
    let fx = core.handle(
        Cmd::DeleteExternal(ExternalDelete {
            source: nanatype_model::SourceId("blivechat".into()),
            room: None,
            scope: ExternalDeleteScope::Any,
            ids: vec!["id-6".into()],
        }),
        30,
    );
    assert!(!fx.history_changed);
    assert!(fx.danmaku_changed);
    let danmaku_texts: Vec<_> = core
        .danmaku()
        .iter()
        .map(|r| r.doc().plain_text())
        .collect();
    assert_eq!(danmaku_texts, ["chat-5", "chat-7"]);

    let fx = core.handle(Cmd::ClearDanmaku, 31);
    assert!(fx.danmaku_changed);
    assert!(!fx.history_changed);
    assert!(core.danmaku().is_empty());
    assert_eq!(core.history().len(), 2);
}

#[test]
fn toggling_separate_danmaku_migrates_rows_and_preserves_keys() {
    let mut settings = Settings::default();
    settings.history.sync = HistorySync::OnSubmit;
    settings.history.chat.separate = false;
    let mut core = Core::new(CoreConfig::from(&settings), skin());

    type_and_send(&mut core, "host-1", 0);
    core.handle(Cmd::External(ExternalItem::bare(chat_item("chat-1", 1))), 1);
    let chat_key = core.history().back().unwrap().key;
    type_and_send(&mut core, "host-2", 2);

    // Turning separate ON moves existing viewer rows out of history into danmaku.
    settings.history.chat.separate = true;
    let fx = core.handle(Cmd::SetConfig(Box::new(CoreConfig::from(&settings))), 3);
    assert!(fx.history_changed);
    assert!(fx.danmaku_changed);
    let history_texts: Vec<_> = core
        .history()
        .iter()
        .map(|r| r.doc().plain_text())
        .collect();
    let danmaku_keys: Vec<_> = core.danmaku().iter().map(|r| r.key).collect();
    assert_eq!(history_texts, ["host-1", "host-2"]);
    assert_eq!(danmaku_keys, [chat_key]);

    // Turning separate OFF restores rows sorted by key.
    settings.history.chat.separate = false;
    let fx = core.handle(Cmd::SetConfig(Box::new(CoreConfig::from(&settings))), 4);
    assert!(fx.history_changed);
    assert!(fx.danmaku_changed);
    assert!(core.danmaku().is_empty());
    let history_texts: Vec<_> = core
        .history()
        .iter()
        .map(|r| r.doc().plain_text())
        .collect();
    assert_eq!(history_texts, ["host-1", "chat-1", "host-2"]);
}

#[test]
fn a_loaded_draft_plays_like_compose_and_stays_off_the_mirror_until_edited() {
    for mode in [InputMode::Compose, InputMode::Mirror] {
        let mut core = core_with(|s| {
            s.general.input_mode = mode;
            s.playback.punctuation_pauses = false;
        });
        // Loading the next line does not put it on the display.
        core.handle(Cmd::DraftLoaded(parse("下一句。").doc), 0);
        assert!(core.display().empty, "{mode:?}");
        // Sent as it is, it plays like a composed line.
        let fx = core.handle(Cmd::Send, 10);
        assert_eq!(submitted(&fx).len(), 1, "{mode:?}");
        assert_eq!(core.display().doc.plain_text(), "下一句。");
        assert_eq!(core.playback_status(), PlaybackStatus::Playing, "{mode:?}");
        // The line after it waits off screen too.
        core.handle(Cmd::DraftLoaded(parse("第三句。").doc), 20);
        assert_eq!(core.display().doc.plain_text(), "下一句。", "{mode:?}");
    }
}

#[test]
fn a_loaded_draft_mirrors_once_edited_and_replaces_a_mirrored_one() {
    let mut core = core_with(|s| s.general.input_mode = InputMode::Mirror);
    core.handle(Cmd::DraftLoaded(parse("第一句。").doc), 0);
    assert!(core.display().empty);
    core.handle(Cmd::DraftChanged(parse("第一句！").doc), 10);
    assert_eq!(core.display().doc.plain_text(), "第一句！");
    assert_eq!(core.playback_status(), PlaybackStatus::Mirroring);

    // Another line loaded over the edited one takes it off the screen, so a
    // send cannot commit the wrong text in place.
    core.handle(Cmd::DraftLoaded(parse("第二句。").doc), 20);
    assert_ne!(core.playback_status(), PlaybackStatus::Mirroring);
    let fx = core.handle(Cmd::Send, 30);
    assert_eq!(submitted(&fx)[0].doc.plain_text(), "第二句。");
}

#[test]
fn playback_status_reflects_idle_mirror_playing_paused_and_completed() {
    let mut core = core_with(|_| {});
    assert_eq!(core.playback_status(), PlaybackStatus::Idle);

    type_and_send(&mut core, "abcdef[pause]gh", 0);
    assert_eq!(core.playback_status(), PlaybackStatus::Playing);

    core.handle(Cmd::Continue, 60);
    assert_eq!(core.playback_status(), PlaybackStatus::Paused);

    core.handle(Cmd::Skip, 70);
    assert_eq!(core.playback_status(), PlaybackStatus::Completed);

    core.handle(Cmd::ClearDisplay, 80);
    assert_eq!(core.playback_status(), PlaybackStatus::Idle);

    let mut mirror_core = core_with(|s| s.general.input_mode = InputMode::Mirror);
    assert_eq!(mirror_core.playback_status(), PlaybackStatus::Idle);
    mirror_core.handle(Cmd::DraftChanged(Document::plain("live")), 0);
    assert_eq!(mirror_core.playback_status(), PlaybackStatus::Mirroring);
}

#[test]
fn consecutive_queued_replays_preserve_replay_flags_and_do_not_add_history() {
    for sync in [
        HistorySync::OnSubmit,
        HistorySync::Reveal,
        HistorySync::OnComplete,
    ] {
        let mut core = core_with(|s| {
            s.playback.queue = QueuePolicy::Queue;
            s.history.sync = sync;
        });
        let fx = type_and_send(&mut core, "original line", 0);
        let original = submitted(&fx)[0].clone();
        assert!(!core.display().replay);

        // Queue two replays back-to-back while the original line is still revealing.
        core.handle(Cmd::Replay, 1);
        core.handle(Cmd::Replay, 2);
        assert_eq!(core.queued(), 2);

        // Complete the original line and advance into the first replay.
        core.handle(Cmd::Skip, 3);
        core.handle(Cmd::Continue, 4);
        assert_eq!(core.queued(), 1);
        let first_replay_id = core.display().line.expect("first replay active");
        assert!(core.display().replay, "first replay flagged for {sync:?}");
        assert_eq!(core.replay_of(first_replay_id), Some(original.id));

        // Finish the first replay and advance into the second replay.
        core.handle(Cmd::Skip, 5);
        core.handle(Cmd::Continue, 6);
        assert_eq!(core.queued(), 0);
        let second_replay_id = core.display().line.expect("second replay active");
        assert!(core.display().replay, "second replay flagged for {sync:?}");
        assert_eq!(core.replay_of(second_replay_id), Some(original.id));

        core.handle(Cmd::Skip, 7);
        assert_eq!(
            core.history().len(),
            1,
            "replays must never add history rows for {sync:?}"
        );
    }
}

#[test]
fn replay_while_another_replay_is_revealing_keeps_both_out_of_history() {
    let mut core = core_with(|s| {
        s.playback.queue = QueuePolicy::Queue;
        s.history.sync = HistorySync::OnComplete;
    });
    let fx = type_and_send(&mut core, "hello world", 0);
    let original = submitted(&fx)[0].clone();
    core.handle(Cmd::Skip, 1);
    assert_eq!(core.history().len(), 1);

    // Start first replay, then queue a second replay while the first is still revealing.
    core.handle(Cmd::Replay, 2);
    let first_id = core.display().line.expect("first replay active");
    assert!(core.display().replay);
    core.handle(Cmd::Replay, 3);
    assert_eq!(core.queued(), 1);
    assert_eq!(core.replay_of(first_id), Some(original.id));

    core.handle(Cmd::Skip, 4);
    core.handle(Cmd::Continue, 5);
    let second_id = core.display().line.expect("second replay active");
    assert!(core.display().replay);
    assert_eq!(core.replay_of(second_id), Some(original.id));
    core.handle(Cmd::Skip, 6);
    assert_eq!(core.history().len(), 1);
}

#[test]
fn mirror_slice_reuse_preserves_reveal_and_typing_cues_in_normal_and_scramble_modes() {
    let mut caps = skin();
    caps.typing_sound.enabled = true;
    caps.typing_sound.every_n = 1;
    caps.typing_sound.min_interval_ms = 0;

    // Normal mirror mode.
    let mut settings = Settings::default();
    settings.general.input_mode = InputMode::Mirror;
    settings.sound.typing = true;
    let mut normal = Core::new(CoreConfig::from(&settings), caps.clone());

    let doc1 = parse("Ae\u{301}👩‍💻[ruby=かな]仮名[/ruby]").doc;
    let fx1 = normal.handle(Cmd::DraftChanged(doc1), 100);
    assert_eq!(normal.display().reveal.shown, 0);
    assert_eq!(normal.display().reveal.hidden_from, 5);
    assert_eq!(fx1.cues.len(), 1);
    assert_eq!(fx1.cues[0].cues.len(), 5);

    let doc2 = parse("Ae\u{301}👩‍💻[ruby=かな]仮名[/ruby]\n[b]新[/b]").doc;
    let fx2 = normal.handle(Cmd::DraftChanged(doc2), 200);
    assert_eq!(normal.display().reveal.shown, 5);
    assert_eq!(normal.display().reveal.hidden_from, 6);
    assert_eq!(fx2.cues.len(), 1);
    assert_eq!(fx2.cues[0].cues.len(), 1);
    assert_eq!(fx2.cues[0].cues[0].at_ms, 0);

    // Scramble mirror mode preserves timestamps on retained middle-edit suffix.
    caps.scramble_intro_ms = Some(120);
    let mut scramble = Core::new(CoreConfig::from(&settings), caps);
    let fx_s1 = scramble.handle(Cmd::DraftChanged(Document::plain("AB")), 100);
    assert_eq!(fx_s1.cues[0].cues.len(), 2);
    let prev_times = scramble
        .display()
        .reveal
        .unit_times
        .clone()
        .expect("scramble times");

    let fx_s2 = scramble.handle(Cmd::DraftChanged(Document::plain("A中B")), 300);
    let times2 = scramble
        .display()
        .reveal
        .unit_times
        .as_ref()
        .expect("scramble times");
    assert_eq!(times2.len(), 3);
    assert_eq!(times2[0], prev_times[0]);
    assert_eq!(times2[2], prev_times[1]);
    assert_eq!(times2[1], 300);
    assert_eq!(fx_s2.cues.len(), 1);
    assert_eq!(fx_s2.cues[0].cues.len(), 1);
}

#[test]
fn external_feed_index_stays_bounded_at_cap_and_handles_clears_scopes_and_duplicates() {
    let mut settings = Settings::default();
    settings.history.sync = HistorySync::OnSubmit;
    settings.history.max_items = 200;
    settings.history.chat.separate = true;
    let mut core = Core::new(CoreConfig::from(&settings), skin());

    let local_fx = type_and_send(&mut core, "host", 0);
    assert!(local_fx.history_changed);
    let local_key = core.history()[0].key;
    assert_eq!(core.feed().index_lens(), (0, 0));

    let entry = |source: &str, room: &str, id: &str, kind: ExternalMessageKind, text: &str, at| {
        ExternalItem::with_meta(
            nanatype_model::HistoryItem {
                source: nanatype_model::SourceId(source.into()),
                kind: nanatype_model::SourceKind::Chat,
                line: None,
                author: "viewer".into(),
                avatar: None,
                doc: Document::plain(text),
                at,
                uid: None,
                reply: None,
                event: None,
            },
            ExternalMessageMeta {
                source: nanatype_model::SourceId(source.into()),
                room: room.into(),
                id: id.into(),
                kind,
            },
        )
    };

    // Push 1,000 external messages -> index stays bounded at cap (200).
    for i in 1..=1_000u64 {
        core.handle(
            Cmd::External(entry(
                "blivechat",
                "",
                &format!("ext-{i}"),
                ExternalMessageKind::Text,
                "danmaku",
                i,
            )),
            i,
        );
    }
    assert_eq!(core.history().len(), 1);
    assert_eq!(core.danmaku().len(), 200);
    assert_eq!(core.feed().index_lens(), (200, 200));

    // ClearDanmaku drops index to zero while keeping local anchor.
    let fx_clear = core.handle(Cmd::ClearDanmaku, 1_001);
    assert!(fx_clear.danmaku_changed);
    assert_eq!(core.feed().index_lens(), (0, 0));
    assert_eq!(core.history().len(), 1);

    // Duplicate IDs across eviction: evicting old row preserves newer mapping.
    core.handle(
        Cmd::ExternalBatch(vec![
            entry("twitch", "r", "dup", ExternalMessageKind::Text, "first", 1),
            entry("twitch", "r", "dup", ExternalMessageKind::Text, "second", 2),
        ]),
        1_002,
    );
    let k_old = core.danmaku()[0].key;
    let k_new = core.danmaku()[1].key;
    assert_eq!(core.feed().index_lens(), (2, 1));

    settings.history.max_items = 1;
    core.handle(Cmd::SetConfig(Box::new(CoreConfig::from(&settings))), 1_003);
    assert!(!core.feed().contains_row_index(k_old));
    assert!(core.feed().contains_row_index(k_new));

    // Switch to mixed mode and test room + scope isolation.
    settings.history.chat.separate = false;
    settings.history.max_items = 50;
    core.handle(Cmd::SetConfig(Box::new(CoreConfig::from(&settings))), 1_004);
    core.handle(
        Cmd::ExternalBatch(vec![
            entry(
                "twitch",
                "other_room",
                "dup",
                ExternalMessageKind::Text,
                "keep-room",
                3,
            ),
            entry(
                "blivechat",
                "",
                "sc-1",
                ExternalMessageKind::SuperChat,
                "sc",
                4,
            ),
            entry(
                "blivechat",
                "",
                "sc-1",
                ExternalMessageKind::Text,
                "text-same-id",
                5,
            ),
        ]),
        1_005,
    );

    // Delete only twitch room "r" id "dup": keeps "other_room".
    let fx_del_room = core.handle(
        Cmd::DeleteExternal(ExternalDelete {
            source: nanatype_model::SourceId("twitch".into()),
            room: Some("r".into()),
            scope: ExternalDeleteScope::Any,
            ids: vec!["dup".into()],
        }),
        1_006,
    );
    assert!(fx_del_room.history_changed);
    assert!(!core.feed().contains_row_index(k_new));

    // Delete only SuperChat "sc-1": keeps normal text with id "sc-1".
    core.handle(
        Cmd::DeleteExternal(ExternalDelete {
            source: nanatype_model::SourceId("blivechat".into()),
            room: None,
            scope: ExternalDeleteScope::SuperChatOnly,
            ids: vec!["sc-1".into()],
        }),
        1_007,
    );
    let texts: Vec<_> = core
        .history()
        .iter()
        .map(|r| r.doc().plain_text())
        .collect();
    assert_eq!(texts, ["host", "keep-room", "text-same-id"]);
    assert_eq!(core.history()[0].key, local_key);

    // ClearHistory retires all remaining external mappings.
    core.handle(Cmd::ClearHistory, 1_008);
    assert_eq!(core.feed().index_lens(), (0, 0));
}

#[test]
fn auto_match_rules_dress_sent_lines_only_while_enabled() {
    let rule = nanatype_settings::MatchRule {
        pattern: r"\d+".into(),
        look: "[b]".into(),
        ..Default::default()
    };
    let mut core = core_with(|s| s.text_match.rules.push(rule.clone()));
    let fx = type_and_send(&mut core, "a1", 1000);
    let line = submitted(&fx)[0];
    assert_eq!(nanatype_markup::serialize(&line.doc), "a[b]1[/b]");
    let fx = core.handle(Cmd::SendMarkup("b22".into()), 2000);
    assert_eq!(
        nanatype_markup::serialize(&submitted(&fx)[0].doc),
        "b[b]22[/b]"
    );

    let mut core = core_with(|s| {
        s.text_match.rules.push(rule.clone());
        s.text_match.enabled = false;
    });
    let fx = type_and_send(&mut core, "a1", 1000);
    assert_eq!(nanatype_markup::serialize(&submitted(&fx)[0].doc), "a1");
}

#[test]
fn migrated_sensitive_words_keep_symbol_width_and_word_matching() {
    let mut settings: Settings = serde_json::from_value(serde_json::json!({
        "text_match": {
            "alert_words": ["敏感", "ＡＢＣ", "ass"],
            "skip_symbols": true
        }
    }))
    .unwrap();
    assert!(settings.sanitize_text_match());
    let rules = crate::config::text_rules(&settings);
    assert_eq!(rules.alerts("很敏 * 感"), ["敏 * 感"]);
    assert_eq!(rules.alerts("ＡＢＣ!"), ["ＡＢＣ"]);
    assert!(rules.alerts("a classic pass").is_empty());
    assert_eq!(rules.alerts("an ASS."), ["ASS"]);
}
