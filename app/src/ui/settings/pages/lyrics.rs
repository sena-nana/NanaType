use nana_ui::runtime::TextInput;

use super::*;
use crate::msg::LyricsMsg;
use nanatype_settings::{
    LyricsInterludeBehavior, LyricsNoLyricsBehavior, LyricsProvider, LyricsRevealMode,
    LyricsSecondaryLine, LyricsSingleLineMode,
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
        let on = e.checked;
        cx.dispatch_program_all(edit(move |s| {
            let list = &mut s.lyrics.providers;
            if on {
                if !list.contains(&provider) {
                    list.push(provider);
                }
            } else {
                list.retain(|p| *p != provider);
            }
        }));
    });

    let up = crate::ui::kit::icon_action(
        ti::ARROW_UP,
        ui.now_t("lyrics-provider-move-up"),
        enabled && idx.is_some_and(|i| i > 0),
        move || {
            edit(move |s| {
                if let Some(pos) = s.lyrics.providers.iter().position(|p| *p == provider)
                    && pos > 0
                {
                    s.lyrics.providers.swap(pos - 1, pos);
                }
            })
        },
    );

    let down = crate::ui::kit::icon_action(
        ti::ARROW_DOWN,
        ui.now_t("lyrics-provider-move-down"),
        enabled && idx.is_some_and(|i| i + 1 < len),
        move || {
            edit(move |s| {
                if let Some(pos) = s.lyrics.providers.iter().position(|p| *p == provider)
                    && pos + 1 < s.lyrics.providers.len()
                {
                    s.lyrics.providers.swap(pos, pos + 1);
                }
            })
        },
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
        move || ui.settings.with(|s| s.lyrics.providers.clone()),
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
            let next = ui.settings.with(|s| {
                s.lyrics
                    .local_dir
                    .clone()
                    .unwrap_or_else(|| I18N.t_in(ui.locale.get(), "lyrics-local-dir-none"))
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
        .visible(move || ui.settings.with(|s| s.lyrics.local_dir.is_some()))
        .on_cx(move |_, _: &Activate, cx| {
            if let Some(dir) = ui.settings.with_untracked(|s| s.lyrics.local_dir.clone()) {
                cx.dispatch_program_all(Msg::OpenFolder(std::path::PathBuf::from(dir)));
            }
        }),
        widget(
            IconButton::new(ti::X, ui.now_t("lyrics-local-dir-clear"))
                .size(ControlSize::Small)
                .with_tooltip(ui.now_t("lyrics-local-dir-clear")),
        )
        .visible(move || ui.settings.with(|s| s.lyrics.local_dir.is_some()))
        .on_cx(|_, _: &Activate, cx| {
            cx.dispatch_program_all(edit(|s| s.lyrics.local_dir = None));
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
        move || ui.settings.with(|s| s.lyrics.blocked_apps.clone()),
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
                                    let target = id_clone.clone();
                                    edit(move |s| {
                                        s.lyrics
                                            .blocked_apps
                                            .retain(|item| !item.eq_ignore_ascii_case(&target));
                                    })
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
                cx.dispatch_program_all(edit(move |s| {
                    if !s
                        .lyrics
                        .blocked_apps
                        .iter()
                        .any(|a| a.eq_ignore_ascii_case(&trimmed))
                    {
                        s.lyrics.blocked_apps.push(trimmed);
                    }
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
                    ui.settings.with(|s| {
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
                cx.dispatch_program_all(edit(move |s| {
                    if !s
                        .lyrics
                        .blocked_apps
                        .iter()
                        .any(|b| b.eq_ignore_ascii_case(&app_id))
                    {
                        s.lyrics.blocked_apps.push(app_id.clone());
                    }
                    if s.lyrics
                        .pinned_app
                        .as_deref()
                        .is_some_and(|p| p.eq_ignore_ascii_case(&app_id))
                    {
                        s.lyrics.pinned_app = None;
                    }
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
        crate::ui::kit::compact_switch(ui.settings.with_untracked(|s| s.lyrics.enabled))
            .accessible_name(ui.now_t("lyrics-enabled")),
    )
    .bind(move |sw: &mut Switch| {
        sw.checked = ui.settings.with(|s| s.lyrics.enabled);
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
                nanatype_theme::TEMPLATE_NOW_PLAYING,
                "lyrics-display-mode-now-playing",
            ),
            (
                nanatype_theme::TEMPLATE_LYRICS,
                "lyrics-display-mode-lyrics",
            ),
        ],
    );

    let single_line_opts = select_keys(
        ui,
        &[
            ("follow", "lyrics-single-line-follow"),
            ("on", "lyrics-single-line-on"),
            ("off", "lyrics-single-line-off"),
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
                    |s, v| s.overlays.lyrics.visible = v,
                ),
            ),
            row(
                ui,
                spout_key,
                None,
                switch(
                    ui,
                    |s| s.output.lyrics.enabled,
                    |s, v| s.output.lyrics.enabled = v,
                ),
            ),
        ],
    );

    let skin_override = dynamic(
        move || {
            let (tmpl, force_uni) = ui.settings.with(|s| {
                (
                    s.overlays.lyrics.template.clone(),
                    s.overlays.lyrics.force_universal_template,
                )
            });
            (
                ui.media.skins.with(|r| Arc::as_ptr(r) as usize),
                ui.external_templates.with(|e| Arc::as_ptr(e) as usize),
                ui.skin.with(|sk| Arc::as_ptr(sk) as usize),
                tmpl,
                force_uni,
                ui.locale.get(),
            )
        },
        move |&(_, _, _, _, _, locale)| {
            let external = ui.external_templates.get_untracked();
            let global_skin = ui.skin.get_untracked();
            let check_for_skin = |sk: &nanatype_theme::Skin| -> Option<String> {
                let resolved = ui.settings.with_untracked(|s| {
                    crate::canvas::Canvas::Lyrics.template(s, sk, Some(&*external))
                });
                let compat = crate::ui::scene::check_skin_template(sk, resolved.spec);
                crate::ui::scene::format_compat_short(&compat, locale)
            };
            let mut follow = SelectOption::new(
                String::new(),
                crate::ui::I18N.t_in(locale, "lyrics-skin-override-follow"),
            );
            if let Some(reason) = check_for_skin(&global_skin) {
                follow = follow.hint(reason).disabled(true);
            }
            let mut opts = vec![follow];
            ui.media.skins.with_untracked(|rows| {
                for r in rows.iter() {
                    let Some(skin) = r.skin.as_ref() else {
                        continue;
                    };
                    let mut opt = SelectOption::new(r.id.clone(), r.name.clone());
                    if let Some(reason) = check_for_skin(skin) {
                        opt = opt.hint(reason).disabled(true);
                    }
                    opts.push(opt);
                }
            });
            widget(Stack::row(0.0).width(LengthSpec::Px(crate::ui::kit::field::MD)))
                .children(
                    widget(
                        Select::new(Some(ui.settings.with_untracked(|s| {
                            s.overlays.lyrics.skin.clone().unwrap_or_default()
                        })))
                        .options(opts)
                        .size(ControlSize::Small),
                    )
                    .bind(move |s: &mut Select| {
                        let v: Arc<str> = ui
                            .settings
                            .with(|x| x.overlays.lyrics.skin.clone().unwrap_or_default())
                            .into();
                        if s.value.as_ref() != Some(&v) {
                            s.value = Some(v);
                        }
                    })
                    .on_cx(move |_, e: &SelectChanged, cx| {
                        let v = e.value.to_string();
                        let ext = ui.external_templates.get_untracked();
                        let candidate_skin = if v.is_empty() {
                            Some(ui.skin.get_untracked())
                        } else {
                            ui.media.skins.with_untracked(|rows| {
                                rows.iter().find(|r| r.id == v).and_then(|r| r.skin.clone())
                            })
                        };
                        if let Some(sk) = candidate_skin {
                            let resolved = ui.settings.with_untracked(|s| {
                                crate::canvas::Canvas::Lyrics.template(s, &sk, Some(&*ext))
                            });
                            let compat = crate::ui::scene::check_skin_template(&sk, resolved.spec);
                            if !compat.compatible {
                                return;
                            }
                        }
                        cx.dispatch_program_all(edit(move |s| {
                            s.overlays.lyrics.skin = (!v.is_empty()).then(|| v.to_owned());
                        }));
                    }),
                )
                .into_any()
        },
    )
    .into_any();

    let lyrics_compat_message = move || -> Option<String> {
        let locale = ui.locale.get();
        let skin = ui.lyrics_skin.get();
        let external = ui.external_templates.get();
        let resolved = ui
            .settings
            .with(|s| crate::canvas::Canvas::Lyrics.template(s, &skin, Some(&*external)));
        let compat = crate::ui::scene::check_skin_template(&skin, resolved.spec);
        crate::ui::scene::format_compat_reason(&resolved.id, &compat, locale)
    };
    let lyrics_compat_row = shown_if(
        block(dynamic(lyrics_compat_message, move |msg| {
            msg.as_ref()
                .map(|text| crate::ui::kit::callout(crate::ui::kit::Tone::Danger, text.clone()))
        })),
        move || lyrics_compat_message().is_some(),
    );

    // Folded away while the window's template declares no params.
    let lyrics_params_row = shown_if(block(lyrics_template_params(ui)), move || {
        let skin = ui.lyrics_skin.get();
        let external = ui.external_templates.get();
        ui.settings.with(|s| {
            !crate::canvas::Canvas::Lyrics
                .template(s, &skin, Some(&*external))
                .spec
                .params
                .is_empty()
        })
    });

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
                            Some("now_playing") => nanatype_theme::TEMPLATE_NOW_PLAYING.to_owned(),
                            Some("lyrics") => nanatype_theme::TEMPLATE_LYRICS.to_owned(),
                            Some(id) => id.to_owned(),
                        },
                        |s, v| {
                            let template = (v != "classic").then(|| v.to_owned());
                            if s.overlays.lyrics.template != template {
                                s.overlays.lyrics.template = template;
                                // Another template's params mean nothing here.
                                s.overlays.lyrics.template_params.clear();
                            }
                        },
                    ),
                ),
                None,
            ),
            lyrics_params_row,
            (
                row(
                    ui,
                    "lyrics-skin-override",
                    Some("lyrics-skin-override-hint"),
                    skin_override,
                ),
                None,
            ),
            (
                row(
                    ui,
                    "lyrics-force-universal",
                    Some("lyrics-force-universal-hint"),
                    switch(
                        ui,
                        |s| s.overlays.lyrics.force_universal_template,
                        |s, v| s.overlays.lyrics.force_universal_template = v,
                    ),
                ),
                None,
            ),
            lyrics_compat_row,
            (
                row(
                    ui,
                    "lyrics-single-line",
                    None,
                    segmented(
                        ui,
                        single_line_opts,
                        |s| s.lyrics.single_line.key().to_owned(),
                        |s, v| {
                            if let Some(m) = LyricsSingleLineMode::from_key(v) {
                                s.lyrics.single_line = m;
                            }
                        },
                    ),
                ),
                None,
            ),
            (
                row(
                    ui,
                    "lyrics-show-nameplate",
                    None,
                    switch(
                        ui,
                        |s| s.lyrics.show_nameplate,
                        |s, v| s.lyrics.show_nameplate = v,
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
                        |s, v| {
                            if let Some(mode) = LyricsSecondaryLine::from_key(v) {
                                s.lyrics.secondary_line = mode;
                            }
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
                    |s, v| {
                        if let Some(mode) = LyricsRevealMode::from_key(v) {
                            s.lyrics.reveal_mode = mode;
                        }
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
                    |s, v| s.lyrics.pause_hide_secs = v.round().clamp(0.0, 60.0) as u16,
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
                    |s, v| {
                        if let Some(b) = LyricsNoLyricsBehavior::from_key(v) {
                            s.lyrics.no_lyrics = b;
                        }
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
                    |s, v| {
                        if let Some(b) = LyricsInterludeBehavior::from_key(v) {
                            s.lyrics.interlude = b;
                        }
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
                    |s, v| {
                        s.lyrics.interlude_gap_ms =
                            (v.round().clamp(2.0, 30.0) as u32).saturating_mul(1000);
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
                |s, v| s.lyrics.filter_browsers = v,
            ),
        ),
        row(
            ui,
            "lyrics-player-label",
            Some("lyrics-player-hint"),
            live_select(
                ui,
                move || {
                    let auto = I18N.t_in(ui.locale.get(), "lyrics-player-auto");
                    let pinned = ui.settings.with(|s| s.lyrics.pinned_app.clone());
                    ui.media.lyrics.with(|st| {
                        crate::app::lyrics::player_options(st, pinned.as_deref(), auto, false)
                    })
                },
                |s| s.lyrics.pinned_app.clone().unwrap_or_default(),
                |s, v| {
                    let trimmed = v.trim();
                    s.lyrics.pinned_app = (!trimmed.is_empty()).then(|| trimmed.to_owned());
                },
            ),
        ),
    ];
    filtering_rows.extend(blocked_apps_rows(ui));
    let filtering_section = section(ui, "lyrics-section-filtering", filtering_rows);

    crate::ui::kit::sections((
        general_section,
        appearance_section,
        playback_section,
        sources_section,
        filtering_section,
    ))
}

/// The params the lyrics window's template declares (its presets included),
/// rebuilt when the window switches template or skin.
fn lyrics_template_params(ui: Ui) -> AnyView {
    dynamic(
        move || {
            let (template, force_universal) = ui.settings.with(|s| {
                (
                    s.overlays.lyrics.template.clone(),
                    s.overlays.lyrics.force_universal_template,
                )
            });
            // Pointers, so editing a param (a settings change) keeps the panel.
            (
                template,
                force_universal,
                ui.lyrics_skin.with(|sk| Arc::as_ptr(sk) as usize),
                ui.external_templates.with(|e| Arc::as_ptr(e) as usize),
            )
        },
        move |_| {
            let (skin, external) = nana_ui::runtime::view::untrack(|| {
                (ui.lyrics_skin.get(), ui.external_templates.get())
            });
            let spec = ui.settings.with_untracked(|s| {
                Arc::new(
                    crate::canvas::Canvas::Lyrics
                        .template(s, &skin, Some(&*external))
                        .spec
                        .clone(),
                )
            });
            crate::ui::param_controls::overlay_view(
                *ui,
                crate::ui::param_controls::OverlayRef::Lyrics,
                spec,
            )
        },
    )
    .into_any()
}
