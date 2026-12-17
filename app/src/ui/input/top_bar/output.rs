use super::switch_row;
use super::*;

/// Merged Live Output & Windows management overlay card (`InputPopupPanel::Output`).
pub(in crate::ui::input) fn live_windows_card(ui: Ui) -> AnyView {
    let spout_label = ui.now_t("wb-spout-toggle");
    let spout_switch = widget(
        kit::compact_switch(
            ui.chrome
                .settings
                .with_untracked(|s| s.output.display.enabled),
        )
        .accessible_name(spout_label.clone()),
    )
    .key("input-output-spout-toggle")
    .bind(move |s: &mut Switch| s.checked = ui.chrome.settings.with(|c| c.output.display.enabled))
    .on_cx(move |_, e: &ToggleChanged, cx| {
        let checked = e.checked;
        cx.dispatch_program_all(Msg::Settings(SettingsMsg::SetOutputEnabled {
            target: crate::windows::OverlayId::Display,
            enabled: checked,
        }));
    });

    let spout_title = ui.now_t(if cfg!(target_os = "macos") {
        "output-syphon-live"
    } else {
        "output-spout-live"
    });
    let statuses =
        widget(kit::card_frame(RadiusTier::Lg).width(LengthSpec::Fill)).children(kit::rows(vec![
            widget(
                Stack::row(0.0)
                    .gap_step(gap::step::CONTROL)
                    .padding_step(inset::step::CARD, inset::step::COMPACT_ROW_Y)
                    .align(AlignSpec::Center)
                    .width(LengthSpec::Fill)
                    .with_layout(|l| l.min_height = Some(LengthSpec::Px(kit::COMPACT_ROW_MIN_H))),
            )
            .children((
                widget(Text::new(spout_title).style({
                    let mut st = Type::Label.style();
                    let l = Arc::make_mut(&mut st.layout);
                    l.min_width = Some(LengthSpec::Px(0.0));
                    l.flex_grow = Some(1.0);
                    l.flex_shrink = Some(1.0);
                    st
                })),
                overlay_status_badge(ui, move || {
                    ui.status
                        .output
                        .with(|o| o.get(&crate::windows::OverlayId::Display).clone())
                }),
                spout_switch,
            ))
            .into_any(),
            switch_row(
                ui.now_t("window-display"),
                "input-output-display-toggle",
                move || ui.chrome.settings.with(|s| s.overlays.display.visible),
                |v| {
                    Msg::Settings(SettingsMsg::SetOverlayVisible {
                        target: crate::windows::OverlayId::Display,
                        visible: v,
                    })
                },
            ),
            widget(
                Stack::row(0.0)
                    .gap_step(gap::step::CONTROL)
                    .padding_step(inset::step::CARD, inset::step::COMPACT_ROW_Y)
                    .align(AlignSpec::Center)
                    .width(LengthSpec::Fill)
                    .with_layout(|l| l.min_height = Some(LengthSpec::Px(kit::COMPACT_ROW_MIN_H))),
            )
            .key("input-output-obs-row")
            .children((
                widget(Text::new(ui.now_t("output-obs-link-short")).style({
                    let mut st = Type::Label.style();
                    let l = Arc::make_mut(&mut st.layout);
                    l.min_width = Some(LengthSpec::Px(0.0));
                    l.flex_grow = Some(1.0);
                    l.flex_shrink = Some(1.0);
                    st
                })),
                overlay_status_badge(ui, move || ui.status.links.with(|l| l.obs.clone())),
            ))
            .into_any(),
        ]));

    let make_sample_btn = move || {
        widget(
            Button::new(ui.now_t("output-sample"))
                .icon(ti::PLAYER_PLAY)
                .kind(ButtonKind::Subtle)
                .size(ControlSize::Small),
        )
        .key("input-output-play-sample")
        .on_cx(|_, _: &Activate, cx| cx.dispatch_program_all(Msg::PlaySample))
    };

    let obs_steps = dynamic(
        move || {
            (
                ui.chrome.locale.get(),
                ui.chrome.settings.with(|s| {
                    (
                        s.output.display.enabled,
                        s.output.display.name.clone(),
                        s.output.display.straight_alpha,
                    )
                }),
            )
        },
        move |(_, (enabled, sender_name, straight_alpha))| {
            if !*enabled {
                let preview_key = if cfg!(target_os = "macos") {
                    "wb-obs-preview-hint-mac"
                } else {
                    "wb-obs-preview-hint"
                };
                let enable_key = if cfg!(target_os = "macos") {
                    "output-obs-enable-mac"
                } else {
                    "output-obs-enable"
                };
                let enable_btn = widget(
                    Button::new(ui.now_t(enable_key))
                        .icon(ti::BROADCAST)
                        .icon_size(icon::SM)
                        .kind(ButtonKind::Primary)
                        .size(ControlSize::Small),
                )
                .key("input-output-enable-spout")
                .on_cx(|_, _: &Activate, cx| {
                    cx.dispatch_program_all(Msg::Settings(SettingsMsg::SetOutputEnabled {
                        target: crate::windows::OverlayId::Display,
                        enabled: true,
                    }));
                });
                return widget(
                    Stack::column(0.0)
                        .gap_step(gap::step::TIGHT)
                        .width(LengthSpec::Fill),
                )
                .children((
                    kit::callout(Tone::Accent, ui.now_t(preview_key)),
                    widget(
                        Stack::row(0.0)
                            .gap_step(gap::step::TIGHT)
                            .wrap(true)
                            .align(AlignSpec::Center),
                    )
                    .children((
                        enable_btn,
                        cfg!(windows).then(|| crate::ui::settings::spout_plugin(ui)),
                        make_sample_btn(),
                    )),
                ))
                .into_any();
            }
            let step1 = ui.tr(
                if cfg!(target_os = "macos") {
                    "wb-obs-step-1-mac"
                } else {
                    "wb-obs-step-1"
                },
                &[("name", sender_name.as_str().into())],
            );
            let step2 = ui.now_t(if *straight_alpha {
                "output-obs-step-alpha-straight"
            } else {
                "output-obs-step-alpha"
            });
            let note = ui.now_t("wb-output-hide-display-note");
            let sender = sender_name.clone();
            widget(
                Stack::column(0.0)
                    .gap_step(gap::step::TIGHT)
                    .width(LengthSpec::Fill),
            )
            .children((
                kit::callout(Tone::Accent, format!("{step1} · {step2}\n{note}")),
                widget(
                    Stack::row(0.0)
                        .gap_step(gap::step::TIGHT)
                        .wrap(true)
                        .align(AlignSpec::Center),
                )
                .children((
                    widget(
                        Button::new(
                            ui.tr("wb-copy-sender", &[("name", sender_name.as_str().into())]),
                        )
                        .icon(ti::COPY)
                        .kind(ButtonKind::Subtle)
                        .size(ControlSize::Small),
                    )
                    .key("input-output-copy-sender")
                    .on_cx(move |_, _: &Activate, cx| {
                        cx.dispatch_program_all(Msg::CopyText(sender.clone()));
                    }),
                    cfg!(windows).then(|| crate::ui::settings::spout_plugin(ui)),
                    make_sample_btn(),
                )),
            ))
            .into_any()
        },
    );

    let obs_btn = kit::settings_link_button(ui.now_t("wb-open-output-settings"), move |cx| {
        InputPopupPanel::None.show(cx);
        cx.dispatch_program_all(Msg::Window(WindowMsg::SettingsTarget {
            page: Page::StreamExtend,
            subtab: 0,
            advanced: false,
        }));
    })
    .key("input-output-open-settings");

    let window_rows = kit::rows(vec![
        switch_row(
            ui.now_t("window-history"),
            "input-win-toggle-history",
            move || ui.chrome.settings.with(|s| s.overlays.history.visible),
            |v| {
                Msg::Settings(SettingsMsg::SetOverlayVisible {
                    target: crate::windows::OverlayId::History,
                    visible: v,
                })
            },
        ),
        switch_row(
            ui.now_t("window-danmaku"),
            "input-win-toggle-danmaku",
            move || {
                ui.chrome
                    .settings
                    .with(|s| s.history.chat.separate && s.overlays.danmaku.visible)
            },
            |v| Msg::Settings(SettingsMsg::SetDanmakuSeparateAndVisible(v)),
        ),
        switch_row(
            ui.now_t("window-lyrics"),
            "input-win-toggle-lyrics",
            move || ui.chrome.settings.with(|s| s.overlays.lyrics.visible),
            |v| {
                Msg::Settings(SettingsMsg::SetOverlayVisible {
                    target: crate::windows::OverlayId::Lyrics,
                    visible: v,
                })
            },
        ),
        switch_row(
            ui.now_t("window-script"),
            "input-win-toggle-script",
            move || ui.input.script_window_open.get(),
            |_| Msg::Window(WindowMsg::Toggle(AppWindow::Script)),
        ),
    ]);

    let windows_card =
        widget(kit::card_frame(RadiusTier::Lg).width(LengthSpec::Fill)).children(window_rows);
    let custom_section = custom_overlays_block(ui);

    let lock_btn = widget(
        Button::new(ui.now_t("wb-lock-all"))
            .kind(ButtonKind::Subtle)
            .size(ControlSize::Small),
    )
    .key("input-win-lock-toggle")
    .bind(move |b: &mut Button| {
        let locked = ui.chrome.settings.with(|s| any_overlay_locked(s));
        let label = I18N.t_in(
            ui.chrome.locale.get(),
            if locked {
                "wb-unlock-all"
            } else {
                "wb-lock-all"
            },
        );
        if b.label != label {
            b.label = label;
        }
        b.icon = Some(if locked { ti::LOCK_OPEN } else { ti::LOCK });
    })
    .on_cx(move |_, _: &Activate, cx| {
        let any_locked = ui.chrome.settings.with_untracked(|s| any_overlay_locked(s));
        // Same rule as the label: lock or unlock every overlay, custom scenes included.
        cx.dispatch_program_all(Msg::Settings(SettingsMsg::SetOverlaysLockAll(!any_locked)));
    });

    // Asked twice: mid-stream, moving every overlay back breaks a window
    // capture in OBS.
    let reset_btn = crate::ui::kit::confirm(
        *ui,
        ui.now_t("wb-reset-positions-confirm"),
        ui.now_t("wb-reset-positions"),
        move |armed| {
            widget(
                Button::new(ui.now_t("wb-reset-positions"))
                    .icon(ti::REFRESH)
                    .kind(ButtonKind::Ghost)
                    .size(ControlSize::Small),
            )
            .key("input-win-reset-positions")
            .on(move |_: &Activate| armed.set(true))
            .into_any()
        },
        || Msg::Window(WindowMsg::ResetFloating),
    );

    let footer_actions = widget(
        Stack::row(0.0)
            .gap_step(gap::step::TIGHT)
            .wrap(true)
            .align(AlignSpec::Center)
            .width(LengthSpec::Fill),
    )
    .children((lock_btn, reset_btn, kit::spacer(), obs_btn));

    let body = widget(
        Stack::column(0.0)
            .gap_step(gap::step::GROUP)
            .width(LengthSpec::Fill),
    )
    .children((
        widget(
            Stack::column(0.0)
                .gap_step(gap::step::TIGHT)
                .width(LengthSpec::Fill),
        )
        .children((
            Type::Overline.view(ui.now_t("wb-output-section")),
            statuses,
            obs_steps,
        )),
        kit::rule(),
        widget(
            Stack::column(0.0)
                .gap_step(gap::step::TIGHT)
                .width(LengthSpec::Fill),
        )
        .children((
            Type::Overline.view(ui.now_t("wb-windows-section")),
            windows_card,
            custom_section,
        )),
    ))
    .into_any();

    overlay_card_shell_with_footer(
        "input-overlay-output",
        body,
        Some(footer_actions.into_any()),
    )
}

/// User-added custom scene overlays (`overlays.custom`): one visibility switch
/// each, plus quick add and a link to the full template/skin editor.
fn custom_overlays_block(ui: Ui) -> AnyView {
    let rows = dynamic(
        move || {
            ui.chrome.settings.with(|s| {
                s.overlays
                    .custom
                    .iter()
                    .map(|c| {
                        let label = c.label.trim();
                        let label = if label.is_empty() { &c.id } else { label };
                        (c.id.clone(), label.to_owned())
                    })
                    .collect::<Vec<_>>()
            })
        },
        move |items| {
            if items.is_empty() {
                return widget(Stack::column(0.0))
                    .key("input-custom-overlays-empty")
                    .into_any();
            }
            let rows = items
                .iter()
                .map(|(id, label)| {
                    let read_id = id.clone();
                    let write_id = id.clone();
                    switch_row(
                        label.clone(),
                        format!("input-win-toggle-custom-{id}"),
                        move || {
                            ui.chrome.settings.with(|s| {
                                s.overlays
                                    .custom
                                    .iter()
                                    .any(|c| c.id == read_id && c.overlay.visible)
                            })
                        },
                        move |v| {
                            let cid = write_id.clone();
                            Msg::Settings(SettingsMsg::SetOverlayVisible {
                                target: crate::windows::OverlayId::Custom(cid),
                                visible: v,
                            })
                        },
                    )
                })
                .collect();
            widget(kit::card_frame(RadiusTier::Lg).width(LengthSpec::Fill))
                .key("input-custom-overlays")
                .children(kit::rows(rows))
                .into_any()
        },
    );

    let add_btn = widget(
        Button::new(ui.now_t("windows-custom-add"))
            .icon(ti::PLUS)
            .icon_size(icon::SM)
            .kind(ButtonKind::Subtle)
            .size(ControlSize::Small),
    )
    .key("input-win-add-custom")
    .bind(move |b: &mut Button| {
        b.disabled = ui
            .chrome
            .settings
            .with(|s| s.overlays.custom.len() >= nanatype_settings::MAX_CUSTOM_OVERLAYS);
    })
    .on_cx(|_, _: &Activate, cx| {
        cx.dispatch_program_all(Msg::Settings(SettingsMsg::AddCustomOverlay {
            template: nanatype_template::TEMPLATE_NOW_PLAYING.into(),
        }));
    });

    let manage_btn = kit::settings_link_button(ui.now_t("wb-manage-custom-overlays"), move |cx| {
        InputPopupPanel::None.show(cx);
        cx.dispatch_program_all(crate::ui::settings::SettingsAnchor::CUSTOM_OVERLAYS.open(ui));
    })
    .key("input-win-manage-custom");

    widget(
        Stack::column(0.0)
            .gap_step(gap::step::TIGHT)
            .width(LengthSpec::Fill),
    )
    .children((
        rows,
        widget(
            Stack::row(0.0)
                .gap_step(gap::step::TIGHT)
                .wrap(true)
                .align(AlignSpec::Center)
                .width(LengthSpec::Fill),
        )
        .children((add_btn, kit::spacer(), manage_btn)),
    ))
    .into_any()
}

fn overlay_status_badge(
    ui: Ui,
    read: impl Fn() -> LinkState + Send + Sync + Copy + 'static,
) -> AnyView {
    let describe = move || controls::describe_link_state(ui.chrome.locale.get(), read());
    let (label, tone) = describe();
    widget(StatusBadge::new(label, tone).compact(true))
        .bind(move |b: &mut StatusBadge| {
            let (label, tone) = describe();
            let next: Arc<str> = label.into();
            if b.label != next {
                b.label = next;
            }
            b.tone = tone;
        })
        .into_any()
}
