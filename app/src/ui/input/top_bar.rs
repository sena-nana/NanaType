//! Floating popup card views (`Windows`, `Appearance`, `Output`) and shared status helpers.

use std::sync::Arc;

use nana_ui::ButtonKind;
use nana_ui::icons_tabler as ti;
use nana_ui::runtime::view::{AnyView, IntoView, dynamic, signal, widget};
use nana_ui::runtime::{
    Activate, Button, FocusWithinChanged, IconButton, IconGlyph, NodeStyle, ScrollAxes,
    ScrollView, Stack, StatusBadge, Switch, Text, TextChanged, ToggleChanged,
};
use nana_ui_core::{
    AlignSpec, BackgroundImage, ControlSize, JustifySpec, LengthSpec, OverflowSpec, PositionSpec,
    RadiusTier, SemanticColorRole, StatusTone,
};
use nanatype_settings::{InputMode, Lock, Settings};

use super::Ui;
use crate::msg::{GlobalAction, Msg, ProfileMsg, WindowMsg};
use crate::ui::kit::{self, FramePaint, Tone, Type, gap, icon, inset};
use crate::ui::settings::{Page, controls};
use crate::ui::{I18N, InputPopupPanel, LinkState};
use crate::windows::WindowKind;

/// Number of skin thumbnail columns inside the Appearance popup grid.
const SKIN_GRID_COLS: f32 = 3.0;
/// Gap between skin thumbnail cards.
const SKIN_GRID_GAP: f32 = gap::CONTROL;
/// Height of the miniature preview well inside each skin thumbnail card.
const SKIN_THUMB_H: f32 = 72.0;
/// Inner padding of each skin thumbnail card.
const SKIN_CARD_PAD: f32 = nana_ui::theme::space::SM;
/// Column percentage width (`100 / 3`) and sub-pixel rounding guard for 3-column wrapping.
const GRID_COL_PCT: f32 = 100.0 / SKIN_GRID_COLS;
const GRID_COL_OFFSET: f32 = -(SKIN_GRID_GAP * (SKIN_GRID_COLS - 1.0) / SKIN_GRID_COLS) - 0.5;

/// Whether any broadcast overlay (`Display`, `PeerDisplay`, `History`, `Danmaku`) is locked.
pub(super) fn any_overlay_locked(s: &Settings) -> bool {
    [
        s.overlays.display.lock,
        s.overlays.peer_display.lock,
        s.overlays.history.lock,
        s.overlays.danmaku.lock,
    ]
    .into_iter()
    .any(|l| l == Lock::Locked)
}

pub(super) fn active_skin_name(ui: Ui) -> String {
    let id = ui.settings.with(|s| s.skin.id.clone());
    let locale = ui.locale.get();
    ui.skins.with(|rows| {
        rows.iter()
            .find(|r| r.id == id)
            .map(|r| r.name.clone())
            .unwrap_or_else(|| ui.skin.with(|s| s.display_name(locale.tag())))
    })
}

pub(super) fn output_tone(ui: Ui) -> Tone {
    let display = ui.output_status.with(|s| s.display.clone());
    let obs = ui.links.with(|l| l.obs.clone());
    let states = [&display, &obs];
    if states
        .iter()
        .any(|s| matches!(s, LinkState::Connected(_)))
    {
        Tone::Success
    } else if states.iter().any(|s| matches!(s, LinkState::Error(_))) {
        Tone::Danger
    } else if states
        .iter()
        .any(|s| matches!(s, LinkState::Connecting | LinkState::NeedsAuth))
    {
        Tone::Warning
    } else {
        Tone::Off
    }
}

pub(super) fn unlock_badge_button(ui: Ui) -> AnyView {
    let label = ui.now_t("wb-locked-unlock");
    let mut b = IconButton::new(ti::LOCK, label.clone())
        .colors_from_style()
        .size(ControlSize::Small)
        .with_tooltip(label);
    Arc::make_mut(&mut b.style.layout).flex_shrink = Some(0.0);
    b.style.radius = Some(RadiusTier::Full);
    FramePaint::WARNING.apply(&mut b.style);
    widget(b)
        .key("input-status-unlock")
        .visible(move || ui.settings.with(|s| any_overlay_locked(s)))
        .on_cx(|_, _: &Activate, cx| {
            cx.dispatch_program_all(controls::edit(|s| {
                for o in [
                    &mut s.overlays.display,
                    &mut s.overlays.peer_display,
                    &mut s.overlays.history,
                    &mut s.overlays.danmaku,
                ] {
                    o.lock = Lock::Interactive;
                }
            }));
        })
        .into_any()
}

/// Shared scrollable card shell for floating popup panels.
pub(super) fn overlay_card_shell(
    ui: Ui,
    key: &'static str,
    title: String,
    body: AnyView,
) -> AnyView {
    overlay_card_shell_with_footer(ui, key, title, body, None)
}

/// Shared scrollable card shell with an optional pinned bottom action bar.
pub(super) fn overlay_card_shell_with_footer(
    ui: Ui,
    key: &'static str,
    title: String,
    body: AnyView,
    footer: Option<AnyView>,
) -> AnyView {
    let close = widget(
        IconButton::new(ti::X, ui.now_t("playbook-close"))
            .kind(ButtonKind::Ghost)
            .size(ControlSize::Small)
            .with_tooltip(ui.now_t("playbook-close")),
    )
    .key("input-popup-close")
    .on_cx(move |_, _: &Activate, cx| {
        InputPopupPanel::None.show(ui, cx);
    });

    let header = widget(
        Stack::bar(0.0)
            .gap_step(gap::step::CONTROL)
            .padding_step(inset::step::CARD, inset::step::BAR_Y)
            .surface(SemanticColorRole::Surface)
            .align(AlignSpec::Center)
            .with_layout(|l| l.flex_shrink = Some(0.0)),
    )
    .children((
        widget(Text::new(title).style(Type::Title.style())),
        widget(Stack::spacer()),
        close,
    ));

    let scroll = widget(ScrollView::new(ScrollAxes::Vertical).with_layout(|l| {
        l.width = Some(LengthSpec::Fill);
        l.height = Some(LengthSpec::Px(0.0));
        l.min_height = Some(LengthSpec::Px(0.0));
        l.flex_grow = Some(1.0);
        l.flex_shrink = Some(1.0);
    }))
    .children(
        widget(
            Stack::column(0.0)
                .gap_step(gap::step::CONTROL)
                .padding_step(inset::step::CARD, inset::step::PANEL)
                .width(LengthSpec::Fill),
        )
        .children(body),
    );

    widget(
        Stack::fill_column(0.0)
            .surface(SemanticColorRole::Background)
            .with_layout(|l| {
                l.min_width = Some(LengthSpec::Px(0.0));
                l.min_height = Some(LengthSpec::Px(0.0));
            }),
    )
    .key(key)
    .children((
        header,
        kit::rule(),
        scroll,
        footer.map(|f| {
            widget(
                Stack::column(0.0)
                    .width(LengthSpec::Fill)
                    .surface(SemanticColorRole::Surface)
                    .with_layout(|l| {
                        l.flex_shrink = Some(0.0);
                    }),
            )
            .children((
                kit::rule(),
                widget(
                    Stack::row(0.0)
                        .padding_step(inset::step::CARD, inset::step::BAR_Y)
                        .width(LengthSpec::Fill),
                )
                .children(f),
            ))
        }),
    ))
    .into_any()
}

fn switch_row(
    label: String,
    key: &'static str,
    checked: impl Fn() -> bool + Send + Sync + 'static,
    on_toggle: impl Fn(bool) -> Msg + Send + Sync + 'static,
) -> AnyView {
    let initial = checked();
    let sw = widget(Switch::new("", initial).accessible_name(label.clone()))
        .key(key)
        .bind(move |s: &mut Switch| s.checked = checked())
        .on_cx(move |_, e: &ToggleChanged, cx| {
            cx.dispatch_program_all(on_toggle(e.checked));
        });
    widget(
        Stack::row(0.0)
            .gap_step(gap::step::CONTROL)
            .padding_step(inset::step::CARD, inset::step::CHIP_Y)
            .align(AlignSpec::Center)
            .width(LengthSpec::Fill),
    )
    .children((
        widget(Text::new(label).style(Type::Label.style())),
        widget(Stack::spacer()),
        sw,
    ))
    .into_any()
}

/// Merged Live Output & Windows management overlay card (`InputPopupPanel::Output`).
pub(super) fn live_windows_card(ui: Ui) -> AnyView {
    let spout_label = ui.now_t("wb-spout-toggle");
    let spout_switch = widget(
        Switch::new(
            "",
            ui.settings.with_untracked(|s| s.output.display.enabled),
        )
        .accessible_name(spout_label.clone()),
    )
    .key("input-output-spout-toggle")
    .bind(move |s: &mut Switch| s.checked = ui.settings.with(|c| c.output.display.enabled))
    .on_cx(move |_, e: &ToggleChanged, cx| {
        let checked = e.checked;
        cx.dispatch_program_all(controls::edit(move |s| s.output.display.enabled = checked));
    });

    let statuses = widget(kit::card_frame(RadiusTier::Lg).width(LengthSpec::Fill)).children(
        kit::divided(vec![
            widget(
                Stack::row(0.0)
                    .gap_step(gap::step::CONTROL)
                    .padding_step(inset::step::CARD, inset::step::BAR_Y)
                    .align(AlignSpec::Center)
                    .width(LengthSpec::Fill),
            )
            .children((
                widget(Text::new(ui.now_t("output-obs-title")).style(Type::Label.style())),
                widget(Stack::spacer()),
                overlay_status_badge(ui, move || ui.links.with(|l| l.obs.clone())),
            ))
            .into_any(),
            widget(
                Stack::row(0.0)
                    .gap_step(gap::step::CONTROL)
                    .padding_step(inset::step::CARD, inset::step::CHIP_Y)
                    .align(AlignSpec::Center)
                    .width(LengthSpec::Fill),
            )
            .children((
                widget(Text::new(spout_label).style(Type::Label.style())),
                widget(Stack::spacer()),
                overlay_status_badge(ui, move || ui.output_status.with(|o| o.display.clone())),
                spout_switch,
            ))
            .into_any(),
            switch_row(
                ui.now_t("window-display"),
                "input-output-display-toggle",
                move || ui.settings.with(|s| s.overlays.display.visible),
                |v| controls::edit(move |s| s.overlays.display.visible = v),
            ),
        ]),
    );

    let obs_steps = dynamic(
        move || (ui.locale.get(), ui.settings.with(|s| s.output.display.enabled)),
        move |(_, enabled)| {
            if !*enabled {
                return widget(Stack::row(0.0)).into_any();
            }
            let step1 = ui.now_t(if cfg!(target_os = "macos") {
                "onboard-obs-step-1-mac"
            } else {
                "onboard-obs-step-1"
            });
            let step2 = ui.now_t("onboard-obs-step-2");
            kit::callout(Tone::Accent, format!("{step1} · {step2}"))
        },
    );

    let sample_btn = widget(
        Button::new(ui.now_t("output-sample"))
            .icon(ti::PLAYER_PLAY)
            .kind(ButtonKind::Subtle)
            .size(ControlSize::Small),
    )
    .key("input-output-play-sample")
    .on_cx(|_, _: &Activate, cx| cx.dispatch_program_all(Msg::PlaySample));

    let obs_btn = widget(
        Button::new(ui.now_t("wb-open-output-settings"))
            .icon(ti::EXTERNAL_LINK)
            .kind(ButtonKind::Primary)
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

    let output_actions = widget(
        Stack::row(0.0)
            .gap_step(gap::step::CONTROL)
            .wrap(true)
            .width(LengthSpec::Fill),
    )
    .children((sample_btn, obs_btn));

    let window_rows = kit::divided(vec![
        switch_row(
            ui.now_t("window-history"),
            "input-win-toggle-history",
            move || ui.settings.with(|s| s.overlays.history.visible),
            |v| controls::edit(move |s| s.overlays.history.visible = v),
        ),
        switch_row(
            ui.now_t("window-danmaku"),
            "input-win-toggle-danmaku",
            move || ui.settings.with(|s| s.history.chat.separate && s.overlays.danmaku.visible),
            |v| {
                controls::edit(move |s| {
                    if v {
                        s.history.chat.separate = true;
                    }
                    s.overlays.danmaku.visible = v;
                })
            },
        ),
        switch_row(
            ui.now_t("window-script"),
            "input-win-toggle-script",
            move || ui.script_window_open.get(),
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

    // Asked twice: mid-stream, moving every overlay back breaks a window
    // capture in OBS.
    let reset_btn = controls::confirm(
        *ui,
        ui.now_t("wb-reset-positions-confirm"),
        ui.now_t("wb-reset-positions"),
        move |armed| {
            widget(
                Button::new(ui.now_t("wb-reset-positions"))
                    .icon(ti::REFRESH)
                    .kind(ButtonKind::Subtle)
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
            .gap_step(gap::step::CONTROL)
            .wrap(true)
            .width(LengthSpec::Fill),
    )
    .children((lock_btn, reset_btn));

    let body = widget(
        Stack::column(0.0)
            .gap_step(gap::step::CONTROL)
            .width(LengthSpec::Fill),
    )
    .children((
        Type::Overline.view(ui.now_t("wb-output-section")),
        statuses,
        obs_steps,
        output_actions,
        kit::rule(),
        Type::Overline.view(ui.now_t("wb-windows-section")),
        windows_card,
    ))
    .into_any();

    overlay_card_shell_with_footer(
        ui,
        "input-overlay-output",
        ui.now_t("wb-live-windows-title"),
        body,
        Some(footer_actions.into_any()),
    )
}

fn choice_card_style(active: bool) -> NodeStyle {
    let mut st = NodeStyle::default();
    {
        let l = Arc::make_mut(&mut st.layout);
        l.padding_left = Some(LengthSpec::Px(inset::CHIP_X));
        l.padding_right = Some(LengthSpec::Px(inset::CHIP_X));
        l.padding_top = Some(LengthSpec::Px(inset::CHIP_Y));
        l.padding_bottom = Some(LengthSpec::Px(inset::CHIP_Y));
    }
    st.radius = Some(RadiusTier::Md);
    FramePaint::chosen_or(active, FramePaint::CARD).apply(&mut st);
    st
}

fn skin_thumb_card_style(active: bool) -> NodeStyle {
    let mut st = NodeStyle::default();
    {
        let l = Arc::make_mut(&mut st.layout);
        l.width = Some(LengthSpec::Fill);
        l.padding_left = Some(LengthSpec::Px(SKIN_CARD_PAD));
        l.padding_right = Some(LengthSpec::Px(SKIN_CARD_PAD));
        l.padding_top = Some(LengthSpec::Px(SKIN_CARD_PAD));
        l.padding_bottom = Some(LengthSpec::Px(SKIN_CARD_PAD));
    }
    st.radius = Some(RadiusTier::Md);
    FramePaint::chosen_or(active, FramePaint::CARD).apply(&mut st);
    if active {
        st = st.ring(SemanticColorRole::Accent, kit::HAIRLINE);
    }
    st
}

/// Overlay card ②: Quick Skin switching. Profiles live with the characters:
/// switching one changes characters and windows too, not only the look.
pub(super) fn appearance_card(ui: Ui) -> AnyView {
    let skins_list = dynamic(
        move || {
            (
                ui.locale.get(),
                ui.skins.get(),
                ui.settings.with(|s| s.skin.id.clone()),
                ui.chrome_dark.get(),
            )
        },
        move |(_, rows, active_id, dark)| {
            let cards: Vec<AnyView> = rows
                .iter()
                .map(|row| {
                    let id = row.id.clone();
                    let active = id == *active_id;
                    let backdrop = BackgroundImage::url(kit::checker_url(*dark));
                    let well = widget(
                        Stack::row(0.0)
                            .width(LengthSpec::Fill)
                            .height(LengthSpec::Px(SKIN_THUMB_H))
                            .align(AlignSpec::Center)
                            .justify(JustifySpec::Center)
                            .radius(RadiusTier::Sm)
                            .with_layout(move |l| {
                                l.position = PositionSpec::Relative;
                                l.overflow_x = OverflowSpec::Hidden;
                                l.overflow_y = OverflowSpec::Hidden;
                                l.paint.background_layers = vec![backdrop];
                            }),
                    )
                    .children(crate::ui::settings::skin_grid::miniature(
                        &crate::ui::settings::skin_grid::thumb(row),
                    ));

                    let label_row = widget(
                        Stack::row(0.0)
                            .gap_step(gap::step::HAIR)
                            .align(AlignSpec::Center)
                            .width(LengthSpec::Fill)
                            .with_layout(|l| l.min_width = Some(LengthSpec::Px(0.0))),
                    )
                    .children((
                        widget(
                            Text::new(row.name.clone())
                                .decorative()
                                .style(Type::Small.one_line()),
                        ),
                        active.then(|| {
                            widget(
                                IconGlyph::new(ti::CHECK)
                                    .size(icon::SM)
                                    .role(SemanticColorRole::AccentOnSoft)
                                    .decorative(),
                            )
                        }),
                    ));

                    let body = widget(
                        Stack::column(0.0)
                            .gap_step(gap::step::TIGHT)
                            .width(LengthSpec::Fill)
                            .with_layout(|l| l.min_width = Some(LengthSpec::Px(0.0))),
                    )
                    .children((well, label_row));

                    let b = Button::new("")
                        .accessible_name(row.name.clone())
                        .kind(ButtonKind::Ghost)
                        .size(ControlSize::Small)
                        .style(skin_thumb_card_style(active));

                    let card_btn = widget(b)
                        .key(format!("input-skin-choice-{}", row.id))
                        .children(body)
                        .on_cx(move |_, _: &Activate, cx| {
                            let id = id.clone();
                            cx.dispatch_program_all(controls::edit(move |s| s.skin.id = id));
                        });

                    widget(Stack::column(0.0).with_layout(|l| {
                        l.width = Some(crate::ui::surface::calc(GRID_COL_PCT, GRID_COL_OFFSET));
                    }))
                    .children(card_btn)
                    .into_any()
                })
                .collect();
            widget(
                Stack::row(SKIN_GRID_GAP)
                    .wrap(true)
                    .width(LengthSpec::Fill)
                    .with_layout(|l| {
                        l.row_gap = Some(LengthSpec::Px(SKIN_GRID_GAP));
                    }),
            )
            .children(cards)
            .into_any()
        },
    );

    let skins_header = widget(
        Stack::row(0.0)
            .align(AlignSpec::Center)
            .width(LengthSpec::Fill),
    )
    .children((
        Type::Overline.view(ui.now_t("settings-skins")),
        widget(Stack::spacer()),
        widget(
            Button::new(ui.now_t("wb-open-skins-settings"))
                .kind(ButtonKind::Ghost)
                .size(ControlSize::Small),
        )
        .on_cx(move |_, _: &Activate, cx| {
            InputPopupPanel::None.show(ui, cx);
            cx.dispatch_program_all(Msg::Window(WindowMsg::SettingsTarget {
                page: Page::LookPlayback,
                subtab: 0,
                advanced: false,
            }));
        }),
    ));

    let body = widget(
        Stack::column(0.0)
            .gap_step(gap::step::CONTROL)
            .width(LengthSpec::Fill),
    )
    .children((skins_header, skins_list))
    .into_any();

    overlay_card_shell(
        ui,
        "input-overlay-appearance",
        ui.now_t("wb-appearance-title"),
        body,
    )
}

/// Profile switching, with what switching changes: characters, skin and
/// windows all come with the profile.
fn profiles_section(ui: Ui) -> AnyView {
    let profiles_list = dynamic(
        move || {
            (
                ui.locale.get(),
                ui.backup.with(|b| b.profiles.clone()),
                ui.settings.with(|s| s.general.profile.clone()),
            )
        },
        move |(_, profiles, active)| {
            if profiles.is_empty() {
                return widget(
                    Text::new(ui.now_t("wb-no-profiles"))
                        .style(Type::Caption.style())
                        .color(SemanticColorRole::Muted),
                )
                .into_any();
            }
            let buttons: Vec<AnyView> = profiles
                .iter()
                .map(|(id, name)| {
                    let id = id.clone();
                    let is_active = active.as_deref() == Some(id.as_str());
                    let b = Button::new("")
                        .accessible_name(name.clone())
                        .kind(ButtonKind::Ghost)
                        .size(ControlSize::Small)
                        .style(choice_card_style(is_active));
                    widget(b)
                        .key(format!("input-profile-choice-{id}"))
                        .children(
                            widget(
                                Stack::row(0.0)
                                    .gap_step(gap::step::TIGHT)
                                    .align(AlignSpec::Center),
                            )
                            .children((
                                widget(
                                    Text::new(name.clone())
                                        .decorative()
                                        .style(Type::Small.style()),
                                ),
                                is_active.then(|| {
                                    widget(
                                        IconGlyph::new(ti::CHECK)
                                            .size(icon::SM)
                                            .role(SemanticColorRole::AccentOnSoft)
                                            .decorative(),
                                    )
                                }),
                            )),
                        )
                        .on_cx(move |_, _: &Activate, cx| {
                            cx.dispatch_program_all(Msg::Profile(ProfileMsg::Switch(id.clone())));
                        })
                        .into_any()
                })
                .collect();
            widget(
                Stack::row(0.0)
                    .gap_step(gap::step::TIGHT)
                    .wrap(true)
                    .width(LengthSpec::Fill),
            )
            .children(buttons)
            .into_any()
        },
    );

    let profiles_header = widget(
        Stack::row(0.0)
            .align(AlignSpec::Center)
            .width(LengthSpec::Fill),
    )
    .children((
        Type::Overline.view(ui.now_t("general-profiles")),
        widget(Stack::spacer()),
        widget(
            Button::new(ui.now_t("wb-open-profiles-settings"))
                .kind(ButtonKind::Ghost)
                .size(ControlSize::Small),
        )
        .on_cx(move |_, _: &Activate, cx| {
            InputPopupPanel::None.show(ui, cx);
            cx.dispatch_program_all(Msg::Window(WindowMsg::SettingsTarget {
                page: Page::RolesProfiles,
                subtab: 0,
                advanced: false,
            }));
        }),
    ));

    let hint = widget(
        Text::new(ui.now_t("wb-profiles-switch-hint"))
            .style(Type::Micro.style())
            .color(SemanticColorRole::Muted),
    )
    .key("input-profiles-hint");
    widget(
        Stack::column(0.0)
            .gap_step(gap::step::TIGHT)
            .width(LengthSpec::Fill),
    )
    .children((profiles_header, hint, profiles_list))
    .into_any()
}

/// Overlay card ③: Active speaker name editing and multi-character switching.
pub(super) fn character_card(ui: Ui) -> AnyView {
    // The name is edited behind a button: opened mid-stream to switch, a
    // stray click must not rename the speaker on air. The first-run guide,
    // or a character with no name yet, starts with the field open.
    let renaming = signal(ui.settings.with_untracked(|s| {
        !s.general.onboarding_done || s.general.active_character().name.trim().is_empty()
    }));
    let speaker_focused = signal(false);
    let initial_speaker = ui
        .settings
        .with_untracked(|s| s.general.active_character().name);
    let mut name_style = Type::Strong.style();
    {
        let l = Arc::make_mut(&mut name_style.layout);
        l.flex_grow = Some(1.0);
        l.flex_shrink = Some(1.0);
        l.min_width = Some(LengthSpec::Px(0.0));
    }
    let name_line = widget(
        Stack::row(0.0)
            .gap_step(gap::step::TIGHT)
            .align(AlignSpec::Center)
            .width(LengthSpec::Fill),
    )
    .key("input-character-name-line")
    .visible(move || !renaming.get())
    .children((
        widget(Text::new("").style(name_style).truncating()).bind(move |t: &mut Text| {
            let name = ui.settings.with(|s| s.general.active_character().name);
            if t.value != name {
                t.value = name;
            }
        }),
        widget(
            Button::new(ui.now_t("wb-character-rename"))
                .icon(ti::PENCIL)
                .icon_size(icon::SM)
                .kind(ButtonKind::Subtle)
                .size(ControlSize::Small),
        )
        .key("input-character-rename")
        .on(move |_: &Activate| renaming.set(true)),
    ));
    let field = widget(
        Stack::column(0.0)
            .gap_step(gap::step::TIGHT)
            .width(LengthSpec::Fill),
    )
    .visible(move || renaming.get())
    .children((
        widget(
            kit::text_input(initial_speaker)
                .label(ui.now_t("onboard-speaker"))
                .placeholder(ui.now_t("general-speaker-hint"))
                .size(ControlSize::Small),
        )
        .key("input-character-speaker")
        .on(move |e: &FocusWithinChanged| {
            speaker_focused.set_if_changed(e.focused);
        })
        .bind(move |t: &mut nana_ui::runtime::TextInput| {
            if !speaker_focused.get() {
                let next = ui.settings.with(|s| s.general.active_character().name);
                if t.state.value.as_ref() != next.as_str() {
                    t.state.replace_value(next);
                }
            }
        })
        .on_cx(|_, e: &TextChanged, cx| {
            let v = e.value.to_string();
            cx.dispatch_program_all(controls::edit(move |s| {
                let i = s.general.character;
                if let Some(c) = s.general.characters.get_mut(i) {
                    c.name = v;
                }
            }));
        }),
        widget(
            Stack::row(0.0)
                .align(AlignSpec::Center)
                .width(LengthSpec::Fill),
        )
        .children((
            widget(Stack::spacer()),
            widget(
                Button::new(ui.now_t("wb-character-rename-done"))
                    .kind(ButtonKind::Subtle)
                    .size(ControlSize::Small),
            )
            .key("input-character-rename-done")
            .on(move |_: &Activate| renaming.set(false)),
        )),
    ));
    let speaker_row = widget(
        Stack::column(0.0)
            .gap_step(gap::step::TIGHT)
            .width(LengthSpec::Fill),
    )
    .children((
        Type::Overline.view(ui.now_t("onboard-speaker")),
        name_line,
        field,
    ));

    let characters_list = dynamic(
        move || {
            (
                ui.locale.get(),
                ui.settings.with(|s| {
                    let names: Vec<String> = s
                        .general
                        .characters
                        .iter()
                        .enumerate()
                        .map(|(i, c)| crate::ui::character_name(ui, i, c))
                        .collect();
                    (names, s.general.character)
                }),
            )
        },
        move |(_, (names, active))| {
            if names.len() < 2 {
                return widget(Stack::row(0.0)).into_any();
            }
            let buttons: Vec<AnyView> = names
                .iter()
                .enumerate()
                .map(|(i, name)| {
                    let is_active = i == *active;
                    let b = Button::new("")
                        .accessible_name(name.clone())
                        .kind(ButtonKind::Ghost)
                        .size(ControlSize::Small)
                        .style(choice_card_style(is_active));
                    widget(b)
                        .key(format!("input-character-choice-{i}"))
                        .children(
                            widget(
                                Stack::row(0.0)
                                    .gap_step(gap::step::TIGHT)
                                    .align(AlignSpec::Center),
                            )
                            .children((
                                widget(
                                    Text::new(name.clone())
                                        .decorative()
                                        .style(Type::Small.style()),
                                ),
                                is_active.then(|| {
                                    widget(
                                        IconGlyph::new(ti::CHECK)
                                            .size(icon::SM)
                                            .role(SemanticColorRole::AccentOnSoft)
                                            .decorative(),
                                    )
                                }),
                            )),
                        )
                        .on_cx(move |_, _: &Activate, cx| {
                            cx.dispatch_program_all(Msg::Hotkey(GlobalAction::Character(i)));
                        })
                        .into_any()
                })
                .collect();
            widget(
                Stack::column(0.0)
                    .gap_step(gap::step::TIGHT)
                    .width(LengthSpec::Fill),
            )
            .children((
                Type::Overline.view(ui.now_t("wb-character-switch")),
                widget(
                    Stack::row(0.0)
                        .gap_step(gap::step::TIGHT)
                        .wrap(true)
                        .width(LengthSpec::Fill),
                )
                .children(buttons),
            ))
            .into_any()
        },
    );

    let footer = widget(
        Stack::row(0.0)
            .width(LengthSpec::Fill)
            .align(AlignSpec::Center),
    )
    .children((
        widget(Stack::spacer()),
        widget(
            Button::new(ui.now_t("wb-open-characters-settings"))
                .kind(ButtonKind::Subtle)
                .size(ControlSize::Small),
        )
        .key("input-character-open-settings")
        .on_cx(move |_, _: &Activate, cx| {
            InputPopupPanel::None.show(ui, cx);
            cx.dispatch_program_all(Msg::Window(WindowMsg::SettingsTarget {
                page: Page::RolesProfiles,
                subtab: 0,
                advanced: false,
            }));
        }),
    ))
    .into_any();

    let body = widget(
        Stack::column(0.0)
            .gap_step(gap::step::CONTROL)
            .width(LengthSpec::Fill),
    )
    .children((
        characters_list,
        speaker_row,
        kit::rule(),
        profiles_section(ui),
    ))
    .into_any();

    overlay_card_shell_with_footer(
        ui,
        "input-overlay-character",
        ui.now_t("wb-character-title"),
        body,
        Some(footer),
    )
}

/// Overlay card ④: Input Mode switcher (Compose / Mirror / Script) with descriptions.
pub(super) fn mode_card(ui: Ui) -> AnyView {
    let body = dynamic(
        move || (ui.locale.get(), ui.settings.with(|s| s.general.input_mode)),
        move |(_, current)| {
            let cards: Vec<AnyView> = [
                (
                    InputMode::Compose,
                    "input-mode-choice-compose",
                    ti::KEYBOARD,
                    "mode-compose",
                    "mode-compose-hint",
                ),
                (
                    InputMode::Mirror,
                    "input-mode-choice-mirror",
                    ti::BOLT,
                    "mode-mirror",
                    "mode-mirror-hint",
                ),
                (
                    InputMode::Script,
                    "input-mode-choice-script",
                    ti::FILE_TEXT,
                    "mode-script",
                    "mode-script-hint",
                ),
            ]
            .into_iter()
            .map(|(mode, key_id, glyph, title_key, hint_key)| {
                let active = *current == mode;
                let mut st = choice_card_style(active);
                Arc::make_mut(&mut st.layout).width = Some(LengthSpec::Fill);
                if active && mode == InputMode::Mirror {
                    st.border = Some(SemanticColorRole::Warning);
                    st.interaction.hovered.border = Some(SemanticColorRole::Warning);
                }
                let title = ui.now_t(title_key);
                let hint = ui.now_t(hint_key);
                widget(
                    Button::new("")
                        .accessible_name(title.clone())
                        .kind(ButtonKind::Ghost)
                        .size(ControlSize::Small)
                        .style(st),
                )
                .key(key_id)
                .children(
                    widget(
                        Stack::row(0.0)
                            .gap_step(gap::step::CONTROL)
                            .align(AlignSpec::Center)
                            .width(LengthSpec::Fill),
                    )
                    .children((
                        widget(IconGlyph::new(glyph).size(icon::MD).decorative()),
                        widget(
                            Stack::column(0.0)
                                .gap_step(gap::step::HAIR)
                                .with_layout(|l| {
                                    l.flex_grow = Some(1.0);
                                    l.flex_shrink = Some(1.0);
                                    l.min_width = Some(LengthSpec::Px(0.0));
                                }),
                        )
                        .children((
                            widget(Text::new(title).decorative().style(Type::Strong.style())),
                            widget(
                                Text::new(hint)
                                    .decorative()
                                    .style(Type::Micro.style())
                                    .color(SemanticColorRole::Muted),
                            ),
                        )),
                        active.then(|| {
                            widget(
                                IconGlyph::new(ti::CHECK)
                                    .size(icon::SM)
                                    .role(SemanticColorRole::AccentOnSoft)
                                    .decorative(),
                            )
                        }),
                    )),
                )
                .on_cx(move |_, _: &Activate, cx| {
                    InputPopupPanel::None.show(ui, cx);
                    cx.dispatch_program_all(controls::edit(move |s| s.general.input_mode = mode));
                    if mode == InputMode::Script {
                        cx.dispatch_program_all(Msg::Window(WindowMsg::Show(WindowKind::Script)));
                    }
                })
                .into_any()
            })
            .collect();

            widget(
                Stack::column(0.0)
                    .gap_step(gap::step::TIGHT)
                    .width(LengthSpec::Fill),
            )
            .children(cards)
            .into_any()
        },
    )
    .into_any();

    overlay_card_shell(
        ui,
        "input-overlay-mode",
        ui.now_t("wb-mode-title"),
        body,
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
            LinkState::Connecting => (I18N.t_in(locale, "int-status-connecting"), StatusTone::Warning),
            LinkState::Connected(text) => (text, StatusTone::Success),
            LinkState::NeedsAuth => (I18N.t_in(locale, "int-status-needs-token"), StatusTone::Warning),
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
