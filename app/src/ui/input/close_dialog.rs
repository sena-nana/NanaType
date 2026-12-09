//! In-window close confirmation modal (`ui.input.close_prompt_open`) built on NanaUI's [`ConfirmDialog`].

use std::sync::Arc;

use nana_ui::ButtonKind;
use nana_ui::icons_tabler as ti;
use nana_ui::runtime::view::{AnyView, IntoView, entity_ref, signal, widget};
use nana_ui::runtime::{
    Button, Checkbox, ConfirmDialog, ConfirmIntent, DialogCloseRequested, ToggleChanged,
};
use nana_ui_core::{ControlSize, DialogSize};

use super::Ui;
use crate::msg::{Msg, WindowMsg};

/// Modal in-window confirmation dialog for `CloseAction::Ask`.
/// Must be mounted directly under an [`nana_ui::runtime::OverlayHost`].
pub(super) fn dialog(ui: Ui) -> AnyView {
    let remember = signal(false);
    let initial = crate::ui::close_prompt_copy(ui);

    let remember_box = widget(Checkbox::new(initial.remember.clone(), false))
        .key("input-close-remember")
        .bind(move |c: &mut Checkbox| {
            let next = crate::ui::close_prompt_copy(ui).remember;
            if c.label != next {
                c.label = next;
            }
            let checked = remember.get();
            if c.checked != checked {
                c.checked = checked;
            }
        })
        .on(move |e: &ToggleChanged| remember.set(e.checked));

    let cancel_btn = widget(
        Button::new(initial.cancel)
            .kind(ButtonKind::Ghost)
            .size(ControlSize::Small),
    )
    .key("input-close-cancel")
    .bind(move |b: &mut Button| {
        let next = crate::ui::close_prompt_copy(ui).cancel;
        if b.label != next {
            b.label = next;
        }
    });

    let tray_ref = entity_ref::<Button>();

    let tray_btn = widget(
        Button::new(initial.tray)
            .icon(ti::PIN)
            .kind(ButtonKind::Primary)
            .size(ControlSize::Small),
    )
    .entity_ref(tray_ref)
    .key("input-close-tray")
    .bind(move |b: &mut Button| {
        let next = crate::ui::close_prompt_copy(ui).tray;
        if b.label != next {
            b.label = next;
        }
    });

    let quit_btn = widget(crate::ui::kit::soft_danger_button(initial.quit).icon(ti::POWER))
        .key("input-close-quit")
        .bind(move |b: &mut Button| {
            let next = crate::ui::close_prompt_copy(ui).quit;
            if b.label != next {
                b.label = next;
            }
        });

    widget(ConfirmDialog::new(initial.title, initial.body).size(DialogSize::Compact))
        .key("input-close-dialog")
        .body(remember_box)
        .cancel(cancel_btn)
        .secondary(quit_btn)
        .confirm(tray_btn)
        .initial_focus_on(tray_ref)
        .bind(move |d: &mut ConfirmDialog| {
            let copy = crate::ui::close_prompt_copy(ui);
            let title: Arc<str> = copy.title.into();
            let message: Arc<str> = copy.body.into();
            if d.title != title {
                d.title = title;
            }
            if d.message != message {
                d.message = message;
            }
        })
        .open(move || ui.input.close_prompt_open.get())
        .on_cx(move |_, intent: &ConfirmIntent, cx| match intent {
            ConfirmIntent::Cancel => {
                remember.set(false);
                cx.dispatch_program_all(Msg::Window(WindowMsg::CancelClose));
            }
            ConfirmIntent::Confirm { .. } => {
                let save = remember.get_untracked();
                remember.set(false);
                cx.dispatch_program_all(Msg::Window(WindowMsg::ConfirmClose {
                    quit: false,
                    remember: save,
                }));
            }
            ConfirmIntent::Secondary => {
                let save = remember.get_untracked();
                remember.set(false);
                cx.dispatch_program_all(Msg::Window(WindowMsg::ConfirmClose {
                    quit: true,
                    remember: save,
                }));
            }
        })
        .on_cx(move |_, _: &DialogCloseRequested, cx| {
            remember.set(false);
            cx.dispatch_program_all(Msg::Window(WindowMsg::CancelClose));
        })
        .into_any()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::Locale;
    use nana_ui::runtime::{DocumentId, OverlayHost, RuntimeDocument};
    use nana_ui_devtools::agent::RuntimeAgentSession;
    use nanatype_settings::Settings;

    fn click_key(session: &mut RuntimeAgentSession, key: &str) -> Vec<Msg> {
        let node = session
            .accessibility_dump()
            .into_iter()
            .find(|n| {
                n.agent_path
                    .as_deref()
                    .is_some_and(|p| p.rsplit('/').next() == Some(key))
            })
            .unwrap_or_else(|| panic!("missing {key}"));
        session
            .click_xy(
                node.bounds.x + node.bounds.width / 2.0,
                node.bounds.y + node.bounds.height / 2.0,
            )
            .unwrap();
        session.flush().unwrap();
        session
            .document_mut()
            .context_mut()
            .take_program_messages()
            .into_iter()
            .filter_map(|m| m.downcast::<Msg>().ok().map(|b| *b))
            .collect()
    }

    #[test]
    fn close_dialog_makes_tray_the_primary_default_and_maps_quit_to_secondary() {
        let skin = nanatype_theme::SkinRegistry::new(None, env!("CARGO_PKG_VERSION"))
            .load(nanatype_theme::DEFAULT_SKIN)
            .unwrap()
            .skin;
        let ui = Ui::new(Arc::new(Settings::default()), skin, Locale::ZhCn);
        ui.input.close_prompt_open.set(true);

        let id = DocumentId::new(1).unwrap();
        let mut doc = RuntimeDocument::new(id);
        doc.context_mut()
            .set_theme_tokens(crate::ui::kit::theme::compile(false))
            .unwrap();
        doc.context_mut()
            .mount_view_root(id, move || {
                nana_ui::runtime::view::widget(OverlayHost::new()).children(dialog(ui))
            })
            .unwrap();
        let mut session = RuntimeAgentSession::new(doc, 480, 560).unwrap();
        for _ in 0..3 {
            session.flush().unwrap();
        }

        let focused = session.accessibility_dump().into_iter().find(|n| n.focused);
        assert!(
            focused
                .as_ref()
                .and_then(|n| n.agent_path.as_deref())
                .is_some_and(|p| p.rsplit('/').next() == Some("input-close-tray")),
            "expected initial focus on tray button, got {focused:?}"
        );

        let msgs = click_key(&mut session, "input-close-tray");
        assert!(
            msgs.iter()
                .any(|m| matches!(m, Msg::Window(WindowMsg::ConfirmClose { quit: false, .. }))),
            "tray button must confirm hide-to-tray"
        );

        ui.input.close_prompt_open.set(true);
        for _ in 0..3 {
            session.flush().unwrap();
        }
        let msgs = click_key(&mut session, "input-close-quit");
        assert!(
            msgs.iter()
                .any(|m| matches!(m, Msg::Window(WindowMsg::ConfirmClose { quit: true, .. }))),
            "quit button must trigger quit"
        );
    }
}
