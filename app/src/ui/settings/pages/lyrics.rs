use nana_ui::runtime::TextInput;

use super::*;
use crate::msg::LyricsMsg;
use nanatype_settings::{
    LyricsInterludeBehavior, LyricsNoLyricsBehavior, LyricsProvider, LyricsRevealMode,
    LyricsSecondaryLine,
};

fn provider_label_key(provider: LyricsProvider) -> &'static str {
    match provider {
        LyricsProvider::Lrclib => "lyrics-source-lrclib",
        LyricsProvider::Netease => "lyrics-source-netease",
        LyricsProvider::QqMusic => "lyrics-source-qq-music",
    }
}

fn provider_order_row(
    ui: Ui,
    provider: LyricsProvider,
    enabled: bool,
    idx: Option<usize>,
    len: usize,
) -> Row {
    let toggle = widget(
        crate::ui::kit::compact_switch(enabled)
            .accessible_name(ui.now_t(provider_label_key(provider))),
    )
    .on_cx(move |_, e: &ToggleChanged, cx| {
        cx.dispatch_program_all(Msg::Settings(SettingsMsg::SetLyricsProviderEnabled {
            provider,
            enabled: e.checked,
        }));
    });

    let up = crate::ui::kit::icon_action(
        ti::ARROW_UP,
        ui.now_t("lyrics-provider-move-up"),
        enabled && idx.is_some_and(|i| i > 0),
        move || {
            Msg::Settings(SettingsMsg::MoveLyricsProvider {
                provider,
                delta: -1,
            })
        },
    );

    let down = crate::ui::kit::icon_action(
        ti::ARROW_DOWN,
        ui.now_t("lyrics-provider-move-down"),
        enabled && idx.is_some_and(|i| i + 1 < len),
        move || Msg::Settings(SettingsMsg::MoveLyricsProvider { provider, delta: 1 }),
    );

    let controls = widget(
        Stack::row(0.0)
            .gap_step(crate::ui::kit::gap::step::TIGHT)
            .align(AlignSpec::Center),
    )
    .children((up, down, toggle))
    .into_any();

    row(ui, provider_label_key(provider), None, controls)
}

fn providers_block(ui: Ui) -> Row {
    Row::inset(dynamic(
        move || ui.chrome.settings.with(|s| s.lyrics.providers.clone()),
        move |active| {
            let mut rows = Vec::new();
            let len = active.len();
            for (idx, &p) in active.iter().enumerate() {
                rows.push(provider_order_row(ui, p, true, Some(idx), len));
            }
            for p in LyricsProvider::ALL {
                if !active.contains(&p) {
                    rows.push(provider_order_row(ui, p, false, None, len));
                }
            }
            widget(Stack::column(0.0))
                .children(crate::ui::kit::rows(rows))
                .into_any()
        },
    ))
}

fn local_dir_row(ui: Ui) -> Row {
    let control = widget(
        Stack::row(0.0)
            .gap_step(crate::ui::kit::gap::step::TIGHT)
            .wrap(true)
            .align(AlignSpec::Center),
    )
    .children((
        widget({
            let mut st = crate::ui::kit::Type::Small.mono();
            Arc::make_mut(&mut st.layout).max_width =
                Some(LengthSpec::Px(crate::ui::kit::field::MD));
            Text::new(ui.now_t("lyrics-local-dir-none"))
                .style(st)
                .color(SemanticColorRole::Muted)
                .truncating()
        })
        .bind(move |t: &mut Text| {
            let next = ui.chrome.settings.with(|s| {
                s.lyrics
                    .local_dir
                    .clone()
                    .unwrap_or_else(|| I18N.t_in(ui.chrome.locale.get(), "lyrics-local-dir-none"))
            });
            if t.value != next {
                t.value = next;
            }
        }),
        button(ui, "lyrics-local-dir-pick", || {
            Msg::PickFile(FileTarget::LyricsFolder)
        }),
        widget(
            Button::new(ui.now_t("lyrics-local-dir-open"))
                .kind(ButtonKind::Subtle)
                .size(ControlSize::Small),
        )
        .visible(move || ui.chrome.settings.with(|s| s.lyrics.local_dir.is_some()))
        .on_cx(move |_, _: &Activate, cx| {
            if let Some(dir) = ui
                .chrome
                .settings
                .with_untracked(|s| s.lyrics.local_dir.clone())
            {
                cx.dispatch_program_all(Msg::OpenFolder(std::path::PathBuf::from(dir)));
            }
        }),
        widget(
            IconButton::new(ti::X, ui.now_t("lyrics-local-dir-clear"))
                .size(ControlSize::Small)
                .with_tooltip(ui.now_t("lyrics-local-dir-clear")),
        )
        .visible(move || ui.chrome.settings.with(|s| s.lyrics.local_dir.is_some()))
        .on_cx(|_, _: &Activate, cx| {
            cx.dispatch_program_all(Msg::Settings(SettingsMsg::SetLyricsLocalDir(None)));
        }),
    ))
    .into_any();

    row(
        ui,
        "lyrics-local-dir",
        Some("lyrics-local-dir-hint"),
        control,
    )
}

fn blocked_apps_rows(ui: Ui) -> Vec<Row> {
    let draft = signal(String::new());
    let chips = Row::inset(dynamic(
        move || ui.chrome.settings.with(|s| s.lyrics.blocked_apps.clone()),
        move |apps| {
            if apps.is_empty() {
                return widget(Stack::row(0.0).padding_step(
                    crate::ui::kit::inset::step::CARD,
                    crate::ui::kit::inset::step::COMPACT_ROW_Y,
                ))
                .children(widget(
                    Text::new(ui.now_t("lyrics-blocked-empty"))
                        .style(crate::ui::kit::Type::Small.style())
                        .color(SemanticColorRole::Muted),
                ))
                .into_any();
            }
            let items: Vec<AnyView> = apps
                .iter()
                .map(|app_id| {
                    let id_clone = app_id.clone();
                    let label = nanatype_lyrics::friendly_app_name(app_id);
                    widget(crate::ui::kit::tag_action_frame())
                        .children((
                            widget(
                                Text::new(label)
                                    .style(crate::ui::kit::Type::Small.style())
                                    .color(SemanticColorRole::Muted),
                            ),
                            crate::ui::kit::icon_action(
                                ti::X,
                                ui.now_t("lyrics-blocked-remove"),
                                true,
                                move || {
                                    Msg::Settings(SettingsMsg::RemoveLyricsBlockedApp(
                                        id_clone.clone(),
                                    ))
                                },
                            ),
                        ))
                        .into_any()
                })
                .collect();
            widget(
                Stack::row(0.0)
                    .gap_step(crate::ui::kit::gap::step::TIGHT)
                    .padding_step(
                        crate::ui::kit::inset::step::CARD,
                        crate::ui::kit::inset::step::COMPACT_ROW_Y,
                    )
                    .wrap(true)
                    .align(AlignSpec::Center)
                    .width(LengthSpec::Fill),
            )
            .children(items)
            .into_any()
        },
    ));

    let add_bar = widget(
        Stack::row(0.0)
            .gap_step(crate::ui::kit::gap::step::TIGHT)
            .wrap(true)
            .align(AlignSpec::Center),
    )
    .children((
        widget(Stack::row(0.0).width(LengthSpec::Px(crate::ui::kit::field::MD))).children(
            widget(
                crate::ui::kit::text_input("")
                    .placeholder(ui.now_t("lyrics-blocked-placeholder"))
                    .size(ControlSize::Small),
            )
            .bind(move |input: &mut TextInput| {
                let val = draft.get();
                if input.state.value.as_ref() != val.as_str() {
                    input.state.replace_value(val);
                }
            })
            .on(move |e: &TextChanged| {
                draft.set_if_changed(e.value.to_string());
            }),
        ),
        widget(
            Button::new(ui.now_t("lyrics-blocked-add"))
                .kind(ButtonKind::Subtle)
                .size(ControlSize::Small),
        )
        .on_cx(move |_, _: &Activate, cx| {
            let trimmed = draft.get_untracked().trim().to_owned();
            if !trimmed.is_empty() {
                draft.set(String::new());
                cx.dispatch_program_all(Msg::Settings(SettingsMsg::AddLyricsBlockedApp {
                    app_id: trimmed,
                    clear_pinned_if_match: false,
                }));
            }
        }),
        widget(
            Button::new(ui.now_t("lyrics-block-current"))
                .kind(ButtonKind::Ghost)
                .size(ControlSize::Small),
        )
        .visible(move || {
            ui.media.lyrics.with(|st| {
                st.app_id.as_ref().is_some_and(|id| {
                    ui.chrome.settings.with(|s| {
                        !s.lyrics
                            .blocked_apps
                            .iter()
                            .any(|b| b.eq_ignore_ascii_case(id))
                    })
                })
            })
        })
        .on_cx(move |_, _: &Activate, cx| {
            if let Some(app_id) = ui.media.lyrics.with_untracked(|st| st.app_id.clone()) {
                cx.dispatch_program_all(Msg::Settings(SettingsMsg::AddLyricsBlockedApp {
                    app_id,
                    clear_pinned_if_match: true,
                }));
            }
        }),
    ))
    .into_any();

    vec![
        row(
            ui,
            "lyrics-blocked-apps",
            Some("lyrics-blocked-apps-hint"),
            add_bar,
        ),
        chips,
    ]
}

pub(super) fn lyrics(ui: Ui) -> AnyView {
    let master_switch = widget(
        crate::ui::kit::compact_switch(ui.chrome.settings.with_untracked(|s| s.lyrics.enabled))
            .accessible_name(ui.now_t("lyrics-enabled")),
    )
    .bind(move |sw: &mut Switch| {
        sw.checked = ui.chrome.settings.with(|s| s.lyrics.enabled);
    })
    .on_cx(|_, _: &ToggleChanged, cx| {
        cx.dispatch_program_all(Msg::Lyrics(LyricsMsg::ToggleEnabled));
    })
    .into_any();

    let display_mode_opts = select_keys(
        ui,
        &[
            ("classic", "lyrics-display-mode-classic"),
            (
                nanatype_template::TEMPLATE_SUBTITLE_LINE,
                "lyrics-display-mode-subtitle-line",
            ),
            (
                nanatype_template::TEMPLATE_NOW_PLAYING,
                "lyrics-display-mode-now-playing",
            ),
            (
                nanatype_template::TEMPLATE_LYRICS,
                "lyrics-display-mode-lyrics",
            ),
        ],
    );

    let secondary_opts = select_keys(
        ui,
        &[
            ("translation", "lyrics-secondary-translation"),
            ("romaji", "lyrics-secondary-romaji"),
            ("next_line", "lyrics-secondary-next-line"),
            ("off", "lyrics-secondary-off"),
        ],
    );

    let reveal_opts = select_keys(
        ui,
        &[
            ("smart", "lyrics-reveal-smart"),
            ("line", "lyrics-reveal-line"),
            ("adaptive_typewriter", "lyrics-reveal-typewriter"),
        ],
    );

    let no_lyrics_opts = select_keys(
        ui,
        &[
            ("show_track", "lyrics-no-lyrics-show-track"),
            ("hide", "lyrics-no-lyrics-hide"),
        ],
    );

    let interlude_opts = select_keys(
        ui,
        &[
            ("hide", "lyrics-interlude-hide"),
            ("music_note", "lyrics-interlude-music-note"),
        ],
    );

    let spout_key = if cfg!(target_os = "macos") {
        "output-syphon"
    } else {
        "output-spout"
    };

    let general_section = section(
        ui,
        "lyrics-section-general",
        vec![
            row(
                ui,
                "lyrics-enabled",
                Some("lyrics-enabled-hint"),
                master_switch,
            ),
            row(
                ui,
                "window-lyrics",
                None,
                switch(
                    ui,
                    |s| s.overlays.lyrics.visible,
                    |visible| SettingsMsg::SetOverlayVisible {
                        target: crate::windows::OverlayId::Lyrics,
                        visible,
                    },
                ),
            ),
            row(
                ui,
                spout_key,
                None,
                switch(
                    ui,
                    |s| s.output.lyrics.enabled,
                    |enabled| SettingsMsg::SetOutputEnabled {
                        target: crate::windows::OverlayId::Lyrics,
                        enabled,
                    },
                ),
            ),
        ],
    );

    let appearance_section = section_with(
        ui,
        "lyrics-section-appearance",
        vec![
            (
                row(
                    ui,
                    "lyrics-display-mode",
                    Some("lyrics-display-mode-hint"),
                    segmented(
                        ui,
                        display_mode_opts,
                        |s| match s.overlays.lyrics.template.as_deref() {
                            None | Some("") => "classic".to_owned(),
                            Some(id) => id.to_owned(),
                        },
                        |v| SettingsMsg::SetOverlayTemplate {
                            target: crate::windows::OverlayId::Lyrics,
                            template: (v != "classic").then(|| v.to_owned()),
                        },
                    ),
                ),
                None,
            ),
            // Its skin, size and the template's own options sit with the
            // other components, once the window is one of them.
            shown_if(
                row(
                    ui,
                    "lyrics-look",
                    Some("lyrics-look-hint"),
                    widget(
                        Button::new(ui.now_t("lyrics-look-open"))
                            .size(ControlSize::Small)
                            .kind(ButtonKind::Subtle),
                    )
                    .key("lyrics-look-open")
                    .on_cx(|_, _: &Activate, cx| {
                        cx.dispatch_program_all(Msg::Window(WindowMsg::SettingsComponent(
                            crate::windows::OverlayId::Lyrics,
                            crate::ui::settings::EditTab::Look,
                        )));
                    })
                    .into_any(),
                ),
                move || ui.chrome.settings.with(|s| s.lyrics.enabled),
            ),
            (
                row(
                    ui,
                    "lyrics-show-nameplate",
                    None,
                    switch(
                        ui,
                        |s| s.lyrics.show_nameplate,
                        SettingsMsg::SetLyricsShowNameplate,
                    ),
                ),
                None,
            ),
            (
                row(
                    ui,
                    "lyrics-secondary-line",
                    Some("lyrics-secondary-line-hint"),
                    select(
                        ui,
                        secondary_opts,
                        |s| s.lyrics.secondary_line.key().to_owned(),
                        |v| {
                            SettingsMsg::SetLyricsSecondaryLine(
                                LyricsSecondaryLine::from_key(v).unwrap_or_default(),
                            )
                        },
                    ),
                ),
                None,
            ),
        ],
    );

    let playback_section = section(
        ui,
        "lyrics-section-playback",
        vec![
            row(
                ui,
                "lyrics-reveal-mode",
                Some("lyrics-reveal-mode-hint"),
                select(
                    ui,
                    reveal_opts,
                    |s| s.lyrics.reveal_mode.key().to_owned(),
                    |v| {
                        SettingsMsg::SetLyricsRevealMode(
                            LyricsRevealMode::from_key(v).unwrap_or_default(),
                        )
                    },
                ),
            ),
            row(
                ui,
                "lyrics-pause-hide",
                Some("lyrics-pause-hide-hint"),
                number_unit(
                    ui,
                    (0.0, 60.0),
                    "unit-seconds",
                    |s| f64::from(s.lyrics.pause_hide_secs),
                    |v| SettingsMsg::SetLyricsPauseHideSecs(v.round().clamp(0.0, 60.0) as u16),
                ),
            ),
            row(
                ui,
                "lyrics-no-lyrics",
                None,
                select(
                    ui,
                    no_lyrics_opts,
                    |s| s.lyrics.no_lyrics.key().to_owned(),
                    |v| {
                        SettingsMsg::SetLyricsNoLyrics(
                            LyricsNoLyricsBehavior::from_key(v).unwrap_or_default(),
                        )
                    },
                ),
            ),
            row(
                ui,
                "lyrics-interlude",
                None,
                select(
                    ui,
                    interlude_opts,
                    |s| s.lyrics.interlude.key().to_owned(),
                    |v| {
                        SettingsMsg::SetLyricsInterlude(
                            LyricsInterludeBehavior::from_key(v).unwrap_or_default(),
                        )
                    },
                ),
            ),
            row(
                ui,
                "lyrics-interlude-gap",
                Some("lyrics-interlude-gap-hint"),
                number_unit(
                    ui,
                    (2.0, 30.0),
                    "unit-seconds",
                    |s| f64::from(s.lyrics.interlude_gap_ms) / 1000.0,
                    |v| {
                        SettingsMsg::SetLyricsInterludeGapMs(
                            (v.round().clamp(2.0, 30.0) as u32).saturating_mul(1000),
                        )
                    },
                ),
            ),
        ],
    );

    let sources_section = section(
        ui,
        "lyrics-section-sources",
        vec![
            providers_block(ui),
            local_dir_row(ui),
            row(
                ui,
                "lyrics-clear-cache",
                Some("lyrics-clear-cache-hint"),
                button(ui, "lyrics-clear-cache", || {
                    Msg::Lyrics(LyricsMsg::ClearCache)
                }),
            ),
        ],
    );

    let mut filtering_rows = vec![
        row(
            ui,
            "lyrics-filter-browsers",
            Some("lyrics-filter-browsers-hint"),
            switch(
                ui,
                |s| s.lyrics.filter_browsers,
                SettingsMsg::SetLyricsFilterBrowsers,
            ),
        ),
        row(
            ui,
            "lyrics-player-label",
            Some("lyrics-player-hint"),
            live_select(
                ui,
                move || {
                    let auto = I18N.t_in(ui.chrome.locale.get(), "lyrics-player-auto");
                    let pinned = ui.chrome.settings.with(|s| s.lyrics.pinned_app.clone());
                    ui.media.lyrics.with(|st| {
                        crate::app::lyrics::player_options(st, pinned.as_deref(), auto, false)
                    })
                },
                |s| s.lyrics.pinned_app.clone().unwrap_or_default(),
                |v| {
                    let trimmed = v.trim();
                    SettingsMsg::SetLyricsPinnedApp(
                        (!trimmed.is_empty()).then(|| trimmed.to_owned()),
                    )
                },
            ),
        ),
    ];
    filtering_rows.extend(blocked_apps_rows(ui));
    let filtering_section = section(ui, "lyrics-section-filtering", filtering_rows);

    crate::ui::kit::sections((
        anchor("lyrics-mode", general_section),
        appearance_section,
        playback_section,
        anchor("lyrics-sources", sources_section),
        anchor("lyrics-players", filtering_section),
    ))
}
