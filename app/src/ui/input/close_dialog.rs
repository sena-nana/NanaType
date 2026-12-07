//! In-window close confirmation modal (`ui.close_prompt_open`) built on NanaUI's [`ConfirmDialog`].

use std::sync::Arc;

use nana_ui::ButtonKind;
use nana_ui::icons_tabler as ti;
use nana_ui::runtime::view::{AnyView, IntoView, signal, widget};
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

    let tray_btn = widget(
        Button::new(initial.tray)
            .icon(ti::PIN)
            .kind(ButtonKind::Primary)
            .size(ControlSize::Small),
    )
    .key("input-close-tray")
    .bind(move |b: &mut Button| {
        let next = crate::ui::close_prompt_copy(ui).tray;
        if b.label != next {
            b.label = next;
        }
    });

    let quit_btn = widget(
        Button::new(initial.quit)
            .icon(ti::POWER)
            .kind(ButtonKind::Subtle)
            .size(ControlSize::Small),
    )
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
        .secondary(tray_btn)
        .confirm(quit_btn)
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
        .open(move || ui.close_prompt_open.get())
        .on_cx(move |_, intent: &ConfirmIntent, cx| match intent {
            ConfirmIntent::Cancel => {
                remember.set(false);
                cx.dispatch_program_all(Msg::Window(WindowMsg::CancelClose));
            }
            ConfirmIntent::Secondary => {
                let save = remember.get_untracked();
                remember.set(false);
                cx.dispatch_program_all(Msg::Window(WindowMsg::ConfirmClose {
                    quit: false,
                    remember: save,
                }));
            }
            ConfirmIntent::Confirm { .. } => {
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
