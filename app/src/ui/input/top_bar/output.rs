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
            kit::switch_row(
                ui.now_t("wb-window-preview"),
                "input-output-display-toggle",
                move || ui.chrome.settings.with(|s| s.overlays.display.visible),
                |v| {
                    Msg::Settings(SettingsMsg::SetOverlayVisible {
                        target: crate::windows::OverlayId::Display,
                        visible: v,
                    })
                },
            ),
        ]));

    // OBS size linking reads the Spout2 sender's bounding box, so it only
    // means something while that output runs and OBS's WebSocket answers.
    let obs_notice = move || -> Option<String> {
        let spout_on = ui.chrome.settings.with(|s| s.output.display.enabled);
        if !spout_on {
            return Some(ui.now_t(if cfg!(target_os = "macos") {
                "wb-obs-link-needs-syphon"
            } else {
                "wb-obs-link-needs-spout"
            }));
        }
        let refused = ui.status.obs.with(|o| {
            matches!(
                o.status,
                nanatype_bridge::obs::ObsStatus::Error(nanatype_model::LinkFault::Refused)
            )
        });
        refused.then(|| ui.now_t("wb-obs-link-no-ws"))
    };
    let obs_card = widget(kit::card_frame(RadiusTier::Lg).width(LengthSpec::Fill))
        .key("input-output-obs-card")
        .children(kit::rows(vec![
            widget(
                Stack::column(0.0)
                    .gap_step(gap::step::TIGHT)
                    .padding_step(inset::step::CARD, inset::step::COMPACT_ROW_Y)
                    .width(LengthSpec::Fill),
            )
            .children((
                widget(
                    Stack::row(0.0)
                        .gap_step(gap::step::CONTROL)
                        .align(AlignSpec::Center)
                        .width(LengthSpec::Fill)
                        .with_layout(|l| {
                            l.min_height = Some(LengthSpec::Px(kit::COMPACT_ROW_MIN_H))
                        }),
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
                )),
                widget(Stack::column(0.0).width(LengthSpec::Fill))
                    .key("input-output-obs-notice")
                    .visible(move || obs_notice().is_some())
                    .children(dynamic(
                        move || (ui.chrome.locale.get(), obs_notice()),
                        move |(_, text)| {
                            kit::callout(Tone::Warning, text.clone().unwrap_or_default())
                        },
                    )),
            ))
            .into_any(),
        ]));

    let spout_plugin_btn = cfg!(windows)
        .then(|| crate::ui::settings::spout_plugin_with(ui, "wb-spout-plugin-download", true));

    let obs_btn = kit::settings_link_button(ui.now_t("wb-open-output-settings"), move |cx| {
        InputPopupPanel::None.show(cx);
        cx.dispatch_program_all(Msg::Window(WindowMsg::SettingsTarget {
            route: SettingsRoute::StreamExtend(StreamExtendTab::Output),
            advanced: false,
        }));
    })
    .key("input-output-open-settings");

    let window_rows = kit::rows(vec![
        kit::switch_row(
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
        kit::switch_row(
            ui.now_t("window-danmaku"),
            "input-win-toggle-danmaku",
            move || {
                ui.chrome
                    .settings
                    .with(|s| s.history.chat.separate && s.overlays.danmaku.visible)
            },
            |v| Msg::Settings(SettingsMsg::SetDanmakuSeparateAndVisible(v)),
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
    .children((lock_btn, reset_btn));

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
            super::overlay_card_header(
                Some(Type::Overline.view(ui.now_t("wb-output-section"))),
                obs_btn,
            ),
            spout_plugin_btn,
            statuses,
            obs_card,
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
