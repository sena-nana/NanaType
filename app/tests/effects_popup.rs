//! Effects controls mount only the rows in the scroll viewport.
mod common;

use std::{sync::Arc, time::Instant};

use nana_ui_devtools::agent::RuntimeAgentSession;
use nanatype::{
    i18n::Locale,
    msg::{EditorMsg, Msg, Tool},
    ui::{InputPopupPanel, Ui, input},
};
use nanatype_model::{Inline, Marker};

fn fixture() -> (Ui, RuntimeAgentSession) {
    let ui = Ui::new(
        Arc::new(common::compact_settings()),
        common::skin("nanatype.halo"),
        Locale::ZhCn,
    );
    // Short enough that the list scrolls, tall enough for the card head
    // and a row of controls under it.
    let mut session = common::session()
        .themed(false)
        .mount(640, 330, move || input::input_window(ui));
    common::settle(&mut session);
    (ui, session)
}

fn button(session: &RuntimeAgentSession, label: &str) -> Option<u64> {
    session
        .accessibility_dump()
        .iter()
        .find(|n| n.role == "button" && n.label.as_deref() == Some(label))
        .map(|n| n.id)
}

#[test]
fn effects_mount_visible_rows_and_keep_insert_search_and_fold_behavior() {
    let (ui, mut session) = fixture();
    ui.input.popup.set(InputPopupPanel::Effects);
    common::settle(&mut session);
    assert!(button(&session, "250ms").is_some());
    // The final group's heading is outside this short viewport and stays unmounted.
    assert!(common::maybe_keyed(&session, "input-controls-group-4").is_none());
    session
        .click_node(button(&session, "250ms").unwrap())
        .unwrap();
    assert!(common::take_msgs(&mut session).iter().any(|msg| matches!(
        msg,
        Msg::Editor(EditorMsg::Tool(Tool::Insert(Inline::Marker(
            Marker::Wait { ms: 250 }
        ))))
    )));
    assert_eq!(ui.input.popup.get_untracked(), InputPopupPanel::Effects);

    ui.input.dock.set(u8::MAX);
    common::settle(&mut session);
    assert!(button(&session, "250ms").is_none());
    let search = common::keyed(&session, "input-controls-search");
    session.click_node(search.id).unwrap();
    session.type_text("  WAIT  ").unwrap();
    common::settle(&mut session);
    assert!(
        button(&session, "250ms").is_some(),
        "search reveals folded matches"
    );
    assert!(common::maybe_keyed(&session, "input-controls-group-4").is_none());
    assert_eq!(ui.input.dock.get_untracked(), u8::MAX);
}

#[test]
fn scrolling_reaches_the_last_control_and_search_works_from_the_bottom() {
    let (ui, mut session) = fixture();
    ui.input.popup.set(InputPopupPanel::Effects);
    common::settle(&mut session);
    let reset = ui.now_t("tb-speed-reset");
    let mut clicked = false;
    for _ in 0..20 {
        let port = common::keyed(&session, "input-controls-scroll").bounds;
        if let Some(node) = session.accessibility_dump().iter().find(|n| {
            n.role == "button"
                && n.label.as_deref() == Some(reset.as_str())
                && n.bounds.y >= port.y
                && n.bounds.y + n.bounds.height <= port.y + port.height
        }) {
            session.click_node(node.id).unwrap();
            clicked = true;
            break;
        }
        session
            .scroll_by(
                port.x + port.width / 2.0,
                port.y + port.height / 2.0,
                0.0,
                -80.0,
            )
            .unwrap();
        common::settle(&mut session);
    }
    assert!(clicked, "last control must be reachable by scrolling");
    assert!(common::take_msgs(&mut session).iter().any(|msg| matches!(
        msg,
        Msg::Editor(EditorMsg::Tool(Tool::Pace(nanatype_model::Pace::Inherit)))
    )));
    let search = common::keyed(&session, "input-controls-search");
    session.click_node(search.id).unwrap();
    session.type_text("[rainbow]").unwrap();
    common::settle(&mut session);
    let rainbow = ui.now_t("tb-effect-rainbow");
    assert!(button(&session, &rainbow).is_some());
    session
        .click_node(button(&session, &rainbow).unwrap())
        .unwrap();
    assert!(common::take_msgs(&mut session).iter().any(|msg| matches!(
        msg,
        Msg::Editor(EditorMsg::Tool(Tool::Effect(effect)))
            if effect.kind == nanatype_model::ContinuousKind::Rainbow
    )));
    ui.input.popup.set(InputPopupPanel::None);
    common::settle(&mut session);
    ui.input.popup.set(InputPopupPanel::Effects);
    common::settle(&mut session);
    assert!(
        button(&session, &rainbow).is_some(),
        "reopening retains the search"
    );
}

#[test]
#[ignore = "manual timing comparison, run with --ignored --nocapture"]
fn effects_popup_timings() {
    for folded in [0, 31] {
        let (ui, mut session) = fixture();
        ui.input.dock.set(folded);
        for panel in [
            InputPopupPanel::Effects,
            InputPopupPanel::None,
            InputPopupPanel::Effects,
            InputPopupPanel::None,
            InputPopupPanel::Effects,
        ] {
            let start = Instant::now();
            ui.input.popup.set(panel);
            session.flush().unwrap();
            let flush = start.elapsed();
            common::settle(&mut session);
            eprintln!(
                "folded={folded} panel={panel:?} flush={flush:?} settled={:?}",
                start.elapsed()
            );
        }
    }
}
