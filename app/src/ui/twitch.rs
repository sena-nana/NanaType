//! Twitch: the channel to read, the device-code sign-in and sending.
use super::Ui;
use super::danmaku::Link;
use super::settings::controls::{
    block, button, hint, primary, row, row_live_hint, section, section_with, shown_if, switch,
};
use crate::msg::{Msg, TwitchMsg};
use crate::ui::kit::{self, Type, gap, inset, line};
use nana_ui::ButtonKind;
use nana_ui::runtime::view::{AnyView, IntoView, dynamic, widget};
use nana_ui::runtime::{
    Activate, Button, ConfirmDialog, ConfirmIntent, DialogCloseRequested, Stack, Switch, Text,
    ToggleChanged,
};
use nana_ui_core::{AlignSpec, ControlSize, LengthSpec, SemanticColorRole};
use nanatype_chat::twitch::{AccountState, ConnectionState, DeliveryState};

pub fn link(state: &ConnectionState) -> Link {
    match state {
        ConnectionState::Connected(_) => Link::Connected,
        ConnectionState::Connecting => Link::Connecting,
        ConnectionState::Error(_) => Link::Error,
        ConnectionState::Off => Link::Off,
    }
}
pub fn connection(ui: Ui) -> String {
    match &ui.chat.twitch.get().connection {
        ConnectionState::Off => ui.now_t("tw-off"),
        ConnectionState::Connecting => ui.now_t("tw-connecting"),
        ConnectionState::Connected(room) => {
            format!("{} · #{}", ui.now_t("tw-connected"), room.login)
        }
        ConnectionState::Error(code) => {
            format!("{} · {}", ui.now_t("tw-error"), diagnostic(ui, code))
        }
    }
}
/// A stable code in the UI language; Twitch's own messages pass through.
pub fn diagnostic(ui: Ui, code: &str) -> String {
    let key = match code {
        "invalid-channel" => "tw-invalid-channel",
        "channel-unavailable" | "msg_channel_suspended" | "msg_room_not_found" => {
            "tw-channel-unavailable"
        }
        "msg_banned" | "tos_ban" => "tw-banned",
        "protected-storage-unavailable" => "tw-storage-error",
        "login-expired" => "tw-login-expired",
        "transport-connect-failed" | "disconnected" | "heartbeat-timeout" => "tw-network-error",
        "worker-start-failed" | "invalid-endpoint" => "tw-network-error",
        other => return other.to_owned(),
    };
    ui.now_t(key)
}
/// The account as one line: who (or what is happening) on the left, what
/// can be done on the right; a sign-in code unfolds under it.
fn account_card(ui: Ui) -> AnyView {
    dynamic(
        move || (ui.chat.twitch.get().account.clone(), ui.chrome.locale.get()),
        move |(account, _)| {
            let title = match account {
                AccountState::Ready(p) => p.name.clone(),
                AccountState::Restoring => ui.now_t("tw-restoring"),
                AccountState::Pending { .. } => ui.now_t("tw-pending"),
                AccountState::Expired => ui.now_t("tw-expired"),
                AccountState::Failed(_) => ui.now_t("tw-login-failed"),
                AccountState::SignedOut => ui.now_t("tw-signed-out"),
            };
            let (detail, actions, code) = match account {
                AccountState::Ready(p) => (
                    Some(format!("@{}", p.login)),
                    vec![
                        crate::ui::kit::tool(
                            nana_ui::icons_tabler::REFRESH,
                            ui.now_t("tw-refresh"),
                            || Msg::Twitch(TwitchMsg::Refresh),
                        ),
                        button(ui, "tw-logout", || Msg::Twitch(TwitchMsg::Logout)),
                    ],
                    None,
                ),
                AccountState::Pending { code, .. } => (
                    None,
                    vec![
                        primary(ui, "tw-open-activation", || {
                            Msg::Twitch(TwitchMsg::OpenActivation)
                        }),
                        widget(
                            Button::new(ui.now_t("common-cancel"))
                                .kind(ButtonKind::Ghost)
                                .size(ControlSize::Small),
                        )
                        .on_cx(|_, _: &Activate, cx| {
                            cx.dispatch_program_all(Msg::Twitch(TwitchMsg::CancelLogin));
                        })
                        .into_any(),
                    ],
                    Some(block((
                        hint(ui.now_t("tw-pending-hint")),
                        widget(
                            Stack::row(0.0)
                                .gap_step(gap::step::TIGHT)
                                .align(AlignSpec::Center),
                        )
                        .children((
                            widget(Text::new(code.clone()).style(Type::PageTitle.mono())),
                            crate::ui::kit::tool(
                                nana_ui::icons_tabler::COPY,
                                ui.now_t("tw-copy-code"),
                                {
                                    let code = code.clone();
                                    move || Msg::CopyText(code.clone())
                                },
                            ),
                        )),
                    ))),
                ),
                AccountState::Restoring => (None, Vec::new(), None),
                AccountState::Failed(message) => (
                    Some(diagnostic(ui, message)),
                    vec![
                        primary(ui, "tw-login", || Msg::Twitch(TwitchMsg::Login)),
                        button(ui, "tw-refresh", || Msg::Twitch(TwitchMsg::Refresh)),
                    ],
                    None,
                ),
                _ => (
                    Some(ui.now_t("tw-login-hint")),
                    vec![primary(ui, "tw-login", || Msg::Twitch(TwitchMsg::Login))],
                    None,
                ),
            };
            widget(Stack::column(0.0))
                .children((
                    line(
                        (
                            widget(Text::new(title).style(Type::Strong.one_line())),
                            detail.map(hint),
                        ),
                        actions,
                    ),
                    code,
                ))
                .into_any()
        },
    )
    .into_any()
}
fn send_toggle(ui: Ui) -> AnyView {
    widget(crate::ui::kit::compact_switch(false))
        .bind(move |s: &mut Switch| {
            let state = ui.chat.twitch.get();
            s.checked = state.sending;
            s.disabled = !state.can_send() && !state.sending;
        })
        .on_cx(|_, _: &ToggleChanged, cx| {
            cx.dispatch_program_all(Msg::Twitch(TwitchMsg::SendToggle))
        })
        .into_any()
}
fn deliveries(ui: Ui) -> AnyView {
    dynamic(
        move || {
            (
                ui.chat.twitch.get().deliveries.clone(),
                ui.chrome.locale.get(),
            )
        },
        move |(deliveries, _)| {
            let rows: Vec<AnyView> = deliveries
                .iter()
                .filter(|d| d.blocked)
                .chain(deliveries.iter().rev().filter(|d| !d.blocked).take(20))
                .map(|d| {
                    let line = d.line;
                    let remaining = d.remaining();
                    let label = ui.now_t(match d.state {
                        DeliveryState::Queued => "tw-queued",
                        DeliveryState::Sending => "tw-sending",
                        DeliveryState::Submitted => "tw-submitted",
                        DeliveryState::Failed => "tw-failed",
                        DeliveryState::Uncertain => "tw-uncertain",
                        DeliveryState::Cancelled => "tw-cancelled",
                    });
                    let mut chat_style = Type::Chat.style();
                    kit::wrap_anywhere(&mut chat_style);
                    let status = hint(format!("{label} · {}/{}", d.completed, d.chunks.len()));
                    let mut row =
                        vec![widget(Text::new(d.chunks.concat()).style(chat_style)).into_any()];
                    // 状态和操作按钮同一行；详情放在其下。
                    let mut actions: Vec<AnyView> = Vec::new();
                    if matches!(d.state, DeliveryState::Failed | DeliveryState::Uncertain) {
                        actions.push(kit::tool(
                            nana_ui::icons_tabler::COPY,
                            ui.now_t("tw-copy-remaining"),
                            move || Msg::CopyText(remaining.clone()),
                        ));
                        if d.blocked {
                            actions.push(button(ui, "tw-retry", move || {
                                Msg::Twitch(TwitchMsg::Retry(line))
                            }));
                            actions.push(button(ui, "tw-skip-failed", move || {
                                Msg::Twitch(TwitchMsg::SkipFailed(line))
                            }));
                        }
                    }
                    if actions.is_empty() {
                        row.push(status);
                    } else {
                        row.push(
                            widget(
                                Stack::row(0.0)
                                    .gap_step(gap::step::CONTROL)
                                    .align(AlignSpec::Center)
                                    .wrap(true)
                                    .width(LengthSpec::Fill)
                                    .with_layout(|l| l.row_gap = Some(LengthSpec::Px(gap::TIGHT))),
                            )
                            .children((status, kit::spacer(), actions))
                            .into_any(),
                        );
                    }
                    if !d.detail.is_empty() {
                        row.push(hint(d.detail.clone()));
                    }
                    widget(
                        Stack::column(0.0)
                            .gap_step(gap::step::TIGHT)
                            .padding_step(inset::step::PANEL, inset::step::PANEL)
                            .surface(SemanticColorRole::Subtle)
                            .radius(nana_ui_core::RadiusTier::Sm),
                    )
                    .children(row)
                    .into_any()
                })
                .collect();
            widget(Stack::column(0.0).gap_step(gap::step::CONTROL))
                .children(rows)
                .into_any()
        },
    )
    .into_any()
}
pub fn confirm_dialog(ui: Ui) -> AnyView {
    widget(
        ConfirmDialog::new(ui.now_t("tw-send-title"), ui.now_t("tw-send-warning"))
            .confirm_label(ui.now_t("tw-enable"))
            .cancel_label(ui.now_t("common-cancel")),
    )
    .bind(move |dialog: &mut ConfirmDialog| {
        let state = ui.chat.twitch.get();
        let identity = match &state.account {
            AccountState::Ready(p) => p.name.clone(),
            _ => String::new(),
        };
        let room = match &state.connection {
            ConnectionState::Connected(r) => format!("#{}", r.login),
            _ => String::new(),
        };
        dialog.message = format!("{identity} · {room}\n\n{}", ui.now_t("tw-send-warning")).into();
    })
    .open(move || ui.chat.twitch.get().confirm)
    .on_cx(|_, intent: &ConfirmIntent, cx| {
        cx.dispatch_program_all(Msg::Twitch(TwitchMsg::SendConfirm(matches!(
            intent,
            ConfirmIntent::Confirm { .. }
        ))))
    })
    .on_cx(|_, _: &DialogCloseRequested, cx| {
        cx.dispatch_program_all(Msg::Twitch(TwitchMsg::SendConfirm(false)))
    })
    .into_any()
}
pub fn settings_page(ui: Ui) -> AnyView {
    kit::sections((
        section(
            ui,
            "",
            vec![
                row(
                    ui,
                    "tw-channel",
                    Some("tw-channel-hint"),
                    widget(Stack::row(0.0).width(LengthSpec::Px(kit::field::MD)))
                        .children(
                            widget(
                                kit::text_input("")
                                    .placeholder(ui.now_t("tw-channel-placeholder"))
                                    .size(ControlSize::Small),
                            )
                            .bind(move |input: &mut nana_ui::runtime::TextInput| {
                                let ch = ui
                                    .chrome
                                    .settings
                                    .with(|s| s.integrations.twitch.channel.clone());
                                if input.state.value.as_ref() != ch.as_str() {
                                    input.state.replace_value(ch);
                                }
                            })
                            .on_cx(|_, e: &nana_ui::runtime::TextChanged, cx| {
                                let v = e.value.to_string();
                                cx.dispatch_program_all(Msg::Settings(
                                    crate::msg::SettingsMsg::SetTwitchChannel(v),
                                ));
                            })
                            .on_cx(
                                |_, _: &nana_ui::runtime::TextSubmitted, cx| {
                                    cx.dispatch_program_all(Msg::Settings(
                                        crate::msg::SettingsMsg::SetChatSourceEnabled {
                                            source: nanatype_settings::ChatSource::Twitch,
                                            enabled: true,
                                        },
                                    ));
                                },
                            ),
                        )
                        .into_any(),
                ),
                row_live_hint(
                    ui,
                    "tw-enabled",
                    move || Some(connection(ui)),
                    switch(
                        ui,
                        |s| s.integrations.twitch.enabled,
                        |v| crate::msg::SettingsMsg::SetChatSourceEnabled {
                            source: nanatype_settings::ChatSource::Twitch,
                            enabled: v,
                        },
                    ),
                ),
                row(
                    ui,
                    "tw-third-party-emotes",
                    Some("tw-third-party-emotes-hint"),
                    switch(
                        ui,
                        |s| s.integrations.twitch.third_party_emotes,
                        crate::msg::SettingsMsg::SetTwitchThirdPartyEmotes,
                    ),
                ),
            ],
        ),
        section(ui, "tw-account", vec![account_card(ui)]),
        section_with(
            ui,
            "tw-send-section",
            vec![
                (
                    row(
                        ui,
                        "tw-send-switch",
                        Some("tw-send-switch-hint"),
                        send_toggle(ui),
                    ),
                    None,
                ),
                shown_if(block(deliveries(ui)), move || {
                    ui.chat.twitch.with(|t| !t.deliveries.is_empty())
                }),
            ],
        ),
    ))
}
