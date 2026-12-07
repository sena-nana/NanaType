//! In-place Quick Settings card inside the Input Workbench.

use nana_ui::ButtonKind;
use nana_ui::icons_tabler as ti;
use nana_ui::runtime::view::{AnyView, IntoView, widget};
use nana_ui::runtime::{Activate, Button, Stack};
use nana_ui_core::{ControlSize, LengthSpec, RadiusTier};
use nanatype_core::Cmd;

use super::Ui;
use super::top_bar::overlay_card_shell_with_footer;
use crate::msg::{Msg, WindowMsg};
use crate::ui::InputPopupPanel;
use crate::ui::kit::{self, Type, gap, icon, inset};
use crate::ui::settings::controls;

/// Opacity range bounds (percentage) for the Input window slider.
const OPACITY_MIN_PCT: f64 = nanatype_settings::INPUT_OPACITY.0 as f64 * 100.0;
const OPACITY_MAX_PCT: f64 = nanatype_settings::INPUT_OPACITY.1 as f64 * 100.0;

fn quick_row(label: String, control: AnyView) -> AnyView {
    kit::row_text(label, None, control).into_any()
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
                .kind(ButtonKind::Ghost)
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
    let opacity_slider = controls::percent_range(
        ui,
        OPACITY_MIN_PCT,
        OPACITY_MAX_PCT,
        |s| f64::from(s.general.input_opacity),
        |s, v| s.general.input_opacity = v as f32,
    );
    let edge_snap_switch = controls::switch(
        ui,
        |s| s.general.input_edge_snap,
        |s, v| s.general.input_edge_snap = v,
    );

    let main_card = widget(kit::card_frame(RadiusTier::Lg).width(LengthSpec::Fill)).children(
        kit::divided(vec![
            quick_row(ui.now_t("playback-speed"), speed_slider),
            quick_row(ui.now_t("playback-volume"), volume_slider),
            quick_row(ui.now_t("playback-keystroke"), keystroke_switch),
            quick_row(ui.now_t("general-input-opacity"), opacity_slider),
            quick_row(ui.now_t("general-input-edge-snap"), edge_snap_switch),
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
        InputPopupPanel::Playbook.show(ui, cx);
    });

    let cheatsheet_btn = widget(
        Button::new(ui.now_t("tb-cheatsheet"))
            .icon(ti::HELP)
            .kind(ButtonKind::Subtle)
            .size(ControlSize::Small),
    )
    .key("input-quick-cheatsheet")
    .on_cx(move |_, _: &Activate, cx| {
        InputPopupPanel::CheatSheet.show(ui, cx);
    });

    let reopen_onboarding_btn = widget(
        Button::new(ui.now_t("about-setup-guide"))
            .icon(ti::SPARKLES)
            .kind(ButtonKind::Subtle)
            .size(ControlSize::Small),
    )
    .key("input-quick-reopen-onboarding")
    .on_cx(move |_, _: &Activate, cx| {
        ui.onboard_step.set(0);
        ui.onboard_completed.set(0);
        InputPopupPanel::None.show(ui, cx);
        cx.dispatch_program_all(controls::edit(|s| {
            s.general.onboarding_done = false;
            s.general.onboarding_step = 0;
            s.overlays.display.visible = true;
        }));
    });

    let full_settings_btn = widget(
        Button::new(ui.now_t("wb-open-full-settings"))
            .icon(ti::EXTERNAL_LINK)
            .icon_size(icon::SM)
            .kind(ButtonKind::Ghost)
            .size(ControlSize::Small),
    )
    .key("input-quick-open-settings")
    .on_cx(move |_, _: &Activate, cx| {
        InputPopupPanel::None.show(ui, cx);
        cx.dispatch_program_all(Msg::Window(WindowMsg::OpenSettings));
    });

    let help_card = widget(kit::card_frame(RadiusTier::Lg).width(LengthSpec::Fill)).children(
        widget(
            Stack::column(0.0)
                .gap_step(gap::step::TIGHT)
                .padding_step(inset::step::BAR_X, inset::step::BAR_Y)
                .width(LengthSpec::Fill),
        )
        .children((
            Type::Overline.view(ui.now_t("wb-quick-help")),
            widget(
                Stack::row(0.0)
                    .gap_step(gap::step::TIGHT)
                    .wrap(true)
                    .width(LengthSpec::Fill),
            )
            .children((playbook_btn, cheatsheet_btn, reopen_onboarding_btn)),
        )),
    );

    let footer_actions = widget(
        Stack::row(0.0)
            .gap_step(gap::step::CONTROL)
            .wrap(true)
            .width(LengthSpec::Fill),
    )
    .children((widget(Stack::spacer()), full_settings_btn))
    .into_any();

    let body = widget(
        Stack::column(0.0)
            .gap_step(gap::step::CONTROL)
            .width(LengthSpec::Fill),
    )
    .children((main_card, help_card))
    .into_any();

    overlay_card_shell_with_footer("input-overlay-quick-settings", body, Some(footer_actions))
}
