use super::hotkeys::{hotkey_control, hotkey_issue_line};
use super::*;
use crate::msg::StickerMsg;
use crate::ui::kit;
use nana_ui::runtime::{FocusWithinChanged, TextInput};

/// "Add folder…", which picks a sticker folder.
fn add_folder(ui: Ui) -> AnyView {
    tool(ui, ti::PLUS, "assets-add-folder", || {
        Msg::PickFile(FileTarget::StickerFolder)
    })
}

/// "Add phrase", which appends an empty quick phrase.
fn add_phrase(ui: Ui) -> AnyView {
    tool(ui, ti::PLUS, "assets-phrase-add", || {
        Msg::Settings(SettingsMsg::AddQuickPhrase)
    })
}

/// How tall stickers are drawn, in line heights.
fn sticker_size(ui: Ui) -> Row {
    let (min, max) = nanatype_settings::STICKER_SCALE;
    row(
        ui,
        "assets-sticker-size",
        Some("assets-sticker-size-hint"),
        slider(
            ui,
            (f64::from(min), f64::from(max), 0.1),
            "×",
            |s| f64::from(s.assets.sticker_scale),
            |v| {
                // Whole tenths, so the reading does not drift off the step.
                let v = ((v * 10.0).round() / 10.0) as f32;
                let (min, max) = nanatype_settings::STICKER_SCALE;
                SettingsMsg::SetStickerScale(v.clamp(min, max))
            },
        ),
    )
}

/// `rows`, or the empty state when there are none.
fn list_or_empty(ui: Ui, rows: Vec<Row>, empty_key: &str) -> Row {
    if rows.is_empty() {
        return block(hint(ui.now_t(empty_key)));
    }
    Row::inset(widget(Stack::column(0.0)).children(crate::ui::kit::rows(rows)))
}

/// The sticker page: size, the user's folders and Telegram import.
pub(super) fn stickers(ui: Ui) -> AnyView {
    let dirs = dynamic(
        move || (ui.media.sticker_packs.get(), ui.chrome.locale.get()),
        move |(packs, _)| {
            use crate::stickers::Phase;
            // The collab presets live on the Packages page; this list is the
            // folders the user brought.
            let rows: Vec<Row> = packs
                .iter()
                .filter(|pack| pack.preset.is_none())
                .map(|pack| {
                    let details = [
                        crate::ui::plugins::sticker_status(ui, pack),
                        pack.author.clone(),
                        pack.license.clone(),
                        pack.root.display().to_string(),
                    ]
                    .into_iter()
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join(" · ");
                    let mut actions = Vec::new();
                    if pack
                        .repository
                        .as_deref()
                        .is_some_and(|url| url.starts_with("https://"))
                    {
                        let root = pack.root.clone();
                        let label = if pack
                            .repository
                            .as_deref()
                            .is_some_and(|u| u.starts_with("https://t.me/"))
                        {
                            "telegram-source"
                        } else {
                            "stickers-repository"
                        };
                        actions.push(icon_action(ui, label, ti::EXTERNAL_LINK, move || {
                            Msg::Sticker(StickerMsg::Repository(root.clone()))
                        }));
                    }
                    if matches!(pack.phase, Phase::Failed(_)) {
                        let root = pack.root.clone();
                        actions.push(icon_action(ui, "stickers-retry", ti::REFRESH, move || {
                            Msg::Sticker(StickerMsg::Retry(root.clone()))
                        }));
                    }
                    if pack.phase != Phase::NotDownloaded {
                        let root = pack.root.clone();
                        if pack.phase.busy() {
                            actions.push(icon_action(ui, "common-cancel", ti::X, move || {
                                Msg::Sticker(StickerMsg::Remove(root.clone()))
                            }));
                        } else {
                            actions.push(confirm_icon(
                                *ui,
                                ti::TRASH,
                                ui.now_t("assets-remove"),
                                ui.now_t("assets-remove-folder-confirm"),
                                ui.now_t("assets-remove"),
                                move || Msg::Sticker(StickerMsg::Remove(root.clone())),
                            ));
                        }
                    }
                    row_text(
                        pack.title.clone(),
                        Some(details),
                        widget(
                            Stack::row(0.0)
                                .gap_step(gap::step::TIGHT)
                                .align(AlignSpec::Center)
                                .shrink(1.0)
                                .wrap(true)
                                .with_layout(|l| l.min_width = Some(LengthSpec::Px(0.0))),
                        )
                        .children(actions)
                        .into_any(),
                    )
                })
                .collect();
            list_or_empty(ui, rows, "empty-stickers")
        },
    );
    crate::ui::kit::sections((
        anchor(
            "assets-stickers",
            section_tools(
                ui,
                "assets-stickers",
                vec![add_folder(ui)],
                vec![(sticker_size(ui), None), (Row::inset(dirs), None)],
            ),
        ),
        crate::ui::settings::telegram::panel(ui),
    ))
}

/// The quick phrase page.
pub(super) fn phrases(ui: Ui) -> AnyView {
    let phrases = dynamic(
        move || {
            ui.chrome
                .settings
                .with(|s| (s.assets.phrases.len(), s.general.character))
        },
        move |(n, _)| {
            let rows: Vec<Row> = (0..*n)
                .map(|i| {
                    let p = ui
                        .chrome
                        .settings
                        .with_untracked(|s| s.assets.phrases[i].clone());
                    let action = Shortcut::Global(GlobalAction::Phrase(i));
                    // Two lines: name, hotkey, send and remove; then the
                    // content across the full width.
                    let first = widget(
                        Stack::row(0.0)
                            .gap_step(gap::step::CONTROL)
                            .align(AlignSpec::Center)
                            .wrap(true)
                            .width(LengthSpec::Fill)
                            .with_layout(|l| l.row_gap = Some(LengthSpec::Px(gap::TIGHT))),
                    )
                    .children((
                        widget(Stack::row(0.0).width(LengthSpec::Px(field::MD))).children({
                            let focused = signal(false);
                            widget(
                                kit::text_input(p.label.clone())
                                    .size(ControlSize::Small)
                                    .placeholder(ui.now_t("assets-phrase-label")),
                            )
                            .on(move |e: &FocusWithinChanged| {
                                focused.set_if_changed(e.focused);
                            })
                            .bind(move |input: &mut TextInput| {
                                let want = ui.chrome.settings.with(|s| {
                                    s.assets
                                        .phrases
                                        .get(i)
                                        .map(|p| p.label.clone())
                                        .unwrap_or_default()
                                });
                                if !focused.get() && input.state.value.as_ref() != want.as_str() {
                                    input.state.replace_value(want);
                                }
                            })
                            .on_cx(move |_, e: &TextChanged, cx| {
                                let label = e.value.to_string();
                                cx.dispatch_program_all(Msg::Settings(
                                    SettingsMsg::SetQuickPhraseLabel { index: i, label },
                                ))
                            })
                        }),
                        hotkey_control(ui, action),
                        crate::ui::kit::spacer(),
                        widget(
                            Text::new(ui.now_t("assets-phrase-send"))
                                .style(Type::Small.style())
                                .color(SemanticColorRole::Muted),
                        ),
                        widget(
                            crate::ui::kit::compact_switch(p.send)
                                .accessible_name(ui.now_t("assets-phrase-send")),
                        )
                        .bind(move |w: &mut Switch| {
                            w.checked = ui
                                .chrome
                                .settings
                                .with(|s| s.assets.phrases.get(i).is_some_and(|p| p.send))
                        })
                        .on_cx(move |_, e: &ToggleChanged, cx| {
                            let send = e.checked;
                            cx.dispatch_program_all(Msg::Settings(
                                SettingsMsg::SetQuickPhraseSend { index: i, send },
                            ))
                        }),
                        confirm_icon(
                            *ui,
                            ti::TRASH,
                            ui.now_t("assets-remove"),
                            ui.now_t("assets-phrase-remove-confirm"),
                            ui.now_t("assets-remove"),
                            move || Msg::Settings(SettingsMsg::RemoveQuickPhrase(i)),
                        ),
                    ));
                    // Markup source, in the mono role.
                    let content = {
                        let focused = signal(false);
                        let mut input = kit::text_input(p.markup.clone())
                            .size(ControlSize::Small)
                            .placeholder(ui.now_t("assets-phrase-markup"));
                        crate::ui::mono(Arc::make_mut(&mut input.style.layout));
                        widget(input)
                            .on(move |e: &FocusWithinChanged| {
                                focused.set_if_changed(e.focused);
                            })
                            .bind(move |input: &mut TextInput| {
                                let want = ui.chrome.settings.with(|s| {
                                    s.assets
                                        .phrases
                                        .get(i)
                                        .map(|p| p.markup.clone())
                                        .unwrap_or_default()
                                });
                                if !focused.get() && input.state.value.as_ref() != want.as_str() {
                                    input.state.replace_value(want);
                                }
                            })
                            .on_cx(move |_, e: &TextChanged, cx| {
                                let markup = e.value.to_string();
                                cx.dispatch_program_all(Msg::Settings(
                                    SettingsMsg::SetQuickPhraseMarkup { index: i, markup },
                                ))
                            })
                    };
                    Row::inset(
                        widget(Stack::column(0.0).gap_step(gap::step::TIGHT)).children((
                            widget(
                                Stack::column(0.0)
                                    .gap_step(gap::step::TIGHT)
                                    .padding_step(inset::step::CARD, inset::step::ROW_Y),
                            )
                            .children((first, content)),
                            hotkey_issue_line(ui, action),
                        )),
                    )
                })
                .collect();
            list_or_empty(ui, rows, "empty-phrases")
        },
    );
    anchor(
        "assets-phrases",
        section_tools(
            ui,
            "assets-phrases",
            vec![add_phrase(ui)],
            vec![(Row::inset(phrases), None)],
        ),
    )
}
