//! The history and separate-danmaku cards. Both components remain in the
//! stack while their windows are hidden, so the card is also the way back
//! to a visible window.

use super::*;
use crate::msg::{Msg, SettingsMsg, WindowMsg};
use crate::ui::settings::{DanmakuHistoryTab, SettingsRoute};
use crate::windows::OverlayId;

fn capsule_shell(trigger: AnyView) -> AnyView {
    widget(Stack::row(0.0).with_layout(|l| {
        l.min_width = Some(LengthSpec::Px(0.0));
        l.max_width = Some(LengthSpec::Fill);
        l.pointer_events = Some(PointerEventsSpec::Auto);
    }))
    .children(trigger)
    .into_any()
}

/// Always present: history is always in use, and hiding its window must not
/// remove the card that can show it again.
pub(super) fn history_capsule(ui: Ui, compact: bool) -> AnyView {
    let label = ui.now_t("window-history");
    let face = move || Face {
        glyph: ti::MESSAGES,
        tone: if ui.chrome.settings.with(|s| s.overlays.history.visible) {
            Tone::Accent
        } else {
            Tone::Off
        },
        text: ui.now_t("window-history"),
    };
    let active = move || super::super::popup::is_panel_active(ui, InputPopupPanel::History);
    let trigger = capsule(
        ui,
        "input-card-history".into(),
        label,
        compact,
        face,
        active,
        None,
        move || vec![InputPopupPanel::History.toggled(ui).show_msg()],
    );
    capsule_shell(trigger)
}

/// Present while the separate danmaku component is enabled, regardless of
/// whether its window is currently visible.
pub(super) fn danmaku_capsule(ui: Ui, compact: bool) -> AnyView {
    let label = ui.now_t("window-danmaku");
    let face = move || Face {
        glyph: ti::BROADCAST,
        tone: if ui.chrome.settings.with(|s| s.overlays.danmaku.visible) {
            Tone::Accent
        } else {
            Tone::Off
        },
        text: ui.now_t("window-danmaku"),
    };
    let active = move || super::super::popup::is_panel_active(ui, InputPopupPanel::Danmaku);
    let trigger = capsule(
        ui,
        "input-card-danmaku".into(),
        label,
        compact,
        face,
        active,
        None,
        move || vec![InputPopupPanel::Danmaku.toggled(ui).show_msg()],
    );
    widget(Stack::row(0.0).with_layout(|l| {
        l.min_width = Some(LengthSpec::Px(0.0));
        l.max_width = Some(LengthSpec::Fill);
        l.pointer_events = Some(PointerEventsSpec::Auto);
    }))
    .visible(move || ui.chrome.settings.with(|s| s.history.chat.separate))
    .children(trigger)
    .into_any()
}

fn overlay_switches(ui: Ui, target: OverlayId, prefix: &'static str) -> AnyView {
    let window_target = target.clone();
    let window_read = target.clone();
    let output_target = target.clone();
    let output_read = target.clone();
    let lock_target = target.clone();
    let lock_read = target;
    let output_label = ui.now_t(if cfg!(target_os = "macos") {
        "output-syphon"
    } else {
        "output-spout"
    });
    widget(kit::card_frame(RadiusTier::Lg).width(LengthSpec::Fill))
        .children(kit::rows(vec![
            kit::switch_row(
                ui.now_t("cards-window"),
                format!("{prefix}-window"),
                move || {
                    ui.chrome
                        .settings
                        .with(|s| window_read.window_config(s).is_some_and(|w| w.visible))
                },
                move |visible| {
                    Msg::Settings(SettingsMsg::SetOverlayVisible {
                        target: window_target.clone(),
                        visible: visible,
                    })
                },
            ),
            kit::switch_row(
                output_label,
                format!("{prefix}-output"),
                move || {
                    ui.chrome
                        .settings
                        .with(|s| output_read.output(s).is_some_and(|o| o.enabled))
                },
                move |enabled| {
                    Msg::Settings(SettingsMsg::SetOutputEnabled {
                        target: output_target.clone(),
                        enabled,
                    })
                },
            ),
            kit::switch_row(
                ui.now_t("overlay-menu-lock"),
                format!("{prefix}-lock"),
                move || {
                    ui.chrome.settings.with(|s| {
                        lock_read
                            .window_config(s)
                            .is_some_and(|w| w.lock == nanatype_settings::Lock::Locked)
                    })
                },
                move |locked| {
                    Msg::Settings(SettingsMsg::SetOverlayLock {
                        target: lock_target.clone(),
                        lock: if locked {
                            nanatype_settings::Lock::Locked
                        } else {
                            nanatype_settings::Lock::Interactive
                        },
                    })
                },
            ),
        ]))
        .into_any()
}

fn clear_row(
    ui: Ui,
    key: &'static str,
    label_key: &'static str,
    confirm_key: &'static str,
    empty: impl Fn() -> bool + Send + Sync + 'static,
    msg: impl Fn() -> Msg + Send + 'static,
) -> AnyView {
    let label = ui.now_t(label_key);
    let button_label = label.clone();
    let clear = kit::confirm(
        *ui,
        ui.now_t(confirm_key),
        label.clone(),
        move |armed| {
            let mut button = IconButton::new(ti::TRASH, button_label.clone())
                .size(ControlSize::Small)
                .with_tooltip(button_label.clone());
            button.disabled = empty();
            widget(button)
                .key(key)
                .bind(move |button: &mut IconButton| {
                    button.disabled = empty();
                })
                .on(move |_: &Activate| armed.set(true))
                .into_any()
        },
        msg,
    );
    kit::row_text(label, None, clear).into_any()
}

fn open_history_settings() -> Msg {
    Msg::Window(WindowMsg::SettingsTarget {
        route: SettingsRoute::DanmakuHistory(DanmakuHistoryTab::History),
        advanced: false,
    })
}

/// The history component's full card.
pub(in crate::ui::input) fn history_card(ui: Ui) -> AnyView {
    let display_options =
        widget(kit::card_frame(RadiusTier::Lg).width(LengthSpec::Fill)).children(kit::rows(vec![
            kit::switch_row(
                ui.now_t("history-avatar"),
                "input-history-card-avatar",
                move || ui.chrome.settings.with(|s| s.history.show_avatar),
                |v| Msg::Settings(SettingsMsg::SetHistoryAvatar(v)),
            ),
            kit::switch_row(
                ui.now_t("history-name"),
                "input-history-card-name",
                move || ui.chrome.settings.with(|s| s.history.show_name),
                |v| Msg::Settings(SettingsMsg::SetHistoryName(v)),
            ),
            kit::switch_row(
                ui.now_t("history-time"),
                "input-history-card-time",
                move || ui.chrome.settings.with(|s| s.history.show_time),
                |v| Msg::Settings(SettingsMsg::SetHistoryTime(v)),
            ),
            clear_row(
                ui,
                "input-history-card-clear",
                "history-clear",
                "history-clear-confirm",
                move || ui.history.rows_raw.with(|rows| rows.is_empty()),
                || Msg::Core(nanatype_core::Cmd::ClearHistory),
            ),
        ]));
    let body = widget(
        Stack::column(0.0)
            .gap_step(gap::step::CONTROL)
            .width(LengthSpec::Fill),
    )
    .key("input-history-card")
    .children((
        overlay_switches(ui, OverlayId::History, "input-history-card"),
        display_options,
    ))
    .into_any();
    let head = super::super::top_bar::CardHead::new(ti::MESSAGES, ui.now_t("window-history"))
        .settings(
            "input-history-open-settings",
            ui.now_t("cards-history-settings"),
            open_history_settings,
        );
    super::super::top_bar::overlay_card_shell("input-overlay-history", head, body)
}

/// The separate danmaku component's full card.
pub(in crate::ui::input) fn danmaku_card(ui: Ui) -> AnyView {
    let actions =
        widget(kit::card_frame(RadiusTier::Lg).width(LengthSpec::Fill)).children(clear_row(
            ui,
            "input-danmaku-card-clear",
            "danmaku-clear",
            "danmaku-clear-confirm",
            move || ui.danmaku.rows_raw.with(|rows| rows.is_empty()),
            || Msg::Core(nanatype_core::Cmd::ClearDanmaku),
        ));
    let body = widget(
        Stack::column(0.0)
            .gap_step(gap::step::CONTROL)
            .width(LengthSpec::Fill),
    )
    .key("input-danmaku-card")
    .children((
        overlay_switches(ui, OverlayId::Danmaku, "input-danmaku-card"),
        actions,
    ))
    .into_any();
    let head = super::super::top_bar::CardHead::new(ti::BROADCAST, ui.now_t("window-danmaku"))
        .settings(
            "input-danmaku-open-settings",
            ui.now_t("cards-history-settings"),
            open_history_settings,
        );
    super::super::top_bar::overlay_card_shell("input-overlay-danmaku", head, body)
}
