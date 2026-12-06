//! Shared operator controls; interim text stays outside the streamed draft.
use crate::msg::{Msg, SpeechMsg};
use crate::ui::{
    Ui,
    kit::{Type, gap},
    settings::controls::*,
};
use nana_ui::runtime::view::{AnyView, IntoView, widget};
use nana_ui::runtime::{Stack, Text};
use nana_ui_core::LengthSpec;
use nanatype_settings::SpeechMode;
use std::sync::Arc;

pub(crate) fn mode(ui: Ui) -> AnyView {
    segmented(
        ui,
        select_keys(
            ui,
            &[
                ("manual", "speech-mode-manual"),
                ("auto", "speech-mode-auto"),
            ],
        ),
        |s| {
            if s.speech.mode == SpeechMode::Auto {
                "auto".into()
            } else {
                "manual".into()
            }
        },
        |s, v| {
            s.speech.mode = if v == "auto" {
                SpeechMode::Auto
            } else {
                SpeechMode::Manual
            }
        },
    )
}
/// Whether there is a status to show: listening, or an error to read.
pub(crate) fn has_status(ui: Ui) -> bool {
    ui.speech.with(|s| s.phase.active() || s.error.is_some())
}
/// The input window's status bar: [`status_text`] on the bar inset, shown
/// while [`has_status`] holds.
pub(crate) fn status(ui: Ui) -> AnyView {
    widget(
        Stack::column(0.0)
            .gap_step(gap::step::TIGHT)
            .padding_step(
                crate::ui::kit::inset::step::BAR_X,
                crate::ui::kit::inset::step::BAR_Y,
            )
            .width(LengthSpec::Fill),
    )
    .visible(move || has_status(ui))
    .children(status_text(ui))
    .into_any()
}
/// The phase and the interim text, as one caption without its own inset.
pub(crate) fn status_text(ui: Ui) -> AnyView {
    let mut t = Type::Caption.text("");
    crate::ui::kit::wrap_anywhere(&mut t.style);
    {
        let l = Arc::make_mut(&mut t.style.layout);
        l.min_width = Some(LengthSpec::Px(0.0));
        l.width = Some(LengthSpec::Fill);
    }
    widget(t)
        .bind(move |text: &mut Text| {
            let state = ui.speech.get();
            let mut value = state.status(ui);
            if !state.partial.is_empty() {
                value.push_str(" · ");
                value.extend(state.partial.chars().take(120));
            }
            if text.value != value {
                text.value = value;
            }
        })
        .into_any()
}
/// Resume button shown only when speech recognition is paused or errored.
pub(crate) fn resume_only_action(ui: Ui) -> AnyView {
    widget(Stack::row(0.0))
        .visible(move || {
            ui.speech.with(|s| {
                s.phase.active()
                    && matches!(
                        s.phase,
                        nanatype_speech::controller::Phase::Paused
                            | nanatype_speech::controller::Phase::Error
                    )
            })
        })
        .children(button(ui, "speech-resume", || Msg::Speech(SpeechMsg::Resume)))
        .into_any()
}
