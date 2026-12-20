//! The Bilibili page: a chat page's OBS link (blivechat or LAPLACE, told
//! apart on paste) or 彗星号; and the other platforms' page, 彗星号 alone.
use super::{
    Ui,
    settings::controls::{
        anchor_row, bilibili_badge, block, comet_badge, port, primary, row, row_status, section,
        segmented, select_keys, switch, toggled_section,
    },
};
use crate::msg::{BliveFeedMsg, Msg};
use crate::ui::kit::{self, Type, gap};
use nana_ui::runtime::view::{AnyView, IntoView, signal, widget};
use nana_ui::runtime::{Stack, Text, TextChanged, TextInput, TextSubmitted};
use nana_ui_core::ControlSize;
use nana_ui_core::{AlignSpec, LengthSpec, SemanticColorRole};
use nanatype_settings::{BilibiliLink, BilibiliSource, BliveRoomKind, ChatSource, Settings};

fn source_is(ui: Ui, source: BilibiliSource) -> impl Fn() -> bool + Send + 'static {
    move || {
        ui.chrome.settings.with(|s| {
            let b = &s.integrations.bilibili;
            b.enabled && b.source == source
        })
    }
}

pub fn settings_page(ui: Ui) -> AnyView {
    kit::sections((
        toggled_section(
            ui,
            "",
            anchor_row(
                "int-bili",
                row_status(
                    ui,
                    "int-bili",
                    None,
                    bilibili_badge(ui),
                    switch(
                        ui,
                        |s| s.integrations.bilibili.enabled,
                        |v| crate::msg::SettingsMsg::SetChatSourceEnabled {
                            source: ChatSource::Bilibili,
                            enabled: v,
                        },
                    ),
                ),
            ),
            |s| s.integrations.bilibili.enabled,
            vec![anchor_row(
                "int-bili-source",
                row(ui, "int-bili-source", None, source_choice(ui)),
            )],
        ),
        widget(Stack::column(0.0))
            .visible(source_is(ui, BilibiliSource::Link))
            .children(section(
                ui,
                "",
                vec![
                    row(
                        ui,
                        "int-bili-link",
                        Some("int-bili-link-hint"),
                        link_field(ui),
                    ),
                    // The address is long: on its own line, so the label
                    // keeps its width.
                    block(saved_link(ui)),
                ],
            )),
    ))
}

/// 彗星号's rooms on the other platforms: its switch.
pub fn other_platforms_page(ui: Ui) -> AnyView {
    section(
        ui,
        "",
        vec![anchor_row(
            "int-comet-other",
            row_status(
                ui,
                "int-comet-other",
                Some("int-comet-other-hint"),
                comet_badge(ui),
                switch(
                    ui,
                    |s| s.integrations.comet.other_platforms,
                    |v| crate::msg::SettingsMsg::SetChatSourceEnabled {
                        source: ChatSource::OtherPlatforms,
                        enabled: v,
                    },
                ),
            ),
        )],
    )
}

/// 彗星号 custom port setting (shown inside Advanced on Bilibili / Other tabs).
pub fn comet_advanced(ui: Ui) -> AnyView {
    section(
        ui,
        "settings-comet",
        vec![anchor_row(
            "comet-port",
            row(
                ui,
                "int-comet-port",
                Some("int-comet-port-hint"),
                comet_port(ui),
            ),
        )],
    )
}

fn source_choice(ui: Ui) -> AnyView {
    segmented(
        ui,
        select_keys(
            ui,
            &[
                ("link", "int-bili-source-link"),
                ("comet", "int-bili-source-comet"),
            ],
        ),
        // Another edition's source selects neither until one is picked.
        |s| match &s.integrations.bilibili.source {
            BilibiliSource::Link => "link".into(),
            BilibiliSource::Comet => "comet".into(),
            BilibiliSource::Other(other) => other.clone(),
        },
        |v| {
            crate::msg::SettingsMsg::SetBilibiliSource(match v {
                "comet" => BilibiliSource::Comet,
                _ => BilibiliSource::Link,
            })
        },
    )
}

/// The one 彗星号 port both pages share.
fn comet_port(ui: Ui) -> AnyView {
    port(
        ui,
        |s| s.integrations.comet.port,
        crate::msg::SettingsMsg::SetCometPort,
    )
}

/// The chat page's OBS link, pasted whole. It may carry a 身份码 or a token,
/// so it is hidden while typed and never kept as it is.
fn link_field(ui: Ui) -> AnyView {
    let draft = signal(String::new());
    let save = move || {
        let link = draft.get_untracked().trim().to_owned();
        if nanatype_chat::blive::obs_link::ObsLink::parse(&link).is_ok() {
            draft.set(String::new());
        }
        Msg::BliveFeed(BliveFeedMsg::Link(link))
    };
    widget(
        Stack::row(0.0)
            .gap_step(gap::step::CONTROL)
            .align(AlignSpec::Center)
            .wrap(true)
            .with_layout(|l| l.row_gap = Some(LengthSpec::Px(gap::TIGHT))),
    )
    .children((
        widget(Stack::row(0.0).width(LengthSpec::Px(crate::ui::kit::field::SM))).children(
            widget(
                kit::text_input("")
                    .secure(true)
                    .placeholder(ui.now_t("int-bili-link-placeholder"))
                    .size(ControlSize::Small),
            )
            .bind(move |input: &mut TextInput| {
                let text = draft.get();
                if input.state.value.as_ref() != text.as_str() {
                    input.state.replace_value(text);
                }
            })
            .on(move |e: &TextChanged| draft.set(e.value.chars().take(4096).collect()))
            .on_cx(move |_, _: &TextSubmitted, cx| cx.dispatch_program_all(save())),
        ),
        primary(ui, "int-bili-link-save", save),
        kit::tool(
            nana_ui::icons_tabler::BOOK,
            ui.now_t("int-laplace-guide"),
            move || Msg::OpenUrl(laplace_guide(ui.chrome.locale.get_untracked())),
        ),
    ))
    .into_any()
}

/// What the saved link connects to, with no 身份码 or token shown,
/// plus Clear Link and Reconnect actions when applicable.
fn saved_link(ui: Ui) -> AnyView {
    let mut st = Type::Caption.mono();
    kit::wrap_anywhere(&mut st);
    let label = widget(Text::new("").style(st).color(SemanticColorRole::Muted)).bind(
        move |t: &mut Text| {
            let (auth_saved, token_saved) = ui.chat.source.with(|cs| {
                (
                    cs.get(crate::ui::BliveFeedKind::Blivechat).secret_saved,
                    cs.get(crate::ui::BliveFeedKind::Laplace).secret_saved,
                )
            });
            let auth = ui.now_t("int-blive-auth-code");
            let v = ui.chrome.settings.with(|s| {
                saved_link_text(s, auth_saved.then_some(auth.as_str()), token_saved)
                    .unwrap_or_else(|| ui.now_t("int-bili-link-none"))
            });
            if t.value != v {
                t.value = v;
            }
        },
    );
    let actions = widget(
        Stack::row(0.0)
            .gap_step(gap::step::TIGHT)
            .align(AlignSpec::Center)
            .shrink(0.0),
    )
    .children((
        widget(
            nana_ui::runtime::Button::new(ui.now_t("int-bili-reconnect"))
                .icon(nana_ui::icons_tabler::REFRESH)
                .kind(nana_ui::ButtonKind::Subtle)
                .size(ControlSize::Small),
        )
        .visible(move || {
            let link_kind = ui.chrome.settings.with(|s| s.integrations.bilibili.link);
            let feed = match link_kind {
                BilibiliLink::Blivechat => crate::ui::BliveFeedKind::Blivechat,
                BilibiliLink::Laplace => crate::ui::BliveFeedKind::Laplace,
            };
            ui.chat.source.with(|cs| {
                matches!(
                    cs.get(feed).status,
                    nanatype_chat::blive::BliveStatus::Error(_)
                        | nanatype_chat::blive::BliveStatus::Fatal(..)
                )
            })
        })
        .on_cx(|_, _: &nana_ui::runtime::Activate, cx| {
            cx.dispatch_program_all(Msg::BliveFeed(BliveFeedMsg::Reconnect));
        }),
        widget(
            nana_ui::runtime::Button::new(ui.now_t("int-bili-link-clear"))
                .icon(nana_ui::icons_tabler::TRASH)
                .kind(nana_ui::ButtonKind::Ghost)
                .size(ControlSize::Small),
        )
        .visible(move || {
            let (auth_saved, token_saved) = ui.chat.source.with(|cs| {
                (
                    cs.get(crate::ui::BliveFeedKind::Blivechat).secret_saved,
                    cs.get(crate::ui::BliveFeedKind::Laplace).secret_saved,
                )
            });
            let auth = ui.now_t("int-blive-auth-code");
            ui.chrome.settings.with(|s| {
                saved_link_text(s, auth_saved.then_some(auth.as_str()), token_saved).is_some()
            })
        })
        .on_cx(|_, _: &nana_ui::runtime::Activate, cx| {
            cx.dispatch_program_all(Msg::BliveFeed(BliveFeedMsg::ClearLink));
        }),
    ));
    // 地址在左侧占剩余宽度（过长时自行换行），操作按钮固定在同一行末尾。
    widget(
        Stack::row(0.0)
            .gap_step(gap::step::TIGHT)
            .align(AlignSpec::Center)
            .width(LengthSpec::Fill),
    )
    .children((widget(kit::grow_column(0.0)).children(label), actions))
    .into_any()
}

/// `None` while the link in use names nothing to join. `auth` names a saved
/// 身份码.
fn saved_link_text(s: &Settings, auth: Option<&str>, token_saved: bool) -> Option<String> {
    let i = &s.integrations;
    match i.bilibili.link {
        BilibiliLink::Blivechat => {
            let b = &i.blivechat;
            let room = match b.room_kind {
                BliveRoomKind::AuthCode => auth?.to_owned(),
                BliveRoomKind::RoomId if !b.room_id.is_empty() => b.room_id.clone(),
                _ => return None,
            };
            if b.tls {
                let host_part = if b.host.contains(':') && !b.host.starts_with('[') {
                    format!("[{}]", b.host)
                } else {
                    b.host.clone()
                };
                if b.port == 443 {
                    Some(format!("blivechat · https://{host_part} · {room}"))
                } else {
                    Some(format!(
                        "blivechat · https://{host_part}:{} · {room}",
                        b.port
                    ))
                }
            } else {
                Some(format!("blivechat · {}:{} · {room}", b.host, b.port))
            }
        }
        BilibiliLink::Laplace => {
            let address = i.laplace.url.trim();
            if address.is_empty() {
                return None;
            }
            Some(if token_saved {
                let sep = if address.contains('?') { '&' } else { '?' };
                format!("LAPLACE · {address}{sep}token=••••")
            } else {
                format!("LAPLACE · {address}")
            })
        }
    }
}

/// How to set up LAPLACE for NanaType, in the interface's language.
fn laplace_guide(locale: crate::i18n::Locale) -> &'static str {
    use crate::i18n::Locale;
    match locale {
        Locale::JaJp => "https://github.com/sena-nana/NanaType/blob/main/docs/ja/laplace.md",
        Locale::EnUs => "https://github.com/sena-nana/NanaType/blob/main/docs/en/laplace.md",
        _ => "https://github.com/sena-nana/NanaType/blob/main/docs/laplace.md",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_link_text_formats_plain_and_tls_blivechat() {
        let mut s = Settings::default();
        s.integrations.bilibili.link = BilibiliLink::Blivechat;
        s.integrations.blivechat.room_kind = BliveRoomKind::RoomId;
        s.integrations.blivechat.room_id = "21452505".into();
        s.integrations.blivechat.host = "127.0.0.1".into();
        s.integrations.blivechat.port = 12450;
        s.integrations.blivechat.tls = false;
        assert_eq!(
            saved_link_text(&s, None, false).as_deref(),
            Some("blivechat · 127.0.0.1:12450 · 21452505")
        );

        s.integrations.blivechat.host = "chat.example".into();
        s.integrations.blivechat.port = 443;
        s.integrations.blivechat.tls = true;
        assert_eq!(
            saved_link_text(&s, None, false).as_deref(),
            Some("blivechat · https://chat.example · 21452505")
        );

        s.integrations.blivechat.port = 8443;
        assert_eq!(
            saved_link_text(&s, None, false).as_deref(),
            Some("blivechat · https://chat.example:8443 · 21452505")
        );

        s.integrations.blivechat.host = "::1".into();
        s.integrations.blivechat.port = 443;
        assert_eq!(
            saved_link_text(&s, None, false).as_deref(),
            Some("blivechat · https://[::1] · 21452505")
        );
    }
}
