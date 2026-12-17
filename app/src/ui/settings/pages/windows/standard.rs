use super::{background_rows_for, size_control_inner};
use crate::msg::WindowMsg;
use crate::ui::settings::pages::*;
use crate::windows::{AppWindow, OverlayId};

/// The overlay windows, one group each, in page order.
pub(super) const OVERLAYS: [AppWindow; 5] = [
    AppWindow::Overlay(OverlayId::Display),
    AppWindow::Overlay(OverlayId::Lyrics),
    AppWindow::Overlay(OverlayId::History),
    AppWindow::Overlay(OverlayId::Danmaku),
    AppWindow::Input,
];

/// The group title of `kind`'s window.
fn title_key(kind: &AppWindow) -> &'static str {
    match kind {
        AppWindow::Overlay(OverlayId::Display) => "windows-display",
        AppWindow::Overlay(OverlayId::Lyrics) => "windows-lyrics",
        AppWindow::Overlay(OverlayId::History) => "windows-history",
        AppWindow::Overlay(OverlayId::Danmaku) => "windows-danmaku",
        _ => "windows-input",
    }
}

/// What assistive technology calls a control: its row's setting and its
/// group's window ("Always on top: History"), as every group repeats the
/// same row labels.
fn cell_name(ui: Ui, line_key: &str, kind: &AppWindow) -> String {
    I18N.tr_in(
        ui.chrome.locale.get_untracked(),
        "windows-cell-name",
        &[
            ("setting", ui.now_t(line_key).into()),
            ("window", ui.now_t(title_key(kind)).into()),
        ],
    )
}

/// A switch bound to one field of `kind`'s overlay settings.
fn overlay_switch(
    ui: Ui,
    kind: &AppWindow,
    line_key: &str,
    get: fn(&nanatype_settings::OverlaySettings) -> bool,
    on_toggle: impl Fn(bool) -> SettingsMsg + Send + Sync + 'static,
) -> AnyView {
    let kind_read = kind.clone();
    let read = move |s: &Settings| {
        kind_read
            .overlay()
            .and_then(|o| o.overlay_settings(s))
            .is_some_and(get)
    };
    let kind_bind = kind.clone();
    widget(
        crate::ui::kit::compact_switch(read(&ui.chrome.settings.get_untracked()))
            .accessible_name(cell_name(ui, line_key, kind)),
    )
    .bind(move |s: &mut Switch| {
        s.checked = ui.chrome.settings.with(|x| {
            kind_bind
                .overlay()
                .and_then(|o| o.overlay_settings(x))
                .is_some_and(get)
        });
    })
    .on_cx(move |_, e: &ToggleChanged, cx| {
        cx.dispatch_program_all(Msg::Settings(on_toggle(e.checked)));
    })
    .into_any()
}

/// A select bound to one field of `kind`'s overlay
/// settings; options are `(value, message key)`.
fn overlay_select(
    ui: Ui,
    kind: &AppWindow,
    line_key: &str,
    options: &[(&'static str, &'static str)],
    get: fn(&nanatype_settings::OverlaySettings) -> &'static str,
    on_change: impl Fn(&str) -> SettingsMsg + Send + Sync + 'static,
) -> AnyView {
    let kind_init = kind.clone();
    let kind_bind = kind.clone();
    let opts: Vec<SelectOption> = select_keys(ui, options)
        .into_iter()
        .map(|(v, l)| SelectOption::new(v, l))
        .collect();
    widget(Stack::row(0.0).width(LengthSpec::Px(field::MD)))
        .children(
            widget(
                Select::new(Some(
                    ui.chrome
                        .settings
                        .with_untracked(|x| {
                            kind_init
                                .overlay()
                                .and_then(|o| o.overlay_settings(x))
                                .map_or("", get)
                        })
                        .to_owned(),
                ))
                .options(opts)
                .accessible_name(cell_name(ui, line_key, kind))
                .size(ControlSize::Small),
            )
            .bind(move |s: &mut Select| {
                let v: Arc<str> = ui
                    .chrome
                    .settings
                    .with(|x| {
                        kind_bind
                            .overlay()
                            .and_then(|o| o.overlay_settings(x))
                            .map_or("", get)
                    })
                    .into();
                if s.value.as_ref() != Some(&v) {
                    s.value = Some(v);
                }
            })
            .on_cx(move |_, e: &SelectChanged, cx| {
                cx.dispatch_program_all(Msg::Settings(on_change(e.value.as_ref())));
            }),
        )
        .into_any()
}

/// One overlay window's basic settings: shown, interaction, on top and its size.
pub(super) fn window_group(ui: Ui, kind: AppWindow) -> AnyView {
    let overlay = kind.is_overlay();
    let visible_control = if let Some(target) = kind.overlay().cloned() {
        overlay_switch(
            ui,
            &kind,
            "windows-visible",
            |o| o.visible,
            move |visible| SettingsMsg::SetOverlayVisible {
                target: target.clone(),
                visible,
            },
        )
    } else {
        widget(
            crate::ui::kit::compact_switch(ui.input.shown.get_untracked())
                .accessible_name(cell_name(ui, "windows-visible", &kind)),
        )
        .bind(move |s: &mut Switch| s.checked = ui.input.shown.get())
        .on_cx(|_, e: &ToggleChanged, cx| {
            let msg = if e.checked {
                Msg::Window(WindowMsg::Show(AppWindow::Input))
            } else {
                Msg::Window(WindowMsg::HideInput)
            };
            cx.dispatch_program_all(msg);
        })
        .into_any()
    };
    let mut rows = vec![row(ui, "windows-visible", None, visible_control)];
    if let Some(target) = kind.overlay().cloned() {
        rows.push(row(
            ui,
            "windows-lock",
            Some("windows-lock-tip"),
            overlay_select(
                ui,
                &kind,
                "windows-lock",
                &[
                    ("interactive", "windows-lock-interactive"),
                    ("locked", "windows-lock-locked-short"),
                ],
                |o| match o.lock {
                    Lock::Locked => "locked",
                    Lock::Interactive => "interactive",
                },
                move |v| SettingsMsg::SetOverlayLock {
                    target: target.clone(),
                    lock: if v == "locked" {
                        Lock::Locked
                    } else {
                        Lock::Interactive
                    },
                },
            ),
        ));
    }
    let on_top_control = if let Some(target) = kind.overlay().cloned() {
        overlay_switch(
            ui,
            &kind,
            "windows-on-top",
            |o| o.always_on_top,
            move |on_top| SettingsMsg::SetOverlayOnTop {
                target: target.clone(),
                on_top,
            },
        )
    } else {
        widget(
            crate::ui::kit::compact_switch(
                ui.chrome.settings.with_untracked(|s| s.input.always_on_top),
            )
            .accessible_name(cell_name(ui, "windows-on-top", &kind)),
        )
        .bind(move |s: &mut Switch| {
            s.checked = ui.chrome.settings.with(|x| x.input.always_on_top);
        })
        .on_cx(move |_, e: &ToggleChanged, cx| {
            cx.dispatch_program_all(Msg::Settings(SettingsMsg::SetInputAlwaysOnTop(e.checked)));
        })
        .into_any()
    };
    rows.push(row(ui, "windows-on-top", None, on_top_control));
    if overlay {
        rows.push(row(ui, "windows-size", None, size_control(ui, &kind)));
    }
    section(ui, title_key(&kind), rows)
}

fn window_advanced_group(ui: Ui, kind: &AppWindow) -> AnyView {
    let display = matches!(
        kind,
        AppWindow::Overlay(OverlayId::Display | OverlayId::Lyrics)
    );
    let target = kind.overlay().cloned().expect("overlay window");
    let mut rows: Vec<(Row, Shown)> = background_rows_for(
        ui,
        target.clone(),
        cell_name(ui, "windows-background", kind),
        cell_name(ui, "windows-chroma-color", kind),
    )
    .into_iter()
    .collect();
    if display {
        let target_vert = target.clone();
        let vert_row = row(
            ui,
            "windows-vertical-text",
            Some("windows-vertical-text-tip"),
            overlay_switch(
                ui,
                kind,
                "windows-vertical-text",
                |o| o.vertical_text,
                move |vertical| SettingsMsg::SetOverlayVerticalText {
                    target: target_vert.clone(),
                    vertical,
                },
            ),
        );
        rows.push((
            if *kind == crate::windows::AppWindow::Overlay(crate::windows::OverlayId::Display) {
                anchor_row("windows-vertical-text", vert_row)
            } else {
                vert_row
            },
            None,
        ));
        let target_side = target.clone();
        let kind_vert = kind.clone();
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
                    move |v| SettingsMsg::SetOverlayVerticalNameSide {
                        target: target_side.clone(),
                        side: if v == "left" {
                            NameSide::Left
                        } else {
                            NameSide::Right
                        },
                    },
                ),
            ),
            move || {
                ui.chrome.settings.with(|s| {
                    kind_vert
                        .overlay()
                        .and_then(|o| o.overlay_settings(s))
                        .is_some_and(|o| o.vertical_text)
                })
            },
        ));
    }
    if *kind != AppWindow::Overlay(OverlayId::Lyrics) {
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
                    move |force| SettingsMsg::SetOverlayForceUniversal {
                        target: target.clone(),
                        force,
                    },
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
            AppWindow::Overlay(OverlayId::Display),
            AppWindow::Overlay(OverlayId::Lyrics),
            AppWindow::Overlay(OverlayId::History),
            AppWindow::Overlay(OverlayId::Danmaku),
        ]
        .into_iter()
        .map(|kind| {
            let is_danmaku = kind == AppWindow::Overlay(OverlayId::Danmaku);
            let group = window_advanced_group(ui, &kind);
            if is_danmaku {
                widget(Stack::column(0.0))
                    .visible(move || ui.chrome.settings.with(|s| s.history.chat.separate))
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
fn size_control(ui: Ui, kind: &AppWindow) -> AnyView {
    let kind_read = kind.clone();
    let kind_reset = kind.clone();
    let is_input = *kind == AppWindow::Input;
    size_control_inner(
        ui,
        move |s| kind_read.overlay().and_then(|o| o.saved_size(s)),
        if is_input {
            "windows-size-default"
        } else {
            "windows-size-skin"
        },
        move || Msg::Window(WindowMsg::Reset(kind_reset.clone())),
    )
}
