use super::switch_row;
use super::*;

/// Merged Live Output & Windows management overlay card (`InputPopupPanel::Output`).
pub(in crate::ui::input) fn live_windows_card(ui: Ui) -> AnyView {
    let spout_label = ui.now_t("wb-spout-toggle");
    let spout_switch = widget(
        kit::compact_switch(ui.settings.with_untracked(|s| s.output.display.enabled))
            .accessible_name(spout_label.clone()),
    )
    .key("input-output-spout-toggle")
    .bind(move |s: &mut Switch| s.checked = ui.settings.with(|c| c.output.display.enabled))
    .on_cx(move |_, e: &ToggleChanged, cx| {
        let checked = e.checked;
        cx.dispatch_program_all(controls::edit(move |s| s.output.display.enabled = checked));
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
                overlay_status_badge(ui, move || ui.status.output.with(|o| o.display.clone())),
                spout_switch,
            ))
            .into_any(),
            switch_row(
                ui.now_t("window-display"),
                "input-output-display-toggle",
                move || ui.settings.with(|s| s.overlays.display.visible),
                |v| controls::edit(move |s| s.overlays.display.visible = v),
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
                ui.locale.get(),
                ui.settings.with(|s| {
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
                    cx.dispatch_program_all(controls::edit(|s| s.output.display.enabled = true));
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

    let obs_btn = widget(
        Button::new(ui.now_t("wb-open-output-settings"))
            .icon(ti::EXTERNAL_LINK)
            .icon_size(icon::SM)
            .kind(ButtonKind::Ghost)
            .size(ControlSize::Small),
    )
    .key("input-output-open-settings")
    .on_cx(move |_, _: &Activate, cx| {
        InputPopupPanel::None.show(ui, cx);
        cx.dispatch_program_all(Msg::Window(WindowMsg::SettingsTarget {
            page: Page::StreamExtend,
            subtab: 0,
            advanced: false,
        }));
    });

    let window_rows = kit::rows(vec![
        switch_row(
            ui.now_t("window-history"),
            "input-win-toggle-history",
            move || ui.settings.with(|s| s.overlays.history.visible),
            |v| controls::edit(move |s| s.overlays.history.visible = v),
        ),
        switch_row(
            ui.now_t("window-danmaku"),
            "input-win-toggle-danmaku",
            move || {
                ui.settings
                    .with(|s| s.history.chat.separate && s.overlays.danmaku.visible)
            },
            |v| {
                controls::edit(move |s| {
                    s.history.chat.separate = v;
                    s.overlays.danmaku.visible = v;
                })
            },
        ),
        switch_row(
            ui.now_t("window-script"),
            "input-win-toggle-script",
            move || ui.input.script_window_open.get(),
            |_| Msg::Window(WindowMsg::Toggle(WindowKind::Script)),
        ),
    ]);

    let windows_card =
        widget(kit::card_frame(RadiusTier::Lg).width(LengthSpec::Fill)).children(window_rows);

    let lock_btn = widget(
        Button::new(ui.now_t("wb-lock-all"))
            .kind(ButtonKind::Subtle)
            .size(ControlSize::Small),
    )
    .key("input-win-lock-toggle")
    .bind(move |b: &mut Button| {
        let locked = ui.settings.with(|s| any_overlay_locked(s));
        let label = I18N.t_in(
            ui.locale.get(),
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
        let any_locked = ui.settings.with_untracked(|s| any_overlay_locked(s));
        cx.dispatch_program_all(controls::edit(move |s| {
            let target = if any_locked {
                Lock::Interactive
            } else {
                Lock::Locked
            };
            for o in [
                &mut s.overlays.display,
                &mut s.overlays.peer_display,
                &mut s.overlays.history,
                &mut s.overlays.danmaku,
            ] {
                o.lock = target;
            }
        }));
    });

    let reset_btn = widget(
        Button::new(ui.now_t("wb-reset-positions"))
            .icon(ti::REFRESH)
            .kind(ButtonKind::Ghost)
            .size(ControlSize::Small),
    )
    .key("input-win-reset-positions")
    .on_cx(|_, _: &Activate, cx| {
        for kind in [
            WindowKind::Display,
            WindowKind::History,
            WindowKind::Danmaku,
            WindowKind::Script,
        ] {
            cx.dispatch_program_all(Msg::Window(WindowMsg::Reset(kind)));
        }
    });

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
        )),
    ))
    .into_any();

    overlay_card_shell_with_footer(
        "input-overlay-output",
        body,
        Some(footer_actions.into_any()),
    )
}

fn overlay_status_badge(
    ui: Ui,
    read: impl Fn() -> LinkState + Send + Sync + Copy + 'static,
) -> AnyView {
    let describe = move || {
        let locale = ui.locale.get();
        match read() {
            LinkState::Off => (I18N.t_in(locale, "int-status-off"), StatusTone::Neutral),
            LinkState::Connecting => (
                I18N.t_in(locale, "int-status-connecting"),
                StatusTone::Warning,
            ),
            LinkState::Connected(text) => (text, StatusTone::Success),
            LinkState::NeedsAuth => (
                I18N.t_in(locale, "int-status-needs-token"),
                StatusTone::Warning,
            ),
            LinkState::Error(text) => (text, StatusTone::Danger),
        }
    };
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
