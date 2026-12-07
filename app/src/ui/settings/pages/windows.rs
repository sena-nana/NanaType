use super::*;
use crate::msg::WindowMsg;

/// The overlay windows, one group each, in page order.
pub(super) const OVERLAYS: [WindowKind; 4] = [
    WindowKind::Display,
    WindowKind::History,
    WindowKind::Danmaku,
    WindowKind::Input,
];

/// The group title of `kind`'s window.
fn title_key(kind: WindowKind) -> &'static str {
    match kind {
        WindowKind::Display => "windows-display",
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
        Switch::new("", read(&ui.settings.get_untracked()))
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
            Switch::new("", ui.input_shown.get_untracked())
                .accessible_name(cell_name(ui, "windows-visible", kind)),
        )
        .bind(move |s: &mut Switch| s.checked = ui.input_shown.get())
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
    if !overlay {
        rows.push(row(
            ui,
            "general-input-opacity",
            Some("general-input-opacity-hint"),
            percent_range(
                ui,
                f64::from(nanatype_settings::INPUT_OPACITY.0) * 100.0,
                f64::from(nanatype_settings::INPUT_OPACITY.1) * 100.0,
                |s| f64::from(s.general.input_opacity),
                |s, v| s.general.input_opacity = v as f32,
            ),
        ));
        rows.push(row(
            ui,
            "general-input-edge-snap",
            Some("general-input-edge-snap-hint"),
            switch(
                ui,
                |s| s.general.input_edge_snap,
                |s, v| s.general.input_edge_snap = v,
            ),
        ));
    }
    rows.push(row(ui, "windows-size", None, size_control(ui, kind)));
    section(ui, title_key(kind), rows)
}

fn window_advanced_group(ui: Ui, kind: WindowKind) -> AnyView {
    let display = kind == WindowKind::Display;
    let mut rows: Vec<(Row, Shown)> = vec![
        (
            row(
                ui,
                "windows-background",
                Some("windows-background-tip"),
                overlay_select(
                    ui,
                    kind,
                    "windows-background",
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
                overlay_select(
                    ui,
                    kind,
                    "windows-chroma-color",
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
                    kind.overlay(s)
                        .is_some_and(|o| matches!(o.background, CaptureBackground::Chroma { .. }))
                })
            },
        ),
    ];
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
    section_with(ui, title_key(kind), rows)
}

/// Advanced overlay settings: capture background (chroma) and vertical text.
pub(super) fn windows_advanced(ui: Ui) -> AnyView {
    crate::ui::kit::sections(
        [WindowKind::Display, WindowKind::History, WindowKind::Danmaku]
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
    let text = move || {
        let size = ui.settings.with(|s| kind.saved_size(s));
        match size {
            Some([w, h]) => format!("{}×{}", w.round(), h.round()),
            None => I18N.t_in(
                ui.locale.get(),
                if kind == WindowKind::Input {
                    "windows-size-default"
                } else {
                    "windows-size-skin"
                },
            ),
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
                cx.dispatch_program_all(Msg::Window(WindowMsg::Reset(kind)));
            })
        },
    ))
    .into_any()
}

/// The overlay windows, one settings group each.
pub(super) fn windows(ui: Ui) -> AnyView {
    crate::ui::kit::sections(
        OVERLAYS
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
            .collect::<Vec<_>>(),
    )
}
