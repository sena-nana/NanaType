use super::*;
use crate::msg::WindowMsg;

/// The overlay windows, one group each, in page order.
pub(super) const OVERLAYS: [WindowKind; 5] = [
    WindowKind::Display,
    WindowKind::Lyrics,
    WindowKind::History,
    WindowKind::Danmaku,
    WindowKind::Input,
];

/// The group title of `kind`'s window.
fn title_key(kind: WindowKind) -> &'static str {
    match kind {
        WindowKind::Display => "windows-display",
        WindowKind::Lyrics => "windows-lyrics",
        WindowKind::History => "windows-history",
        WindowKind::Danmaku => "windows-danmaku",
        _ => "windows-input",
    }
}

/// What assistive technology calls a control: its row's setting and its
/// group's window ("Always on top: History"), as every group repeats the
/// same row labels.
pub(super) fn cell_name(ui: Ui, line_key: &str, kind: WindowKind) -> String {
    I18N.tr_in(
        ui.locale.get_untracked(),
        "windows-cell-name",
        &[
            ("setting", ui.now_t(line_key).into()),
            ("window", ui.now_t(title_key(kind)).into()),
        ],
    )
}

/// A switch bound to one field of `kind`'s overlay settings.
pub(super) fn overlay_switch(
    ui: Ui,
    kind: WindowKind,
    line_key: &str,
    get: fn(&nanatype_settings::OverlaySettings) -> bool,
    set: fn(&mut nanatype_settings::OverlaySettings, bool),
) -> AnyView {
    let read = move |s: &Settings| kind.overlay(s).is_some_and(get);
    widget(
        crate::ui::kit::compact_switch(read(&ui.settings.get_untracked()))
            .accessible_name(cell_name(ui, line_key, kind)),
    )
    .bind(move |s: &mut Switch| s.checked = ui.settings.with(|x| read(x)))
    .on_cx(move |_, e: &ToggleChanged, cx| {
        let v = e.checked;
        cx.dispatch_program_all(edit(move |s| {
            if let Some(o) = kind.overlay_mut(s) {
                set(o, v);
            }
        }));
    })
    .into_any()
}

/// A select bound to one field of `kind`'s overlay
/// settings; options are `(value, message key)`.
pub(super) fn overlay_select(
    ui: Ui,
    kind: WindowKind,
    line_key: &str,
    options: &[(&'static str, &'static str)],
    get: fn(&nanatype_settings::OverlaySettings) -> &'static str,
    set: fn(&mut nanatype_settings::OverlaySettings, &str),
) -> AnyView {
    let read = move |s: &Settings| kind.overlay(s).map_or("", get);
    let opts: Vec<SelectOption> = select_keys(ui, options)
        .into_iter()
        .map(|(v, l)| SelectOption::new(v, l))
        .collect();
    widget(Stack::row(0.0).width(LengthSpec::Px(field::MD)))
        .children(
            widget(
                Select::new(Some(read(&ui.settings.get_untracked()).to_owned()))
                    .options(opts)
                    .accessible_name(cell_name(ui, line_key, kind))
                    .size(ControlSize::Small),
            )
            .bind(move |s: &mut Select| {
                let v: Arc<str> = ui.settings.with(|x| read(x)).into();
                if s.value.as_ref() != Some(&v) {
                    s.value = Some(v);
                }
            })
            .on_cx(move |_, e: &SelectChanged, cx| {
                let v = e.value.to_string();
                cx.dispatch_program_all(edit(move |s| {
                    if let Some(o) = kind.overlay_mut(s) {
                        set(o, &v);
                    }
                }));
            }),
        )
        .into_any()
}

/// One overlay window's basic settings: shown, interaction, on top and its size.
fn window_group(ui: Ui, kind: WindowKind) -> AnyView {
    let overlay = kind != WindowKind::Input;
    let visible_control = if overlay {
        overlay_switch(
            ui,
            kind,
            "windows-visible",
            |o| o.visible,
            |o, v| o.visible = v,
        )
    } else {
        widget(
            crate::ui::kit::compact_switch(ui.input.shown.get_untracked())
                .accessible_name(cell_name(ui, "windows-visible", kind)),
        )
        .bind(move |s: &mut Switch| s.checked = ui.input.shown.get())
        .on_cx(|_, e: &ToggleChanged, cx| {
            let msg = if e.checked {
                Msg::Window(WindowMsg::Show(WindowKind::Input))
            } else {
                Msg::Window(WindowMsg::HideInput)
            };
            cx.dispatch_program_all(msg);
        })
        .into_any()
    };
    let mut rows = vec![row(ui, "windows-visible", None, visible_control)];
    if overlay {
        rows.push(row(
            ui,
            "windows-lock",
            Some("windows-lock-tip"),
            overlay_select(
                ui,
                kind,
                "windows-lock",
                &[
                    ("interactive", "windows-lock-interactive"),
                    ("locked", "windows-lock-locked-short"),
                ],
                |o| match o.lock {
                    Lock::Locked => "locked",
                    Lock::Interactive => "interactive",
                },
                |o, v| {
                    o.lock = if v == "locked" {
                        Lock::Locked
                    } else {
                        Lock::Interactive
                    }
                },
            ),
        ));
    }
    rows.push(row(
        ui,
        "windows-on-top",
        None,
        overlay_switch(
            ui,
            kind,
            "windows-on-top",
            |o| o.always_on_top,
            |o, v| o.always_on_top = v,
        ),
    ));
    rows.push(row(ui, "windows-size", None, size_control(ui, kind)));
    section(ui, title_key(kind), rows)
}

/// A select bound to one field of an overlay window's shared config;
/// options are `(value, message key)`.
fn overlay_window_select(
    ui: Ui,
    target: crate::windows::OverlayId,
    accessible_name: String,
    options: &[(&'static str, &'static str)],
    get: fn(&nanatype_settings::OverlayWindowConfig) -> &'static str,
    set: fn(&mut nanatype_settings::OverlayWindowConfig, &str),
) -> AnyView {
    let target_init = target.clone();
    let target_bind = target.clone();
    let opts: Vec<SelectOption> = select_keys(ui, options)
        .into_iter()
        .map(|(v, l)| SelectOption::new(v, l))
        .collect();
    widget(Stack::row(0.0).width(LengthSpec::Px(field::MD)))
        .children(
            widget(
                Select::new(Some(
                    ui.settings
                        .with_untracked(|s| target_init.window_config(s).map_or("", get))
                        .to_owned(),
                ))
                .options(opts)
                .accessible_name(accessible_name)
                .size(ControlSize::Small),
            )
            .bind(move |s: &mut Select| {
                let v: Arc<str> = ui
                    .settings
                    .with(|x| target_bind.window_config(x).map_or("", get))
                    .into();
                if s.value.as_ref() != Some(&v) {
                    s.value = Some(v);
                }
            })
            .on_cx(move |_, e: &SelectChanged, cx| {
                let v = e.value.to_string();
                let target = target.clone();
                cx.dispatch_program_all(edit(move |s| {
                    if let Some(o) = target.window_config_mut(s) {
                        set(o, &v);
                    }
                }));
            }),
        )
        .into_any()
}

fn background_rows_for(
    ui: Ui,
    target: crate::windows::OverlayId,
    bg_name: String,
    chroma_name: String,
) -> [(Row, Shown); 2] {
    let target_vis = target.clone();
    [
        (
            row(
                ui,
                "windows-background",
                Some("windows-background-tip"),
                overlay_window_select(
                    ui,
                    target.clone(),
                    bg_name,
                    &[
                        ("transparent", "windows-background-transparent"),
                        ("chroma", "windows-background-chroma"),
                    ],
                    |o| match o.background {
                        CaptureBackground::Transparent => "transparent",
                        CaptureBackground::Chroma { .. } => "chroma",
                    },
                    |o, v| {
                        o.background = if v == "chroma" {
                            CaptureBackground::Chroma {
                                color: nanatype_model::Rgba8::rgb(0, 255, 0), // design-tokens: data
                            }
                        } else {
                            CaptureBackground::Transparent
                        }
                    },
                ),
            ),
            None,
        ),
        shown_if(
            row(
                ui,
                "windows-chroma-color",
                None,
                overlay_window_select(
                    ui,
                    target,
                    chroma_name,
                    &[
                        ("green", "windows-chroma-green"),
                        ("blue", "windows-chroma-blue"),
                        ("magenta", "windows-chroma-magenta"),
                    ],
                    |o| match o.background {
                        CaptureBackground::Chroma { color } if color.g == 0 && color.r == 0 => {
                            "blue"
                        }
                        CaptureBackground::Chroma { color } if color.g == 0 && color.r > 0 => {
                            "magenta"
                        }
                        _ => "green",
                    },
                    |o, v| {
                        o.background = CaptureBackground::Chroma {
                            color: match v {
                                "blue" => nanatype_model::Rgba8::rgb(0, 0, 255), // design-tokens: data
                                "magenta" => nanatype_model::Rgba8::rgb(255, 0, 255), // design-tokens: data
                                _ => nanatype_model::Rgba8::rgb(0, 255, 0), // design-tokens: data
                            },
                        }
                    },
                ),
            ),
            move || {
                ui.settings.with(|s| {
                    target_vis
                        .window_config(s)
                        .is_some_and(|o| matches!(o.background, CaptureBackground::Chroma { .. }))
                })
            },
        ),
    ]
}

fn window_advanced_group(ui: Ui, kind: WindowKind) -> AnyView {
    let display = matches!(kind, WindowKind::Display | WindowKind::Lyrics);
    let target = crate::windows::OverlayId::from_kind(kind).expect("overlay window");
    let mut rows: Vec<(Row, Shown)> = background_rows_for(
        ui,
        target,
        cell_name(ui, "windows-background", kind),
        cell_name(ui, "windows-chroma-color", kind),
    )
    .into_iter()
    .collect();
    if display {
        rows.push((
            row(
                ui,
                "windows-vertical-text",
                Some("windows-vertical-text-tip"),
                overlay_switch(
                    ui,
                    kind,
                    "windows-vertical-text",
                    |o| o.vertical_text,
                    |o, v| o.vertical_text = v,
                ),
            ),
            None,
        ));
        rows.push(shown_if(
            row(
                ui,
                "windows-name-side",
                Some("windows-name-side-tip"),
                overlay_select(
                    ui,
                    kind,
                    "windows-name-side",
                    &[
                        ("right", "windows-name-side-right"),
                        ("left", "windows-name-side-left"),
                    ],
                    |o| match o.vertical_name_side {
                        NameSide::Right => "right",
                        NameSide::Left => "left",
                    },
                    |o, v| {
                        o.vertical_name_side = if v == "left" {
                            NameSide::Left
                        } else {
                            NameSide::Right
                        }
                    },
                ),
            ),
            move || {
                ui.settings
                    .with(|s| kind.overlay(s).is_some_and(|o| o.vertical_text))
            },
        ));
    }
    if kind != WindowKind::Lyrics {
        rows.push((
            row(
                ui,
                "windows-force-universal",
                Some("windows-force-universal-hint"),
                overlay_switch(
                    ui,
                    kind,
                    "windows-force-universal",
                    |o| o.force_universal_template,
                    |o, v| o.force_universal_template = v,
                ),
            ),
            None,
        ));
    }
    section_with(ui, title_key(kind), rows)
}

/// Advanced overlay settings: capture background (chroma) and vertical text.
pub(super) fn windows_advanced(ui: Ui) -> AnyView {
    crate::ui::kit::sections(
        [
            WindowKind::Display,
            WindowKind::Lyrics,
            WindowKind::History,
            WindowKind::Danmaku,
        ]
        .into_iter()
        .map(|kind| {
            let group = window_advanced_group(ui, kind);
            if kind == WindowKind::Danmaku {
                widget(Stack::column(0.0))
                    .visible(move || ui.settings.with(|s| s.history.chat.separate))
                    .children(group)
                    .into_any()
            } else {
                group
            }
        })
        .collect::<Vec<_>>(),
    )
}

/// The size the window was dragged to ("Follow skin" until it is), and the
/// reset that puts it back where and as big as the skin says.
fn size_control(ui: Ui, kind: WindowKind) -> AnyView {
    size_control_inner(
        ui,
        move |s| kind.saved_size(s),
        if kind == WindowKind::Input {
            "windows-size-default"
        } else {
            "windows-size-skin"
        },
        move || Msg::Window(WindowMsg::Reset(kind)),
    )
}

fn custom_size_control(ui: Ui, custom_id: String) -> AnyView {
    let cid_read = custom_id.clone();
    size_control_inner(
        ui,
        move |s| crate::windows::OverlayId::Custom(cid_read.clone()).saved_size(s),
        "windows-size-skin",
        move || {
            Msg::Window(WindowMsg::ResetOverlay(crate::windows::OverlayId::Custom(
                custom_id.clone(),
            )))
        },
    )
}

fn size_control_inner(
    ui: Ui,
    read_size: impl Fn(&Settings) -> Option<[f32; 2]> + Send + Sync + Clone + 'static,
    default_key: &'static str,
    reset_msg: impl Fn() -> Msg + Send + Sync + 'static,
) -> AnyView {
    let text = move || {
        let size = ui.settings.with(|s| read_size(s));
        match size {
            Some([w, h]) => format!("{}×{}", w.round(), h.round()),
            None => I18N.t_in(ui.locale.get(), default_key),
        }
    };
    widget(
        Stack::row(0.0)
            .gap_step(gap::step::CONTROL)
            .align(AlignSpec::Center),
    )
    .children((
        widget(
            Text::new(text())
                .style({
                    let mut st = Type::Small.style();
                    let l = Arc::make_mut(&mut st.layout);
                    l.white_space = nana_ui_core::WhiteSpaceSpec::Nowrap;
                    crate::ui::tnum(l);
                    st
                })
                .color(SemanticColorRole::Muted),
        )
        .bind(move |t: &mut Text| {
            let s = text();
            if t.value != s {
                t.value = s;
            }
        }),
        {
            let mut btn = IconButton::new(ti::RESTORE, ui.now_t("windows-reset"))
                .size(ControlSize::Small)
                .with_tooltip(ui.now_t("windows-reset"));
            Arc::make_mut(&mut btn.style.layout).flex_shrink = Some(0.0);
            widget(btn).on_cx(move |_, _: &Activate, cx| {
                cx.dispatch_program_all(reset_msg());
            })
        },
    ))
    .into_any()
}

fn custom_overlay_template_options(
    ui: Ui,
    skin: &nanatype_theme::Skin,
    force_universal: bool,
    locale: Locale,
) -> Vec<SelectOption> {
    let mut ids = vec![
        nanatype_theme::TEMPLATE_NOW_PLAYING.to_owned(),
        nanatype_theme::TEMPLATE_LYRICS.to_owned(),
        nanatype_theme::TEMPLATE_DIALOGUE.to_owned(),
        nanatype_theme::TEMPLATE_HISTORY.to_owned(),
        nanatype_theme::TEMPLATE_DANMAKU.to_owned(),
        nanatype_theme::TEMPLATE_SUPERCHAT_BOARD.to_owned(),
        nanatype_theme::TEMPLATE_GIFT_ALERT.to_owned(),
        nanatype_theme::TEMPLATE_GOAL_BAR.to_owned(),
        nanatype_theme::TEMPLATE_VOTE.to_owned(),
        nanatype_theme::TEMPLATE_SONG_QUEUE.to_owned(),
        nanatype_theme::TEMPLATE_SUPPORTERS.to_owned(),
        nanatype_theme::TEMPLATE_TICKER.to_owned(),
        nanatype_theme::TEMPLATE_COUNTER.to_owned(),
        nanatype_theme::TEMPLATE_COUNTDOWN.to_owned(),
        nanatype_theme::TEMPLATE_CLOCK.to_owned(),
        nanatype_theme::TEMPLATE_TODO.to_owned(),
        nanatype_theme::TEMPLATE_CAPTIONS.to_owned(),
    ];
    for id in skin.templates.keys() {
        if !ids.contains(id) {
            ids.push(id.clone());
        }
    }
    ui.external_templates.with_untracked(|ext| {
        for id in ext.keys() {
            if !ids.contains(id) {
                ids.push(id.clone());
            }
        }
    });
    let tag = locale.tag();
    let external = ui.external_templates.get_untracked();
    ids.into_iter()
        .map(|id| {
            let resolved = crate::canvas::resolve_overlay_template(
                &id,
                skin,
                Some(&*external),
                force_universal,
            );
            let label = resolved
                .as_ref()
                .map(|r| nanatype_theme::localized(&r.spec.name, tag, ""))
                .filter(|s| !s.is_empty())
                .map(|n| format!("{n} ({id})"))
                .unwrap_or_else(|| id.clone());
            let mut opt = SelectOption::new(id, label);
            if let Some(r) = resolved {
                let compat = crate::ui::scene::check_skin_template(skin, r.spec);
                if let Some(reason) = crate::ui::scene::format_compat_short(&compat, locale) {
                    opt = opt.hint(reason).disabled(true);
                }
            }
            opt
        })
        .collect()
}

fn custom_overlay_skin_options(
    ui: Ui,
    template_id: &str,
    force_universal: bool,
    locale: Locale,
) -> Vec<SelectOption> {
    let external = ui.external_templates.get_untracked();
    let global_skin = ui.skin.get_untracked();
    let mut follow = SelectOption::new(
        String::new(),
        I18N.t_in(locale, "lyrics-skin-override-follow"),
    );
    if let Some(compat) = crate::ui::scene::check_skin_for_template_id(
        &global_skin,
        template_id,
        Some(&*external),
        force_universal,
    ) && let Some(reason) = crate::ui::scene::format_compat_short(&compat, locale)
    {
        follow = follow.hint(reason).disabled(true);
    }
    let mut opts = vec![follow];
    ui.media.skins.with_untracked(|rows| {
        for r in rows.iter() {
            let Some(skin) = r.skin.as_ref() else {
                continue;
            };
            let mut opt = SelectOption::new(r.id.clone(), r.name.clone());
            if let Some(compat) = crate::ui::scene::check_skin_for_template_id(
                skin,
                template_id,
                Some(&*external),
                force_universal,
            ) && let Some(reason) = crate::ui::scene::format_compat_short(&compat, locale)
            {
                opt = opt.hint(reason).disabled(true);
            }
            opts.push(opt);
        }
    });
    opts
}

fn effective_custom_skin(
    ui: Ui,
    custom_id: &str,
    skin_override: Option<&str>,
) -> Arc<nanatype_theme::Skin> {
    if let Some(override_id) = skin_override.map(str::trim).filter(|s| !s.is_empty()) {
        if let Some(row_skin) = ui.media.skins.with_untracked(|rows| {
            rows.iter()
                .find(|r| r.id == override_id)
                .and_then(|r| r.skin.clone())
        }) {
            return row_skin;
        }
        if let Some(prepared) = ui
            .custom_overlay_skins
            .with_untracked(|m| m.get(custom_id).map(|(sk, _)| sk.clone()))
        {
            return prepared;
        }
    }
    ui.skin.get_untracked()
}

fn custom_overlay_group(ui: Ui, custom_id: String, locale: Locale) -> AnyView {
    let (init_template, init_skin_id, init_force_universal) = ui.settings.with_untracked(|s| {
        s.overlays
            .custom
            .iter()
            .find(|c| c.id == custom_id)
            .map(|c| {
                (
                    c.template.clone(),
                    c.overlay.skin.clone(),
                    c.overlay.force_universal_template,
                )
            })
            .unwrap_or_default()
    });
    let init_skin = effective_custom_skin(ui, &custom_id, init_skin_id.as_deref());
    let tmpl_opts = custom_overlay_template_options(ui, &init_skin, init_force_universal, locale);
    let skin_opts = custom_overlay_skin_options(ui, &init_template, init_force_universal, locale);
    let lock_opts: Vec<SelectOption> = select_keys(
        ui,
        &[
            ("interactive", "windows-lock-interactive"),
            ("locked", "windows-lock-locked-short"),
        ],
    )
    .into_iter()
    .map(|(v, l)| SelectOption::new(v, l))
    .collect();

    let cid_vis_r = custom_id.clone();
    let cid_vis_w = custom_id.clone();
    let visible_ctl = widget(
        crate::ui::kit::compact_switch(ui.settings.with_untracked(|s| {
            s.overlays
                .custom
                .iter()
                .find(|c| c.id == cid_vis_r)
                .is_some_and(|c| c.overlay.visible)
        }))
        .accessible_name(custom_id.clone()),
    )
    .bind(move |s: &mut Switch| {
        s.checked = ui.settings.with(|x| {
            x.overlays
                .custom
                .iter()
                .find(|c| c.id == cid_vis_r)
                .is_some_and(|c| c.overlay.visible)
        });
    })
    .on_cx(move |_, e: &ToggleChanged, cx| {
        let v = e.checked;
        let cid = cid_vis_w.clone();
        cx.dispatch_program_all(edit(move |s| {
            if let Some(c) = s.overlays.custom.iter_mut().find(|c| c.id == cid) {
                c.overlay.visible = v;
            }
        }));
    })
    .into_any();

    let cid_tmpl_r = custom_id.clone();
    let cid_tmpl_w = custom_id.clone();
    let cid_tmpl_opts = custom_id.clone();
    let tmpl_cache = signal((init_skin_id.clone(), init_force_universal));
    let template_ctl = widget(Stack::row(0.0).width(LengthSpec::Px(field::MD)))
        .children(
            widget(
                Select::new(Some(init_template.clone()))
                    .options(tmpl_opts)
                    .accessible_name(ui.now_t("windows-custom-template"))
                    .size(ControlSize::Small),
            )
            .bind(move |s: &mut Select| {
                let (v_str, skin_id, force_uni) = ui.settings.with(|x| {
                    x.overlays
                        .custom
                        .iter()
                        .find(|c| c.id == cid_tmpl_r)
                        .map(|c| {
                            (
                                c.template.clone(),
                                c.overlay.skin.clone(),
                                c.overlay.force_universal_template,
                            )
                        })
                        .unwrap_or_default()
                });
                let next_key = (skin_id.clone(), force_uni);
                if tmpl_cache.with_untracked(|prev| *prev != next_key) {
                    tmpl_cache.set(next_key);
                    let eff_skin = effective_custom_skin(ui, &cid_tmpl_r, skin_id.as_deref());
                    s.options = custom_overlay_template_options(ui, &eff_skin, force_uni, locale);
                }
                let v: Arc<str> = v_str.into();
                if s.value.as_ref() != Some(&v) {
                    s.value = Some(v);
                }
            })
            .on_cx(move |_, e: &SelectChanged, cx| {
                let v = e.value.to_string();
                let cid = cid_tmpl_w.clone();
                let (skin_id, force_uni) = ui.settings.with_untracked(|s| {
                    s.overlays
                        .custom
                        .iter()
                        .find(|c| c.id == cid_tmpl_opts)
                        .map(|c| (c.overlay.skin.clone(), c.overlay.force_universal_template))
                        .unwrap_or_default()
                });
                let eff_skin = effective_custom_skin(ui, &cid_tmpl_opts, skin_id.as_deref());
                let ext = ui.external_templates.get_untracked();
                if let Some(compat) = crate::ui::scene::check_skin_for_template_id(
                    &eff_skin,
                    &v,
                    Some(&*ext),
                    force_uni,
                ) && !compat.compatible
                {
                    return;
                }
                cx.dispatch_program_all(edit(move |s| {
                    if let Some(c) = s.overlays.custom.iter_mut().find(|c| c.id == cid) {
                        c.template = v.clone();
                    }
                }));
            }),
        )
        .into_any();

    let cid_skin_r = custom_id.clone();
    let cid_skin_w = custom_id.clone();
    let cid_skin_opts = custom_id.clone();
    let skin_cache = signal((init_template, init_force_universal));
    let skin_ctl = widget(Stack::row(0.0).width(LengthSpec::Px(field::MD)))
        .children(
            widget(
                Select::new(Some(init_skin_id.unwrap_or_default()))
                    .options(skin_opts)
                    .accessible_name(ui.now_t("windows-custom-skin"))
                    .size(ControlSize::Small),
            )
            .bind(move |s: &mut Select| {
                let (skin_val, tmpl_id, force_uni) = ui.settings.with(|x| {
                    x.overlays
                        .custom
                        .iter()
                        .find(|c| c.id == cid_skin_r)
                        .map(|c| {
                            (
                                c.overlay.skin.clone().unwrap_or_default(),
                                c.template.clone(),
                                c.overlay.force_universal_template,
                            )
                        })
                        .unwrap_or_default()
                });
                let next_key = (tmpl_id.clone(), force_uni);
                if skin_cache.with_untracked(|prev| *prev != next_key) {
                    skin_cache.set(next_key);
                    s.options = custom_overlay_skin_options(ui, &tmpl_id, force_uni, locale);
                }
                let v: Arc<str> = skin_val.into();
                if s.value.as_ref() != Some(&v) {
                    s.value = Some(v);
                }
            })
            .on_cx(move |_, e: &SelectChanged, cx| {
                let v = e.value.to_string();
                let cid = cid_skin_w.clone();
                let (tmpl_id, force_uni) = ui.settings.with_untracked(|s| {
                    s.overlays
                        .custom
                        .iter()
                        .find(|c| c.id == cid_skin_opts)
                        .map(|c| (c.template.clone(), c.overlay.force_universal_template))
                        .unwrap_or_default()
                });
                let eff_skin = effective_custom_skin(
                    ui,
                    &cid_skin_opts,
                    (!v.is_empty()).then_some(v.as_str()),
                );
                let ext = ui.external_templates.get_untracked();
                if let Some(compat) = crate::ui::scene::check_skin_for_template_id(
                    &eff_skin,
                    &tmpl_id,
                    Some(&*ext),
                    force_uni,
                ) && !compat.compatible
                {
                    return;
                }
                cx.dispatch_program_all(edit(move |s| {
                    if let Some(c) = s.overlays.custom.iter_mut().find(|c| c.id == cid) {
                        c.overlay.skin = (!v.is_empty()).then(|| v.clone());
                    }
                }));
            }),
        )
        .into_any();

    let cid_lock_r = custom_id.clone();
    let cid_lock_w = custom_id.clone();
    let lock_ctl = widget(Stack::row(0.0).width(LengthSpec::Px(field::MD)))
        .children(
            widget(
                Select::new(Some("interactive".to_owned()))
                    .options(lock_opts)
                    .accessible_name(ui.now_t("windows-lock"))
                    .size(ControlSize::Small),
            )
            .bind(move |s: &mut Select| {
                let v: Arc<str> = ui
                    .settings
                    .with(|x| {
                        x.overlays
                            .custom
                            .iter()
                            .find(|c| c.id == cid_lock_r)
                            .map(|c| match c.overlay.lock {
                                Lock::Locked => "locked",
                                Lock::Interactive => "interactive",
                            })
                            .unwrap_or("interactive")
                    })
                    .into();
                if s.value.as_ref() != Some(&v) {
                    s.value = Some(v);
                }
            })
            .on_cx(move |_, e: &SelectChanged, cx| {
                let v = e.value.to_string();
                let cid = cid_lock_w.clone();
                cx.dispatch_program_all(edit(move |s| {
                    if let Some(c) = s.overlays.custom.iter_mut().find(|c| c.id == cid) {
                        c.overlay.lock = if v == "locked" {
                            Lock::Locked
                        } else {
                            Lock::Interactive
                        };
                    }
                }));
            }),
        )
        .into_any();

    let cid_top_r = custom_id.clone();
    let cid_top_w = custom_id.clone();
    let top_ctl = widget(
        crate::ui::kit::compact_switch(ui.settings.with_untracked(|s| {
            s.overlays
                .custom
                .iter()
                .find(|c| c.id == cid_top_r)
                .is_some_and(|c| c.overlay.always_on_top)
        }))
        .accessible_name(ui.now_t("windows-on-top")),
    )
    .bind(move |s: &mut Switch| {
        s.checked = ui.settings.with(|x| {
            x.overlays
                .custom
                .iter()
                .find(|c| c.id == cid_top_r)
                .is_some_and(|c| c.overlay.always_on_top)
        });
    })
    .on_cx(move |_, e: &ToggleChanged, cx| {
        let v = e.checked;
        let cid = cid_top_w.clone();
        cx.dispatch_program_all(edit(move |s| {
            if let Some(c) = s.overlays.custom.iter_mut().find(|c| c.id == cid) {
                c.overlay.always_on_top = v;
            }
        }));
    })
    .into_any();

    let cid_del = custom_id.clone();
    let remove_ctl = widget(
        Button::new(ui.now_t("windows-custom-remove"))
            .kind(ButtonKind::Subtle)
            .size(ControlSize::Small),
    )
    .on_cx(move |_, _: &Activate, cx| {
        let cid = cid_del.clone();
        cx.dispatch_program_all(edit(move |s| {
            s.overlays.custom.retain(|c| c.id != cid);
        }));
    })
    .into_any();

    let cid_lbl = custom_id.clone();
    let overlay_label = ui.settings.with_untracked(|s| {
        s.overlays
            .custom
            .iter()
            .find(|c| c.id == cid_lbl)
            .map(|c| c.label.trim().to_owned())
            .filter(|l| !l.is_empty())
            .unwrap_or_else(|| cid_lbl.clone())
    });
    let cid_lbl_bind = custom_id.clone();
    let title_text = widget(Text::new(overlay_label.clone()).style(Type::Strong.style())).bind(
        move |t: &mut Text| {
            let next = ui.settings.with(|s| {
                s.overlays
                    .custom
                    .iter()
                    .find(|c| c.id == cid_lbl_bind)
                    .map(|c| c.label.trim().to_owned())
                    .filter(|l| !l.is_empty())
                    .unwrap_or_else(|| cid_lbl_bind.clone())
            });
            if t.value != next {
                t.value = next;
            }
        },
    );
    let title_left = if overlay_label != custom_id {
        widget(
            Stack::row(0.0)
                .gap_step(gap::step::TIGHT)
                .align(AlignSpec::Center),
        )
        .children((title_text, crate::ui::kit::mono_tag(&custom_id)))
        .into_any()
    } else {
        title_text.into_any()
    };

    let cid_uni_r = custom_id.clone();
    let cid_uni_w = custom_id.clone();
    let force_universal_ctl = widget(
        crate::ui::kit::compact_switch(ui.settings.with_untracked(|s| {
            s.overlays
                .custom
                .iter()
                .find(|c| c.id == cid_uni_r)
                .is_some_and(|c| c.overlay.force_universal_template)
        }))
        .accessible_name(ui.now_t("windows-force-universal")),
    )
    .bind(move |s: &mut Switch| {
        s.checked = ui.settings.with(|x| {
            x.overlays
                .custom
                .iter()
                .find(|c| c.id == cid_uni_r)
                .is_some_and(|c| c.overlay.force_universal_template)
        });
    })
    .on_cx(move |_, e: &ToggleChanged, cx| {
        let v = e.checked;
        let cid = cid_uni_w.clone();
        cx.dispatch_program_all(edit(move |s| {
            if let Some(c) = s.overlays.custom.iter_mut().find(|c| c.id == cid) {
                c.overlay.force_universal_template = v;
            }
        }));
    })
    .into_any();

    let cid_compat = custom_id.clone();
    let cid_compat_body = custom_id.clone();
    let compat_banner = dynamic(
        move || {
            let (template_id, skin_id, force_uni) = ui.settings.with(|s| {
                s.overlays
                    .custom
                    .iter()
                    .find(|c| c.id == cid_compat)
                    .map(|c| {
                        (
                            c.template.clone(),
                            c.overlay.skin.clone(),
                            c.overlay.force_universal_template,
                        )
                    })
                    .unwrap_or_default()
            });
            let ext_ptr = ui.external_templates.with(|e| Arc::as_ptr(e) as usize);
            let skin_ptr = ui.skin.with(|sk| Arc::as_ptr(sk) as usize);
            let custom_ptr = ui
                .custom_overlay_skins
                .with(|m| m.get(&cid_compat).map(|(sk, _)| Arc::as_ptr(sk) as usize));
            (
                template_id,
                skin_id,
                force_uni,
                ext_ptr,
                skin_ptr,
                custom_ptr,
            )
        },
        move |(template_id, skin_id, force_uni, _, _, _)| {
            let eff_skin = effective_custom_skin(ui, &cid_compat_body, skin_id.as_deref());
            let ext = ui.external_templates.get_untracked();
            let compat = crate::ui::scene::check_skin_for_template_id(
                &eff_skin,
                template_id,
                Some(&*ext),
                *force_uni,
            )?;
            let msg = crate::ui::scene::format_compat_reason(template_id, &compat, locale)?;
            Some(crate::ui::kit::callout(crate::ui::kit::Tone::Danger, msg))
        },
    )
    .into_any();

    let bg_rows = background_rows_for(
        ui,
        crate::windows::OverlayId::Custom(custom_id.clone()),
        ui.now_t("windows-background"),
        ui.now_t("windows-chroma-color"),
    );
    let [(bg_row, _), (chroma_row, chroma_shown)] = bg_rows;
    let rows = vec![
        Row::inset(
            widget(
                Stack::row(0.0)
                    .padding_step(
                        crate::ui::kit::inset::step::CARD,
                        crate::ui::kit::inset::step::COMPACT_ROW_Y,
                    )
                    .justify(JustifySpec::SpaceBetween)
                    .align(AlignSpec::Center)
                    .width(LengthSpec::Fill),
            )
            .children((title_left, remove_ctl))
            .into_any(),
        ),
        row(ui, "windows-visible", None, visible_ctl),
        row(ui, "windows-custom-template", None, template_ctl),
        row(ui, "windows-custom-skin", None, skin_ctl),
        row(
            ui,
            "windows-force-universal",
            Some("windows-force-universal-hint"),
            force_universal_ctl,
        ),
        row(ui, "windows-lock", None, lock_ctl),
        row(ui, "windows-on-top", None, top_ctl),
        row(
            ui,
            "windows-size",
            None,
            custom_size_control(ui, custom_id.clone()),
        ),
        bg_row,
        Row::inset(
            widget(Stack::column(0.0))
                .visible(move || chroma_shown.as_ref().is_none_or(|cond| cond()))
                .children(Row::inset(chroma_row))
                .into_any(),
        ),
    ];
    let params = custom_overlay_params(ui, custom_id);
    widget(Stack::column(0.0))
        .children((crate::ui::kit::rows(rows), compat_banner, params))
        .into_any()
}

/// The params the overlay's template declares, rebuilt when the overlay
/// switches template or skin.
fn custom_overlay_params(ui: Ui, custom_id: String) -> AnyView {
    let read_id = custom_id.clone();
    dynamic(
        move || {
            let (template, force_universal) = ui.settings.with(|s| {
                s.overlays
                    .custom
                    .iter()
                    .find(|c| c.id == read_id)
                    .map(|c| (c.template.clone(), c.overlay.force_universal_template))
                    .unwrap_or_default()
            });
            let skin = ui
                .custom_overlay_skins
                .with(|m| m.get(&read_id).map(|(sk, _)| sk.clone()))
                .unwrap_or_else(|| ui.skin.get());
            let external = ui.external_templates.get();
            // Pointers, so editing a param (a settings change) keeps the panel.
            (
                template,
                force_universal,
                Arc::as_ptr(&skin) as usize,
                Arc::as_ptr(&external) as usize,
            )
        },
        move |(template, force_universal, _, _)| {
            let (skin, external) = nana_ui::runtime::view::untrack(|| {
                (
                    ui.custom_overlay_skins
                        .with(|m| m.get(&custom_id).map(|(sk, _)| sk.clone()))
                        .unwrap_or_else(|| ui.skin.get()),
                    ui.external_templates.get(),
                )
            });
            let spec = crate::canvas::resolve_overlay_template(
                template,
                &skin,
                Some(&*external),
                *force_universal,
            )
            .map(|r| Arc::new(r.spec.clone()))?;
            let panel = crate::ui::param_controls::overlay_view(
                *ui,
                crate::ui::param_controls::OverlayRef::Custom(custom_id.as_str().into()),
                spec,
            )?;
            Some(
                widget(
                    Stack::column(0.0)
                        .padding_step(
                            crate::ui::kit::inset::step::CARD,
                            crate::ui::kit::inset::step::CARD,
                        )
                        .width(LengthSpec::Fill),
                )
                .children(panel),
            )
        },
    )
    .into_any()
}

fn custom_overlays_section(ui: Ui) -> AnyView {
    let add_btn = widget(
        Button::new(ui.now_t("windows-custom-add"))
            .kind(ButtonKind::Subtle)
            .size(ControlSize::Small),
    )
    .bind(move |b: &mut Button| {
        b.disabled = ui
            .settings
            .with(|s| s.overlays.custom.len() >= nanatype_settings::MAX_CUSTOM_OVERLAYS);
    })
    .on_cx(|_, _: &Activate, cx| {
        cx.dispatch_program_all(edit(|s| {
            let _ = s.overlays.add_custom(nanatype_theme::TEMPLATE_NOW_PLAYING);
        }));
    })
    .into_any();

    let reset_btn = widget(
        Button::new(ui.now_t("windows-custom-stats-reset"))
            .kind(ButtonKind::Subtle)
            .size(ControlSize::Small),
    )
    .on_cx(|_, _: &Activate, cx| {
        cx.dispatch_program_all(Msg::ResetChatStats);
    })
    .into_any();

    let list_row = Row::inset(dynamic(
        move || {
            let ids: Vec<String> = ui
                .settings
                .with(|s| s.overlays.custom.iter().map(|c| c.id.clone()).collect());
            let skins_ptr = ui.media.skins.with(|r| Arc::as_ptr(r) as usize);
            let ext_ptr = ui.external_templates.with(|e| Arc::as_ptr(e) as usize);
            let skin_ptr = ui.skin.with(|sk| Arc::as_ptr(sk) as usize);
            (ids, skins_ptr, ext_ptr, skin_ptr, ui.locale.get())
        },
        move |&(ref ids, _, _, _, locale)| {
            if ids.is_empty() {
                return widget(Stack::row(0.0).padding_step(
                    crate::ui::kit::inset::step::CARD,
                    crate::ui::kit::inset::step::COMPACT_ROW_Y,
                ))
                .children(widget(
                    Text::new(I18N.t_in(locale, "windows-custom-empty"))
                        .style(Type::Small.style())
                        .color(SemanticColorRole::Muted),
                ))
                .into_any();
            }
            let mut cards: Vec<AnyView> = Vec::with_capacity(ids.len() * 2);
            for (idx, cid) in ids.iter().enumerate() {
                if idx > 0 {
                    cards.push(crate::ui::kit::divider());
                }
                cards.push(custom_overlay_group(ui, cid.clone(), locale));
            }
            widget(
                Stack::column(0.0)
                    .gap_step(gap::step::CONTROL)
                    .padding_step(
                        crate::ui::kit::inset::step::CARD,
                        crate::ui::kit::inset::step::COMPACT_ROW_Y,
                    )
                    .width(LengthSpec::Fill),
            )
            .children(cards)
            .into_any()
        },
    ));

    section(
        ui,
        "windows-custom-section",
        vec![
            row(
                ui,
                "windows-custom-add-row",
                Some("windows-custom-add-hint"),
                add_btn,
            ),
            list_row,
            row(
                ui,
                "windows-custom-stats-row",
                Some("windows-custom-stats-hint"),
                reset_btn,
            ),
        ],
    )
}

/// The overlay windows, one settings group each.
pub(super) fn windows(ui: Ui) -> AnyView {
    let mut groups: Vec<AnyView> = OVERLAYS
        .into_iter()
        .map(|kind| {
            let group = window_group(ui, kind);
            if kind == WindowKind::Danmaku {
                widget(Stack::column(0.0))
                    .visible(move || ui.settings.with(|s| s.history.chat.separate))
                    .children(group)
                    .into_any()
            } else {
                group
            }
        })
        .collect();
    groups.push(custom_overlays_section(ui));
    crate::ui::kit::sections(groups)
}

#[cfg(test)]
mod tests {
    use super::*;
    use nana_ui::runtime::{DocumentId, RuntimeDocument};
    use nanatype_settings::SceneOverlayConfig;
    use nanatype_theme::{SkinRegistry, compile_sfc};
    use std::collections::BTreeMap;

    #[test]
    fn custom_overlay_selectors_badge_and_disable_incompatible_kit_pairs() {
        let sfc = r#"
<script setup>
defineMeta({
  name: "Strict Kit Card",
  default_size: [360, 140]
})
</script>
<template>
  <NanaCard>
    <NanaProgress :value="0.5" />
  </NanaCard>
</template>
"#;
        let compiled = compile_sfc("strict_kit.vue", sfc).unwrap();
        let mut ext = BTreeMap::new();
        ext.insert("ext.strict_kit".to_owned(), compiled.spec);

        let registry = SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
        let subtitle = registry.load("nanatype.subtitle").unwrap().skin;

        let mut settings = Settings::default();
        settings.overlays.custom.push(SceneOverlayConfig {
            id: "scene-1".into(),
            label: "Strict".into(),
            template: "ext.strict_kit".into(),
            ..Default::default()
        });

        let ui = Ui::new(Arc::new(settings), subtitle.clone(), Locale::EnUs);
        ui.external_templates.set(Arc::new(ext));
        ui.media
            .skins
            .set(Arc::new(crate::ui::skin_rows(&registry, Locale::EnUs)));

        let tmpl_opts = custom_overlay_template_options(ui, &subtitle, false, Locale::EnUs);
        let strict_opt = tmpl_opts
            .iter()
            .find(|o| &*o.value == "ext.strict_kit")
            .expect("external template option present");
        assert!(strict_opt.disabled);
        let hint = strict_opt.hint.as_deref().unwrap_or("");
        assert!(hint.contains("NanaCard"));
        assert!(hint.contains("NanaProgress"));

        let skin_opts = custom_overlay_skin_options(ui, "ext.strict_kit", false, Locale::EnUs);
        let follow_opt = skin_opts.first().expect("follow global skin option");
        assert!(follow_opt.disabled);
        assert!(
            follow_opt
                .hint
                .as_deref()
                .is_some_and(|h| h.contains("NanaCard"))
        );

        // Verify the windows settings page mounts cleanly with the incompatible custom overlay & toggle.
        let id = DocumentId::new(1).unwrap();
        let mut doc = RuntimeDocument::new(id);
        doc.context_mut()
            .mount_view_root(id, move || windows(ui))
            .unwrap();
    }
}
