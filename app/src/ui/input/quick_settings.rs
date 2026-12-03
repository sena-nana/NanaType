//! In-place Quick Settings card inside the Input Workbench.

use nana_ui::ButtonKind;
use nana_ui::icons_tabler as ti;
use nana_ui::runtime::view::{AnyView, IntoView, widget};
use nana_ui::runtime::{Activate, Button, Stack, Switch, Text, ToggleChanged};
use nana_ui_core::{AlignSpec, ControlSize, LengthSpec, RadiusTier};
use nanatype_core::Cmd;

use super::Ui;
use super::top_bar::overlay_card_shell_with_footer;
use crate::msg::{Msg, WindowMsg};
use crate::ui::InputPopupPanel;
use crate::ui::kit::{self, gap, inset};
use crate::ui::settings::controls;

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

/// Scrollable Quick Settings overlay card (`InputPopupPanel::QuickSettings`).
pub(super) fn card(ui: Ui) -> AnyView {
    let playback_actions = widget(
        Stack::row(0.0)
            .gap_step(gap::step::TIGHT)
            .wrap(true),
    )
    .children((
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
    let preview_label = ui.now_t("input-skin-preview");
    let preview_initial = ui
        .settings
        .with_untracked(|s| s.general.input_skin_preview);
    let skin_preview_switch = widget(Switch::new("", preview_initial).accessible_name(preview_label.clone()))
        .key("input-quick-skin-preview")
        .bind(move |s: &mut Switch| {
            s.checked = ui.settings.with(|cfg| cfg.general.input_skin_preview);
        })
        .on_cx(|_, e: &ToggleChanged, cx| {
            let v = e.checked;
            cx.dispatch_program_all(controls::edit(move |s| s.general.input_skin_preview = v));
        })
        .into_any();

    let main_card = widget(kit::card_frame(RadiusTier::Lg).width(LengthSpec::Fill)).children(
        kit::divided(vec![
            quick_row(ui.now_t("playback-speed"), speed_slider),
            quick_row(ui.now_t("playback-volume"), volume_slider),
            quick_row(ui.now_t("playback-keystroke"), keystroke_switch),
            quick_row(preview_label, skin_preview_switch),
            quick_row(ui.now_t("wb-quick-playback"), playback_actions),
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

    let cheatsheet_btn = widget(
        Button::new(ui.now_t("tb-cheatsheet"))
            .icon(ti::HELP)
            .kind(ButtonKind::Subtle)
            .size(ControlSize::Small),
    )
    .key("input-quick-cheatsheet")
    .on_cx(move |_, _: &Activate, cx| {
        ui.input_popup.set(InputPopupPanel::CheatSheet);
        cx.dispatch_program_all(Msg::Window(WindowMsg::SetInputPopup(
            InputPopupPanel::CheatSheet,
        )));
    });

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
        cheatsheet_btn,
        widget(Stack::spacer()),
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
