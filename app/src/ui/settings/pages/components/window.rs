//! Controls bound to one component's window (`OverlayWindowConfig`), the
//! same for every component. They take effect at once.

use crate::msg::WindowMsg;
use crate::ui::settings::pages::*;
use crate::windows::{AppWindow, OverlayId};
use nanatype_settings::OverlayWindowConfig;

/// A switch bound to one flag of `target`'s window. The row it sits in
/// names it.
pub(super) fn window_switch(
    ui: Ui,
    target: OverlayId,
    get: fn(&OverlayWindowConfig) -> bool,
    on_toggle: impl Fn(OverlayId, bool) -> SettingsMsg + Send + Sync + 'static,
) -> AnyView {
    let read = target.clone();
    let initial = ui
        .chrome
        .settings
        .with_untracked(|s| target.window_config(s).is_some_and(get));
    widget(crate::ui::kit::compact_switch(initial))
        .bind(move |sw: &mut Switch| {
            sw.checked = ui
                .chrome
                .settings
                .with(|s| read.window_config(s).is_some_and(get));
        })
        .on_cx(move |_, e: &ToggleChanged, cx| {
            cx.dispatch_program_all(Msg::Settings(on_toggle(target.clone(), e.checked)));
        })
        .into_any()
}

/// An icon button that turns one of component `target`'s two outputs on and
/// off; its label says which component and how it stands.
fn state_toggle(
    ui: Ui,
    key: String,
    glyphs: [nana_ui::runtime::Icon; 2],
    labels: [&'static str; 2],
    name: &str,
    get: impl Fn(&Settings) -> bool + Send + Sync + 'static,
    msg: impl Fn(bool) -> SettingsMsg + Send + Sync + 'static,
) -> AnyView {
    let name = name.to_owned();
    let get = Arc::new(get);
    let read = get.clone();
    let look = move |on: bool| {
        let label: Arc<str> = I18N
            .tr_in(
                ui.chrome.locale.get(),
                labels[usize::from(!on)],
                &[("name", name.as_str().into())],
            )
            .into();
        (glyphs[usize::from(!on)], label)
    };
    let (glyph, label) =
        nana_ui::runtime::view::untrack(|| look(ui.chrome.settings.with(|s| get(s))));
    widget(
        IconButton::new(glyph, label.clone())
            .size(ControlSize::Small)
            .with_tooltip(label.to_string()),
    )
    .key(key)
    .bind(move |b: &mut IconButton| {
        let on = ui.chrome.settings.with(|s| read(s));
        let (glyph, label) = look(on);
        b.icon = glyph;
        b.selected = on;
        if let Some(tip) = &mut b.tooltip {
            tip.label = label.clone();
        }
        b.label = label;
    })
    .on_cx(move |_, _: &Activate, cx| {
        let on = ui.chrome.settings.with_untracked(|s| get(s));
        cx.dispatch_program_all(Msg::Settings(msg(!on)));
    })
    .into_any()
}

/// Whether component `target`'s desktop window is shown.
pub(super) fn visible_toggle(ui: Ui, target: &OverlayId, name: &str) -> AnyView {
    let (read, write) = (target.clone(), target.clone());
    state_toggle(
        ui,
        format!("component-visible-{}", super::component_key(target)),
        [ti::EYE, ti::EYE_OFF],
        ["components-window-on", "components-window-off"],
        name,
        move |s| read.window_config(s).is_some_and(|o| o.visible),
        move |visible| SettingsMsg::SetOverlayVisible {
            target: write.clone(),
            visible,
        },
    )
}

/// Whether Spout2 (Syphon on macOS) publishes component `target`.
pub(super) fn output_toggle(ui: Ui, target: &OverlayId, name: &str) -> AnyView {
    let (read, write) = (target.clone(), target.clone());
    state_toggle(
        ui,
        format!("component-output-{}", super::component_key(target)),
        [ti::BROADCAST, ti::BROADCAST_OFF],
        ["components-output-on", "components-output-off"],
        name,
        move |s| read.output(s).is_some_and(|o| o.enabled),
        move |enabled| SettingsMsg::SetOutputEnabled {
            target: write.clone(),
            enabled,
        },
    )
}

/// A select bound to one field of `target`'s window; options are
/// `(value, message key)`. The row it sits in names it.
pub(super) fn window_select(
    ui: Ui,
    target: OverlayId,
    options: &[(&'static str, &'static str)],
    get: fn(&OverlayWindowConfig) -> &'static str,
    on_change: impl Fn(OverlayId, &str) -> SettingsMsg + Send + Sync + 'static,
) -> AnyView {
    let read = target.clone();
    let opts: Vec<SelectOption> = select_keys(ui, options)
        .into_iter()
        .map(|(v, l)| SelectOption::new(v, l))
        .collect();
    let initial = ui
        .chrome
        .settings
        .with_untracked(|s| target.window_config(s).map_or("", get))
        .to_owned();
    widget(Stack::row(0.0).width(LengthSpec::Px(field::MD)))
        .children(
            widget(
                Select::new(Some(initial))
                    .options(opts)
                    .size(ControlSize::Small),
            )
            .bind(move |s: &mut Select| {
                let v: Arc<str> = ui
                    .chrome
                    .settings
                    .with(|x| read.window_config(x).map_or("", get))
                    .into();
                if s.value.as_ref() != Some(&v) {
                    s.value = Some(v);
                }
            })
            .on_cx(move |_, e: &SelectChanged, cx| {
                cx.dispatch_program_all(Msg::Settings(on_change(target.clone(), e.value.as_ref())));
            }),
        )
        .into_any()
}

/// Interaction, on top and size: what every component's window has beyond
/// the two switches in the list.
pub(super) fn window_rows(ui: Ui, target: &OverlayId) -> Vec<(Row, Shown)> {
    let mut rows = vec![
        (
            row(
                ui,
                "windows-lock",
                Some("windows-lock-tip"),
                window_select(
                    ui,
                    target.clone(),
                    &[
                        ("interactive", "windows-lock-interactive"),
                        ("locked", "windows-lock-locked-short"),
                    ],
                    |o| match o.lock {
                        Lock::Locked => "locked",
                        Lock::Interactive => "interactive",
                    },
                    |target, v| SettingsMsg::SetOverlayLock {
                        target,
                        lock: if v == "locked" {
                            Lock::Locked
                        } else {
                            Lock::Interactive
                        },
                    },
                ),
            ),
            None,
        ),
        (
            row(
                ui,
                "windows-on-top",
                None,
                window_switch(
                    ui,
                    target.clone(),
                    |o| o.always_on_top,
                    |target, on_top| SettingsMsg::SetOverlayOnTop { target, on_top },
                ),
            ),
            None,
        ),
        (
            row(ui, "windows-size", None, size_control(ui, target.clone())),
            None,
        ),
    ];
    rows.extend(background_rows(ui, target.clone()));
    rows
}

/// The capture background and, for a chroma background, its colour.
fn background_rows(ui: Ui, target: OverlayId) -> [(Row, Shown); 2] {
    let shown = target.clone();
    let bg_row = row(
        ui,
        "windows-background",
        Some("windows-background-tip"),
        window_select(
            ui,
            target.clone(),
            &[
                ("transparent", "windows-background-transparent"),
                ("chroma", "windows-background-chroma"),
            ],
            |o| match o.background {
                CaptureBackground::Transparent => "transparent",
                CaptureBackground::Chroma { .. } => "chroma",
            },
            |target, v| SettingsMsg::SetOverlayBackground {
                target,
                background: if v == "chroma" {
                    CaptureBackground::Chroma {
                        color: nanatype_model::Rgba8::rgb(0, 255, 0), // design-tokens: data
                    }
                } else {
                    CaptureBackground::Transparent
                },
            },
        ),
    );
    [
        (
            if target == OverlayId::Display {
                anchor_row("windows-background", bg_row)
            } else {
                bg_row
            },
            None,
        ),
        shown_if(
            row(
                ui,
                "windows-chroma-color",
                None,
                window_select(
                    ui,
                    target,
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
                    |target, v| SettingsMsg::SetOverlayChromaColor {
                        target,
                        color: match v {
                            "blue" => nanatype_model::Rgba8::rgb(0, 0, 255), // design-tokens: data
                            "magenta" => nanatype_model::Rgba8::rgb(255, 0, 255), // design-tokens: data
                            _ => nanatype_model::Rgba8::rgb(0, 255, 0), // design-tokens: data
                        },
                    },
                ),
            ),
            move || {
                ui.chrome.settings.with(|s| {
                    shown
                        .window_config(s)
                        .is_some_and(|o| matches!(o.background, CaptureBackground::Chroma { .. }))
                })
            },
        ),
    ]
}

/// Vertical text and the name plate's side beside it, for the components
/// that write dialogue or lyrics.
pub(super) fn text_rows(ui: Ui, target: &OverlayId) -> Vec<(Row, Shown)> {
    let vert_row = row(
        ui,
        "windows-vertical-text",
        Some("windows-vertical-text-tip"),
        window_switch(
            ui,
            target.clone(),
            |o| o.vertical_text,
            |target, vertical| SettingsMsg::SetOverlayVerticalText { target, vertical },
        ),
    );
    let shown = target.clone();
    vec![
        (
            if *target == OverlayId::Display {
                anchor_row("windows-vertical-text", vert_row)
            } else {
                vert_row
            },
            None,
        ),
        shown_if(
            row(
                ui,
                "windows-name-side",
                Some("windows-name-side-tip"),
                window_select(
                    ui,
                    target.clone(),
                    &[
                        ("right", "windows-name-side-right"),
                        ("left", "windows-name-side-left"),
                    ],
                    |o| match o.vertical_name_side {
                        NameSide::Right => "right",
                        NameSide::Left => "left",
                    },
                    |target, v| SettingsMsg::SetOverlayVerticalNameSide {
                        target,
                        side: if v == "left" {
                            NameSide::Left
                        } else {
                            NameSide::Right
                        },
                    },
                ),
            ),
            move || {
                ui.chrome
                    .settings
                    .with(|s| shown.window_config(s).is_some_and(|o| o.vertical_text))
            },
        ),
    ]
}

/// The size the window was dragged to ("Follow skin" until it is), and the
/// reset that puts it back where and as big as the skin says.
fn size_control(ui: Ui, target: OverlayId) -> AnyView {
    let read = target.clone();
    let text = move || {
        let size = ui.chrome.settings.with(|s| read.saved_size(s));
        match size {
            Some([w, h]) => format!("{}×{}", w.round(), h.round()),
            None => I18N.t_in(ui.chrome.locale.get(), "windows-size-skin"),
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
                cx.dispatch_program_all(Msg::Window(WindowMsg::Reset(AppWindow::Overlay(
                    target.clone(),
                ))));
            })
        },
    ))
    .into_any()
}
