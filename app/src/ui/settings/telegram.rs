use super::controls::{anchor, anchor_row, code_text, row, row_tip, section};
use crate::ui::kit::{self, Type, field, gap};
use crate::{
    msg::{Msg, SettingsMsg, StickerMsg},
    stickers::telegram::Command,
    ui::Ui,
};
use nana_ui::{
    ButtonKind,
    runtime::view::{AnyView, IntoView, Signal, signal, widget},
    runtime::{Activate, Button, Stack, Text, TextChanged, TextInput, TextSubmitted},
};
use nana_ui_core::{AlignSpec, ControlSize, JustifySpec, LengthSpec, SemanticColorRole};

fn localize_telegram_error(ui: Ui, error: &str) -> String {
    match error {
        "Enter a Telegram bot token first" => ui.now_t("telegram-err-no-token"),
        "Invalid Telegram bot token" => ui.now_t("telegram-err-token"),
        "Use a t.me/addstickers link or sticker pack name"
        | "Invalid Telegram sticker pack name"
        | "Invalid Telegram sticker link" => ui.now_t("telegram-err-pack"),
        other => ui.tr("stickers-failed", &[("message", other.to_owned().into())]),
    }
}

fn status_text(ui: Ui, token_draft: Signal<String>, last_saved: Signal<bool>) -> AnyView {
    widget(Type::Caption.text(""))
        .key("telegram-status")
        .bind(move |t: &mut Text| {
            let state = ui.media.telegram.get();
            let prev_saved = last_saved.get_untracked();
            if prev_saved != state.token_saved {
                last_saved.set(state.token_saved);
                if state.token_saved && state.error.is_none() {
                    token_draft.set(String::new());
                }
            }
            t.style.set_foreground(Some(if state.error.is_some() {
                SemanticColorRole::Danger
            } else {
                SemanticColorRole::Muted
            }));
            t.value = if let Some(error) = &state.error {
                localize_telegram_error(ui, error)
            } else if let Some((done, total)) = state.progress {
                ui.tr(
                    "stickers-downloading",
                    &[
                        ("done", (done as u64).into()),
                        ("total", (total as u64).into()),
                    ],
                )
            } else {
                ui.now_t(if state.busy {
                    "telegram-working"
                } else if state.token_saved {
                    "telegram-ready"
                } else {
                    "telegram-no-token"
                })
            };
        })
        .into_any()
}

fn token_row(ui: Ui, token_draft: Signal<String>) -> crate::ui::kit::Row {
    let save_token = move || {
        let value = token_draft.get_untracked();
        token_draft.set(String::new());
        Msg::Sticker(StickerMsg::Telegram(Command::SaveToken(value)))
    };

    let input = widget(
        kit::text_input("")
            .secure(true)
            .placeholder(ui.now_t("telegram-bot-token-placeholder"))
            .size(ControlSize::Small),
    )
    .key("telegram-bot-token-input")
    .bind(move |input: &mut TextInput| {
        let value = token_draft.get();
        if input.state.value.as_ref() != value.as_str() {
            input.state.replace_value(value);
        }
        input.disabled = ui.media.telegram.get().busy;
    })
    .on(move |e: &TextChanged| token_draft.set(e.value.chars().take(256).collect()))
    .on_cx(move |_, _: &TextSubmitted, cx| {
        if !token_draft.with_untracked(|t| t.trim().is_empty()) {
            cx.dispatch_program_all(save_token());
        }
    });

    let save_btn = widget(
        Button::new(ui.now_t("telegram-token-save"))
            .kind(ButtonKind::Subtle)
            .size(ControlSize::Small),
    )
    .key("telegram-token-save")
    .bind(move |b: &mut Button| {
        b.disabled = ui.media.telegram.get().busy || token_draft.with(|t| t.trim().is_empty());
    })
    .on_cx(move |_, _: &Activate, cx| cx.dispatch_program_all(save_token()));

    let saved_controls = widget(
        Stack::row(0.0)
            .gap_step(gap::step::TIGHT)
            .align(AlignSpec::Center),
    )
    .visible(move || ui.media.telegram.get().token_saved)
    .children((
        widget(
            Text::new(ui.now_t("telegram-token-saved"))
                .style(Type::Small.style())
                .color(SemanticColorRole::Muted),
        ),
        widget(
            Button::new(ui.now_t("telegram-token-clear"))
                .kind(ButtonKind::Subtle)
                .size(ControlSize::Small),
        )
        .key("telegram-token-clear")
        .bind(move |b: &mut Button| b.disabled = ui.media.telegram.get().busy)
        .on_cx(move |_, _: &Activate, cx| {
            token_draft.set(String::new());
            cx.dispatch_program_all(Msg::Sticker(StickerMsg::Telegram(Command::ClearToken)));
        }),
    ));

    row_tip(
        ui,
        "telegram-bot-token",
        "telegram-bot-token-hint",
        widget(
            Stack::row(0.0)
                .gap_step(gap::step::CONTROL)
                .align(AlignSpec::Center)
                .justify(JustifySpec::End)
                .wrap(true)
                .shrink(1.0)
                .with_layout(|l| l.min_width = Some(LengthSpec::Px(0.0))),
        )
        .children((
            widget(
                Stack::row(0.0)
                    .width(LengthSpec::Px(field::MD))
                    .shrink(1.0)
                    .with_layout(|l| l.min_width = Some(LengthSpec::Px(field::SM))),
            )
            .children(input),
            save_btn,
            saved_controls,
        ))
        .into_any(),
    )
}

fn pack_row(ui: Ui, token_draft: Signal<String>, pack: Signal<String>) -> crate::ui::kit::Row {
    let download_cmd = move || {
        let token =
            token_draft.with_untracked(|t| (!t.trim().is_empty()).then(|| t.trim().to_owned()));
        let proxy = ui
            .chrome
            .settings
            .get_untracked()
            .assets
            .telegram
            .proxy
            .clone();
        Command::Download {
            pack: pack.get_untracked(),
            token,
            proxy,
        }
    };

    let input = widget(
        kit::text_input("")
            .placeholder(ui.now_t("telegram-pack-placeholder"))
            .size(ControlSize::Small),
    )
    .key("telegram-pack-input")
    .bind(move |input: &mut TextInput| {
        let value = pack.get();
        if input.state.value.as_ref() != value.as_str() {
            input.state.replace_value(value);
        }
        input.disabled = ui.media.telegram.get().busy;
    })
    .on(move |e: &TextChanged| pack.set(e.value.chars().take(256).collect()))
    .on_cx(move |_, _: &TextSubmitted, cx| {
        cx.dispatch_program_all(Msg::Sticker(StickerMsg::Telegram(download_cmd())));
    });

    let download_btn = widget(
        Button::new(ui.now_t("telegram-download"))
            .kind(ButtonKind::Subtle)
            .size(ControlSize::Small),
    )
    .key("telegram-download")
    .bind(move |b: &mut Button| b.disabled = ui.media.telegram.get().busy)
    .on_cx(move |_, _: &Activate, cx| {
        cx.dispatch_program_all(Msg::Sticker(StickerMsg::Telegram(download_cmd())));
    });

    row(
        ui,
        "telegram-pack",
        None,
        widget(
            Stack::row(0.0)
                .gap_step(gap::step::CONTROL)
                .align(AlignSpec::Center)
                .justify(JustifySpec::End)
                .wrap(true)
                .shrink(1.0)
                .with_layout(|l| l.min_width = Some(LengthSpec::Px(0.0))),
        )
        .children((
            widget(
                Stack::row(0.0)
                    .width(LengthSpec::Px(field::MD))
                    .shrink(1.0)
                    .with_layout(|l| l.min_width = Some(LengthSpec::Px(field::SM))),
            )
            .children(input),
            download_btn,
        ))
        .into_any(),
    )
}

pub(super) fn panel(ui: Ui) -> AnyView {
    let token_draft = signal(String::new());
    let pack = signal(String::new());
    let last_saved = signal(ui.media.telegram.with_untracked(|s| s.token_saved));

    let cancel = widget(
        Button::new(ui.now_t("common-cancel"))
            .kind(ButtonKind::Subtle)
            .size(ControlSize::Small),
    )
    .key("telegram-cancel")
    .visible(move || ui.media.telegram.get().busy)
    .on_cx(|_, _: &Activate, cx| {
        cx.dispatch_program_all(Msg::Sticker(StickerMsg::Telegram(Command::Cancel)))
    });

    anchor(
        "telegram-stickers",
        section(
            ui,
            "telegram-stickers",
            vec![
                token_row(ui, token_draft),
                pack_row(ui, token_draft, pack),
                kit::line(status_text(ui, token_draft, last_saved), cancel),
            ],
        ),
    )
}

pub(super) fn advanced_section(ui: Ui) -> AnyView {
    section(
        ui,
        "telegram-stickers",
        vec![anchor_row(
            "telegram-proxy",
            row_tip(
                ui,
                "telegram-proxy",
                "telegram-proxy-hint",
                code_text(
                    ui,
                    "http://127.0.0.1:7890".into(),
                    field::MD,
                    |s| s.assets.telegram.proxy.clone(),
                    SettingsMsg::SetTelegramProxy,
                ),
            ),
        )],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stickers::telegram::State;
    use nana_ui::runtime::{DocumentId, RuntimeDocument};
    use nana_ui_devtools::agent::RuntimeAgentSession;
    use std::sync::Arc;

    #[test]
    fn bot_token_and_pack_download_controls_render_and_dispatch() {
        let out = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../target/telegram-acceptance");
        std::fs::create_dir_all(&out).unwrap();
        for (index, token_saved) in [false, true].into_iter().enumerate() {
            let skin = nanatype_skin::SkinRegistry::new(None, "test")
                .load("nanatype.vanilla")
                .unwrap()
                .skin;
            let mut settings = nanatype_settings::Settings::default();
            settings.assets.telegram.proxy = "socks5://127.0.0.1:7890".into();
            let ui = Ui::new(Arc::new(settings), skin, crate::i18n::Locale::ZhCn);
            ui.media.telegram.set(Arc::new(State {
                token_saved,
                ..Default::default()
            }));
            let id = DocumentId::new(1).unwrap();
            let mut document = RuntimeDocument::new(id);
            document
                .context_mut()
                .set_theme_tokens(crate::ui::kit::theme::compile(index % 2 == 1))
                .unwrap();
            document
                .context_mut()
                .mount_view_root(id, move || panel(ui))
                .unwrap();
            let mut session = RuntimeAgentSession::new(document, 840, 1000).unwrap();
            session
                .screenshot_png(out.join(format!("bot-state-{index}.png")))
                .unwrap();
            let nodes = session.accessibility_dump();
            assert!(
                nodes
                    .iter()
                    .any(|n| n.label.as_deref() == Some("Telegram 贴纸"))
            );
            assert!(nodes.iter().any(|n| n.label.as_deref() == Some("Bot 令牌")));
            assert!(
                nodes
                    .iter()
                    .any(|n| n.label.as_deref() == Some("贴纸包链接或名称"))
            );
            for node in nodes
                .iter()
                .filter(|n| n.role == "button" && n.bounds.width > 0.0)
            {
                assert!(
                    node.bounds.x >= 0.0 && node.bounds.x + node.bounds.width <= 840.5,
                    "button outside panel: {node:?}"
                );
            }

            let click = |session: &mut RuntimeAgentSession, key: &str| {
                let node = session
                    .accessibility_dump()
                    .into_iter()
                    .find(|n| {
                        n.agent_path
                            .as_deref()
                            .is_some_and(|p| p.rsplit('/').next() == Some(key))
                    })
                    .unwrap();
                session
                    .click_xy(
                        node.bounds.x + node.bounds.width / 2.0,
                        node.bounds.y + node.bounds.height / 2.0,
                    )
                    .unwrap();
            };
            let type_into = |session: &mut RuntimeAgentSession, key: &str, value: &str| {
                click(session, key);
                session.type_text(value).unwrap();
            };

            if !token_saved {
                type_into(
                    &mut session,
                    "telegram-bot-token-input",
                    "123456:test-token",
                );
                click(&mut session, "telegram-token-save");
            } else {
                type_into(
                    &mut session,
                    "telegram-pack-input",
                    "https://t.me/addstickers/TestPack",
                );
                click(&mut session, "telegram-download");
                click(&mut session, "telegram-token-clear");
            }

            let commands: Vec<_> = session
                .document_mut()
                .context_mut()
                .take_program_messages()
                .into_iter()
                .filter_map(|m| m.downcast::<Msg>().ok())
                .collect();

            if !token_saved {
                assert!(commands.iter().any(|m| matches!(
                    &**m,
                    Msg::Sticker(StickerMsg::Telegram(Command::SaveToken(t))) if t == "123456:test-token"
                )));
            } else {
                assert!(commands.iter().any(|m| matches!(
                    &**m,
                    Msg::Sticker(StickerMsg::Telegram(Command::Download { pack, token, proxy }))
                        if pack == "https://t.me/addstickers/TestPack"
                            && token.is_none()
                            && proxy == "socks5://127.0.0.1:7890"
                )));
                assert!(commands.iter().any(|m| matches!(
                    &**m,
                    Msg::Sticker(StickerMsg::Telegram(Command::ClearToken))
                )));
            }
        }
    }
}
