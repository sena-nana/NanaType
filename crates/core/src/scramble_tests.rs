use super::*;
use nanatype_markup::parse;
use nanatype_model::{Entrance, EntranceKind};
use nanatype_playback::WakeReason;
use nanatype_settings::{InputMode, Settings};
use std::sync::Arc;

fn scramble_skin() -> SkinCapabilities {
    SkinCapabilities {
        default_entrance: Entrance {
            kind: EntranceKind::Fade,
            ms: 185,
        },
        exit_ms: Some(400),
        scramble_intro_ms: Some(140),
        scramble_flash_ms: 45,
        ..SkinCapabilities::default()
    }
}

#[test]
fn mirror_retains_unedited_units_and_inflight_timestamps() {
    let mut settings = Settings::default();
    settings.general.input_mode = InputMode::Mirror;
    let mut core = Core::new(CoreConfig::from(&settings), scramble_skin());
    core.handle(Cmd::DraftChanged(parse("AB中文CD").doc), 1000);
    let before = core.display().reveal.unit_times.clone().unwrap();
    core.handle(Cmd::DraftChanged(parse("AB学文CD").doc), 1020);
    let after = core.display().reveal.unit_times.clone().unwrap();
    for i in [0, 1, 3, 4, 5] {
        assert_eq!(after[i], before[i]);
    }
    assert_eq!(after[2], 1020);
    core.handle(Cmd::DraftChanged(parse("AB学文CDD").doc), 1040);
    let next = core.display().reveal.unit_times.as_ref().unwrap();
    assert_eq!(&next[..6], after.as_ref());
    assert_eq!(next[6], 1040);
    assert_eq!(core.display().doc.plain_text(), "AB学文CDD");
    core.handle(Cmd::DraftChanged(parse("ABD").doc), 1060);
    assert_eq!(core.display().doc.plain_text(), "ABD");
}

#[test]
fn retirement_is_finite_and_respects_motion_settings() {
    let skin = scramble_skin();
    for (advanced, reduced) in [(true, false), (false, false), (true, true)] {
        let mut settings = Settings::default();
        settings.skin.advanced_effects = advanced;
        settings.playback.reduced_motion = reduced;
        let mut core = Core::new(CoreConfig::from(&settings), skin.clone());
        core.handle(Cmd::SendMarkup("中文 ML".into()), 1000);
        core.handle(Cmd::Skip, 2000);
        let fx = core.handle(Cmd::ClearDisplay, 3000);
        let wake = fx.wakes.iter().find(|w| w.reason == WakeReason::ExitDone);
        assert_eq!(wake.is_some(), advanced && !reduced);
        if let Some(w) = wake {
            assert_eq!(w.at_ms, 3400);
            core.handle(
                Cmd::Wake {
                    epoch: w.epoch,
                    reason: w.reason,
                },
                w.at_ms,
            );
        }
        assert!(core.display().empty);
    }
}

#[test]
fn unified_unit_times_round_trip_through_display_view() {
    let mut view = DisplayView::empty(nanatype_model::Entrance {
        kind: nanatype_model::EntranceKind::None,
        ms: 0,
    });
    view.reveal.unit_times = Some(Arc::from([1000u64, 1020, 1040]));
    let value = serde_json::to_value(&view).unwrap();
    let restored: DisplayView = serde_json::from_value(value).unwrap();
    assert_eq!(view, restored);
}

#[test]
fn scramble_intro_adds_configured_flash_duration() {
    let mut settings = Settings::default();
    settings.skin.advanced_effects = true;
    settings.playback.reduced_motion = false;
    let mut skin = scramble_skin();
    skin.default_entrance = Entrance {
        kind: EntranceKind::Fade,
        ms: 100,
    };
    skin.scramble_intro_ms = Some(140);
    skin.scramble_flash_ms = 65;

    let mut core = Core::new(CoreConfig::from(&settings), skin);
    let fx = core.handle(Cmd::SendMarkup("A".into()), 1000);
    let seg_end = fx
        .wakes
        .iter()
        .find(|w| w.reason == WakeReason::SegmentEnd)
        .expect("scramble schedules SegmentEnd wake");
    let fx2 = core.handle(
        Cmd::Wake {
            epoch: seg_end.epoch,
            reason: seg_end.reason,
        },
        seg_end.at_ms,
    );
    let settled = fx2
        .wakes
        .iter()
        .find(|w| w.reason == WakeReason::Settled)
        .expect("scramble intro schedules Settled wake");
    assert_eq!(settled.at_ms, 1000 + 140 + 65);
}
