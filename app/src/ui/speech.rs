//! Shared operator controls; interim text stays outside the streamed draft.
use crate::msg::{Msg, SpeechMsg, WindowMsg};
use crate::ui::{
    Ui,
    kit::{Type, gap},
    settings::controls::*,
};
use nana_ui::icons_tabler as ti;
use nana_ui::runtime::view::{AnyView, IntoView, dynamic, widget};
use nana_ui::runtime::{Activate, IconButton, Stack, Text};
use nana_ui_core::{AlignSpec, ControlSize, LengthSpec, SemanticColorRole};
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
        |v| {
            crate::msg::SettingsMsg::SetSpeechMode(if v == "auto" {
                SpeechMode::Auto
            } else {
                SpeechMode::Manual
            })
        },
    )
}
/// Whether there is a status to show: listening, or an error to read.
pub(crate) fn has_status(ui: Ui) -> bool {
    ui.media
        .speech
        .with(|s| s.phase.active() || s.error.is_some())
}
/// The input window's status bar: [`status_text`] + contextual actions on the
/// bar inset, shown while [`has_status`] holds.
pub(crate) fn status(ui: Ui) -> AnyView {
    let actions = dynamic(
        move || {
            (
                ui.chrome.locale.get(),
                ui.media
                    .speech
                    .with(|s| (s.phase, s.error.is_some(), s.web_bridge_url.is_some())),
            )
        },
        move |(_, (phase, has_error, has_web))| {
            use nanatype_speech::controller::Phase;
            let mut items: Vec<AnyView> = Vec::new();
            if *phase == Phase::Paused {
                items.push(button(ui, "speech-resume", || {
                    Msg::Speech(SpeechMsg::Resume)
                }));
            }
            if *has_error || *phase == Phase::Error {
                items.push(button(ui, "speech-retry", || {
                    Msg::Speech(SpeechMsg::Resume)
                }));
                items.push(button(ui, "speech-settings", || {
                    Msg::Window(WindowMsg::SettingsTarget {
                        route: crate::ui::settings::SettingsRoute::AssetsVoice(
                            crate::ui::settings::AssetsVoiceTab::Voice,
                        ),
                        advanced: false,
                    })
                }));
            }
            if *has_web {
                items.push(button(ui, "speech-web-open", || {
                    Msg::Speech(SpeechMsg::OpenWebBridge)
                }));
            }
            if phase.active() {
                items.push(
                    widget(
                        IconButton::new(ti::PLAYER_STOP, ui.now_t("speech-stop"))
                            .size(ControlSize::Small)
                            .with_tooltip(ui.now_t("speech-stop")),
                    )
                    .on_cx(|_, _: &Activate, cx| {
                        cx.dispatch_program_all(Msg::Speech(SpeechMsg::Toggle));
                    })
                    .into_any(),
                );
            }
            widget(
                Stack::row(0.0)
                    .gap_step(gap::step::TIGHT)
                    .wrap(true)
                    .align(AlignSpec::Center),
            )
            .children(items)
            .into_any()
        },
    );
    widget(
        Stack::row(0.0)
            .wrap(true)
            .gap_step(gap::step::CONTROL)
            .align(AlignSpec::Center)
            .padding_step(
                crate::ui::kit::inset::step::BAR_X,
                crate::ui::kit::inset::step::BAR_Y,
            )
            .width(LengthSpec::Fill),
    )
    .visible(move || has_status(ui))
    .children((status_text(ui), actions))
    .into_any()
}
/// The phase and the interim text, as one caption without its own inset.
pub(crate) fn status_text(ui: Ui) -> AnyView {
    let mut t = Type::Caption.text("");
    crate::ui::kit::wrap_anywhere(&mut t.style);
    {
        let l = Arc::make_mut(&mut t.style.layout);
        l.min_width = Some(LengthSpec::Px(crate::ui::kit::field::XS));
        l.flex_grow = Some(1.0);
        l.flex_shrink = Some(1.0);
    }
    widget(t)
        .bind(move |text: &mut Text| {
            let state = ui.media.speech.get();
            let role = if state.error.is_some()
                || state.phase == nanatype_speech::controller::Phase::Error
            {
                SemanticColorRole::Danger
            } else if state.phase == nanatype_speech::controller::Phase::Paused {
                SemanticColorRole::Warning
            } else {
                SemanticColorRole::AccentOnSoft
            };
            text.style.set_foreground(Some(role));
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
            ui.media.speech.with(|s| {
                s.phase.active()
                    && matches!(
                        s.phase,
                        nanatype_speech::controller::Phase::Paused
                            | nanatype_speech::controller::Phase::Error
                    )
            })
        })
        .children(button(ui, "speech-resume", || {
            Msg::Speech(SpeechMsg::Resume)
        }))
        .into_any()
}
