//! Small building blocks shared across forms.

use nana_ui::ButtonKind;
use nana_ui::runtime::view::{
    AnyView, IntoView, Signal, entity_ref, focus_first_in, node_ref, on_mount, signal, when, widget,
};
use nana_ui::runtime::{Activate, Button, Stack};
use nana_ui_core::ControlSize;
use nana_ui_core::{AlignSpec, LengthSpec, SemanticColorRole};
use nana_ui_platform::KeyState;
use std::sync::{Arc, Mutex};

use super::Stage;
use super::kit::{Type, field, gap};

pub fn hint(text: String) -> AnyView {
    Type::Caption.view(text)
}

/// A [`confirm`] whose initial trigger is a small icon button.
pub fn confirm_icon<M: Send + 'static>(
    ui: Stage,
    glyph: nana_ui::runtime::Icon,
    label: String,
    question: String,
    ok_label: String,
    msg: impl Fn() -> M + Send + 'static,
) -> AnyView {
    confirm(
        ui,
        question,
        ok_label,
        move |armed| {
            widget(super::kit::icon_button_small(glyph, label, true))
                .on(move |_: &Activate| armed.set(true))
                .into_any()
        },
        msg,
    )
}

/// A destructive action asked twice: `trigger` arms it, then the question
/// shows with Cancel and a danger button that sends `msg`.
///
/// Arming hides the trigger the focus was on, so the cancel button takes
/// focus first to avoid accidental confirmation: Esc backs out cleanly, and
/// backing out hands focus back to the trigger.
pub fn confirm<M: Send + 'static>(
    ui: Stage,
    question: String,
    ok_label: String,
    trigger: impl FnOnce(Signal<bool>) -> AnyView + Send + 'static,
    msg: impl Fn() -> M + Send + 'static,
) -> AnyView {
    let armed = signal(false);
    // Whether it was armed since it mounted, so the trigger takes the focus
    // back only from the question, not when the page opens.
    let returning = signal(false);
    let (trigger_ref, cancel_ref) = (node_ref(), node_ref());
    // Both halves are built once and kept: the one not shown waits out of
    // the tree, so the other is in it (and can take the focus) at once.
    let trigger = Mutex::new(Some(trigger));
    let msg = Arc::new(Mutex::new(msg));
    let question_row = move || {
        let (cancel, ok) = (entity_ref::<Button>(), entity_ref::<Button>());
        on_mount(move |cx| {
            for button in [cancel.get(), ok.get()].into_iter().flatten() {
                let _ = cx.on_key(button, move |key| {
                    let esc = key.state == KeyState::Pressed && key.physical.0.as_ref() == "Escape";
                    if esc {
                        armed.set(false);
                    }
                    esc
                });
            }
        });
        let msg = msg.clone();
        // The question takes a line of its own, at most a field wide, and
        // wraps there, the buttons under it: on one line it pushed the
        // row's label into a column a character wide.
        widget(
            Stack::column(0.0)
                .gap_step(gap::step::TIGHT)
                .with_layout(|l| {
                    l.max_width = Some(LengthSpec::Px(field::MD));
                    l.min_width = Some(LengthSpec::Px(0.0));
                }),
        )
        .children((
            widget({
                let mut st = Type::Small.style();
                Arc::make_mut(&mut st.layout).min_width = Some(LengthSpec::Px(0.0));
                nana_ui::runtime::Text::new(question.clone())
                    .style(st)
                    .color(SemanticColorRole::Warning)
            }),
            widget(
                Stack::row(0.0)
                    .gap_step(gap::step::CONTROL)
                    .align(AlignSpec::Center)
                    .wrap(true),
            )
            .children((
                widget(
                    Button::new(ui.now_t("common-cancel"))
                        .kind(ButtonKind::Ghost)
                        .size(ControlSize::Small),
                )
                .key("confirm-cancel")
                .entity_ref(cancel)
                .node_ref(cancel_ref)
                .on(move |_: &Activate| armed.set(false)),
                widget(
                    Button::new(ok_label.clone())
                        .kind(ButtonKind::Danger)
                        .size(ControlSize::Small),
                )
                .key("confirm-danger")
                .entity_ref(ok)
                .on_cx(move |_, _: &Activate, cx| {
                    armed.set(false);
                    let msg = msg.lock().unwrap_or_else(|e| e.into_inner());
                    cx.dispatch_program_all(msg());
                }),
            )),
        ))
    };
    widget(Stack::row(0.0).align(AlignSpec::Center))
        .children((
            when(armed, question_row)
                .otherwise(move || {
                    let trigger = trigger
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .take()
                        .map(|trigger| trigger(armed));
                    widget(Stack::row(0.0).align(AlignSpec::Center))
                        .node_ref(trigger_ref)
                        .children(trigger)
                })
                .keep_alive()
                // The block's column is full width by default: in a
                // settings row's control slot it took the whole row and
                // squeezed the label to a character a line.
                .css(nana_ui::runtime::view::css! { width: auto; }),
            // Nothing to see: each branch only moves the focus as it mounts.
            when(armed, move || {
                returning.set(true);
                focus_first_in(cancel_ref);
                widget(Stack::row(0.0))
            })
            .otherwise(move || {
                if returning.get_untracked() {
                    focus_first_in(trigger_ref);
                }
                widget(Stack::row(0.0))
            })
            .visible(false),
        ))
        .into_any()
}
