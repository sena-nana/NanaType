//! In-place Quick Settings card inside the Input Workbench.

use nana_ui::ButtonKind;
use nana_ui::icons_tabler as ti;
use nana_ui::runtime::view::{AnyView, IntoView, segmented_option, widget};
use nana_ui::runtime::{Activate, Button, SegmentedControl, SegmentedOptionChosen, Stack, Text};
use nana_ui_core::{AlignSpec, ControlSize, LengthSpec, RadiusTier, SemanticColorRole};
use nanatype_core::Cmd;
use nanatype_settings::{CloseAction, InputMode, InputPresence};

use super::Ui;
use super::top_bar::overlay_card_shell_with_footer;
use crate::msg::{Msg, WindowMsg};
use crate::ui::InputPopupPanel;
use crate::ui::kit::{self, gap, inset};
use crate::ui::settings::controls;
use crate::windows::WindowKind;

fn quick_row(label: String, control: AnyView) -> AnyView {
    widget(
        Stack::row(0.0)
            .gap_step(gap::step::CONTROL)
            .padding_step(inset::step::CARD, inset::step::CHIP_Y)
            .align(AlignSpec::Center)
            .wrap(true)
            .width(LengthSpec::Fill),
    )
    .children((
        widget(Text::new(label).style(kit::Type::Label.style())),
        widget(Stack::spacer()),
        control,
    ))
    .into_any()
}

fn input_mode_control(ui: Ui) -> AnyView {
    let opts = [
        (InputMode::Compose, "mode-compose-short"),
        (InputMode::Mirror, "mode-mirror-short"),
        (InputMode::Script, "mode-script-short"),
    ]
    .into_iter()
    .map(|(mode, key)| {
        segmented_option(ui.now_t(key))
            .selected(move || ui.settings.with(|s| s.general.input_mode == mode))
            .on_cx(move |_, _: &SegmentedOptionChosen, cx| {
                cx.dispatch_program_all(controls::edit(move |s| s.general.input_mode = mode));
                if mode == InputMode::Script {
                    cx.dispatch_program_all(Msg::Window(WindowMsg::Show(WindowKind::Script)));
                }
            })
            .into_any()
    })
    .collect::<Vec<_>>();
    widget(
        SegmentedControl::new()
            .size(ControlSize::Small)
            .label(ui.now_t("general-mode")),
    )
    .key("input-quick-mode")
    .children(opts)
    .into_any()
}

fn presence_control(ui: Ui) -> AnyView {
    controls::segmented(
        ui,
        controls::select_keys(
            ui,
            &[
                ("resident", "general-presence-resident"),
                ("summon", "general-presence-summon"),
            ],
        ),
        |s| match s.general.input_presence {
            InputPresence::Resident => "resident".into(),
            InputPresence::Summon => "summon".into(),
        },
        |s, v| {
            s.general.input_presence = if v == "summon" {
                InputPresence::Summon
            } else {
                InputPresence::Resident
            };
        },
    )
}

fn close_action_control(ui: Ui) -> AnyView {
    controls::segmented(
        ui,
        controls::select_keys(
            ui,
            &[
                ("ask", "close-action-ask"),
                ("tray", "close-action-tray"),
                ("quit", "close-action-quit"),
            ],
        ),
        |s| match s.general.close_action {
            CloseAction::Ask => "ask".into(),
            CloseAction::MinimizeToTray => "tray".into(),
            CloseAction::Quit => "quit".into(),
        },
        |s, v| {
            s.general.close_action = match v {
                "tray" => CloseAction::MinimizeToTray,
                "quit" => CloseAction::Quit,
                _ => CloseAction::Ask,
            };
        },
    )
}

/// Scrollable Quick Settings overlay card (`InputOverlayPanel::QuickSettings`).
pub(super) fn card(ui: Ui) -> AnyView {
    let playback_actions = widget(
        Stack::row(0.0)
            .gap_step(gap::step::TIGHT)
            .wrap(true),
    )
    .children((
        widget(
            Button::new(ui.now_t("output-sample"))
                .icon(ti::PLAYER_PLAY)
                .kind(ButtonKind::Subtle)
                .size(ControlSize::Small),
        )
        .key("input-quick-sample")
        .on_cx(|_, _: &Activate, cx| cx.dispatch_program_all(Msg::PlaySample)),
        widget(
            Button::new(ui.now_t("hotkeys-replay"))
                .icon(ti::REPEAT)
                .kind(ButtonKind::Subtle)
                .size(ControlSize::Small),
        )
        .key("input-quick-replay")
        .on_cx(|_, _: &Activate, cx| cx.dispatch_program_all(Msg::Core(Cmd::Replay))),
        widget(
            Button::new(ui.now_t("hotkeys-clear"))
                .icon(ti::TRASH)
                .kind(ButtonKind::Subtle)
                .size(ControlSize::Small),
        )
        .key("input-quick-clear")
        .on_cx(|_, _: &Activate, cx| cx.dispatch_program_all(Msg::Core(Cmd::ClearDisplay))),
    ))
    .into_any();

    let speed_slider = controls::slider(
        ui,
        (0.25, 3.0, 0.05),
        "×",
        |s| f64::from(1.0 / s.playback.speed_scale.max(0.01)),
        |s, v| s.playback.speed_scale = (1.0 / v.max(0.01)) as f32,
    );
    let volume_slider = controls::percent(
        ui,
        |s| f64::from(s.sound.master),
        |s, v| s.sound.master = v as f32,
    );
    let keystroke_switch = controls::switch(
        ui,
        |s| s.sound.keystroke,
        |s, v| s.sound.keystroke = v,
    );

    let main_card = widget(kit::card_frame(RadiusTier::Lg).width(LengthSpec::Fill)).children(
        kit::divided(vec![
            quick_row(ui.now_t("general-mode"), input_mode_control(ui)),
            quick_row(ui.now_t("wb-quick-playback"), playback_actions),
            quick_row(ui.now_t("playback-speed"), speed_slider),
            quick_row(ui.now_t("playback-volume"), volume_slider),
            quick_row(ui.now_t("playback-keystroke"), keystroke_switch),
            quick_row(ui.now_t("general-presence"), presence_control(ui)),
            quick_row(ui.now_t("wb-close-action"), close_action_control(ui)),
        ]),
    );

    let playbook_btn = widget(
        Button::new(ui.now_t("wb-playbook"))
            .icon(ti::COMPASS)
            .kind(ButtonKind::Subtle)
            .size(ControlSize::Small),
    )
    .key("input-quick-playbook")
    .on_cx(move |_, _: &Activate, cx| {
        ui.input_popup.set(InputPopupPanel::Playbook);
        cx.dispatch_program_all(Msg::Window(WindowMsg::SetInputPopup(
            InputPopupPanel::Playbook,
        )));
    });

    let onboarding_btn = widget(
        Button::new(ui.now_t("wb-reopen-onboarding"))
            .icon(ti::SPARKLES)
            .kind(ButtonKind::Subtle)
            .size(ControlSize::Small),
    )
    .key("input-quick-reopen-onboarding")
    .on_cx(move |_, _: &Activate, cx| {
        ui.onboard_step.set(0);
        ui.input_popup.set(InputPopupPanel::None);
        cx.dispatch_program_all(controls::edit(|s| {
            s.general.onboarding_done = false;
            s.general.onboarding_step = 0;
        }));
        cx.dispatch_program_all(Msg::Window(WindowMsg::SetInputPopup(
            InputPopupPanel::None,
        )));
    });

    let mut quit_b = Button::new(ui.now_t("tray-hint-quit"))
        .icon(ti::POWER)
        .kind(ButtonKind::Subtle)
        .size(ControlSize::Small);
    quit_b.style.foreground = Some(SemanticColorRole::Danger);
    let quit_btn = widget(quit_b)
        .key("input-quick-quit")
        .on_cx(|_, _: &Activate, cx| cx.dispatch_program_all(Msg::Quit));

    let full_settings_btn = widget(
        Button::new(ui.now_t("wb-open-full-settings"))
            .icon(ti::EXTERNAL_LINK)
            .kind(ButtonKind::Primary)
            .size(ControlSize::Small),
    )
    .key("input-quick-open-settings")
    .on_cx(move |_, _: &Activate, cx| {
        ui.input_popup.set(InputPopupPanel::None);
        cx.dispatch_program_all(Msg::Window(WindowMsg::SetInputPopup(InputPopupPanel::None)));
        cx.dispatch_program_all(Msg::Window(WindowMsg::OpenSettings));
    });

    let footer_actions = widget(
        Stack::row(0.0)
            .gap_step(gap::step::TIGHT)
            .wrap(true)
            .width(LengthSpec::Fill),
    )
    .children((
        playbook_btn,
        onboarding_btn,
        widget(Stack::spacer()),
        quit_btn,
        full_settings_btn,
    ))
    .into_any();

    let body = main_card.into_any();

    overlay_card_shell_with_footer(
        ui,
        "input-overlay-quick-settings",
        ui.now_t("wb-quick-settings-title"),
        body,
        Some(footer_actions),
    )
}
