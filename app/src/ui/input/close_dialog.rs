//! In-window close confirmation card shown when `ui.close_prompt_open` is true.

use nana_ui::ButtonKind;
use nana_ui::icons_tabler as ti;
use nana_ui::runtime::view::{AnyView, IntoView, dynamic, signal, widget};
use nana_ui::runtime::{Activate, Button, Checkbox, Stack, Text, ToggleChanged};
use nana_ui_core::{AlignSpec, ControlSize, JustifySpec, LengthSpec, RadiusTier, SemanticColorRole};

use super::Ui;
use crate::msg::{Msg, WindowMsg};
use crate::ui::kit::{self, Type, gap, inset};

/// Maximum width of the centered close confirmation dialog card.
const DIALOG_MAX_W: f32 = 440.0;

/// Modal in-window confirmation dialog for `CloseAction::Ask`.
pub(super) fn card(ui: Ui) -> AnyView {
    dynamic(
        move || (ui.close_prompt_open.get(), ui.locale.get()),
        move |(open, _)| {
            if !*open {
                return widget(Stack::row(0.0)).into_any();
            }
            let copy = crate::ui::close_prompt_copy(ui);
            let remember = signal(false);

            let title = widget(Text::new(copy.title).style(Type::Title.style()));
            let body = widget(Type::Lead.text(copy.body));
            let remember_box = widget(Checkbox::new(copy.remember, false))
                .key("input-close-remember")
                .on(move |e: &ToggleChanged| remember.set(e.checked));

            let cancel_btn = widget(
                Button::new(copy.cancel)
                    .kind(ButtonKind::Ghost)
                    .size(ControlSize::Small),
            )
            .key("input-close-cancel")
            .on_cx(|_, _: &Activate, cx| {
                cx.dispatch_program_all(Msg::Window(WindowMsg::CancelClose));
            });

            let tray_btn = widget(
                Button::new(copy.tray)
                    .icon(ti::PIN)
                    .kind(ButtonKind::Subtle)
                    .size(ControlSize::Small),
            )
            .key("input-close-tray")
            .on_cx(move |_, _: &Activate, cx| {
                cx.dispatch_program_all(Msg::Window(WindowMsg::ConfirmClose {
                    quit: false,
                    remember: remember.get_untracked(),
                }));
            });

            let quit_btn = widget(
                Button::new(copy.quit)
                    .icon(ti::POWER)
                    .kind(ButtonKind::Primary)
                    .size(ControlSize::Small),
            )
            .key("input-close-quit")
            .on_cx(move |_, _: &Activate, cx| {
                cx.dispatch_program_all(Msg::Window(WindowMsg::ConfirmClose {
                    quit: true,
                    remember: remember.get_untracked(),
                }));
            });

            let buttons = widget(
                Stack::row(0.0)
                    .gap_step(gap::step::CONTROL)
                    .wrap(true)
                    .justify(JustifySpec::SpaceBetween)
                    .align(AlignSpec::Center)
                    .width(LengthSpec::Fill),
            )
            .children((
                cancel_btn,
                widget(
                    Stack::row(0.0)
                        .gap_step(gap::step::CONTROL)
                        .wrap(true)
                        .align(AlignSpec::Center),
                )
                .children((tray_btn, quit_btn)),
            ));

            let dialog_card = widget(
                kit::card_frame(RadiusTier::Lg)
                    .gap_step(gap::step::CONTROL)
                    .padding_step(inset::step::CARD, inset::step::CARD)
                    .width(LengthSpec::Fill)
                    .with_layout(|l| {
                        l.min_width = Some(LengthSpec::Px(0.0));
                        l.max_width = Some(LengthSpec::Px(DIALOG_MAX_W));
                    }),
            )
            .key("input-close-dialog")
            .children((title, body, remember_box, buttons));

            widget(
                Stack::fill_column(0.0)
                    .padding_step(inset::step::CARD, inset::step::PANEL)
                    .align(AlignSpec::Center)
                    .justify(JustifySpec::Center)
                    .surface(SemanticColorRole::Background),
            )
            .children(dialog_card)
            .into_any()
        },
    )
    .into_any()
}
