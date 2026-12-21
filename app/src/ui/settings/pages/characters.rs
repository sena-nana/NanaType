//! The character menu on the right of Appearance & Playback's tab bar. It
//! edits the character in use in place (avatar, name, name colour, own look,
//! order, copy, remove) and lists the characters to switch to, then New.
//! There is no Characters page: every link that edits characters opens this
//! menu ([`open`]).
use super::*;
use nana_ui::runtime::{Popover, PopoverAlignment};

/// Wide enough for the name field beside the avatar and the colour.
const MENU_WIDTH: f32 = 360.0;
/// The avatar of the character being edited, which is also its picker.
const AVATAR: f32 = 32.0;
/// The avatars in the switch list.
const LIST_AVATAR: f32 = 20.0;
/// The switch list scrolls past this height.
const LIST_MAX_HEIGHT: f32 = 240.0;

/// Appearance & Playback with the character menu open, on the tab shown if
/// it is already there.
pub fn open(ui: Ui) -> Msg {
    ui.settings_ui.character_menu.set(true);
    let route = match ui.settings_ui.route.get_untracked() {
        route @ SettingsRoute::LookPlayback(_) => route,
        _ => SettingsRoute::LookPlayback(LookPlaybackTab::Components),
    };
    Msg::Window(WindowMsg::SettingsTarget {
        route,
        advanced: false,
    })
}

/// The menu. Built once: its trigger follows the name in use in place, so
/// typing the name inside keeps the field's focus.
pub(super) fn character_menu(ui: Ui) -> AnyView {
    let current = move || {
        ui.chrome.settings.with(|s| {
            let i = s.general.character;
            s.general
                .characters
                .get(i)
                .map(|c| crate::ui::character_name(ui, i, c))
                .unwrap_or_default()
        })
    };
    let mut popover = Popover::new()
        .trigger_picker(Some(ti::USER), current(), ButtonKind::Ghost)
        .alignment(PopoverAlignment::End)
        .width(MENU_WIDTH);
    popover.open = ui.settings_ui.character_menu.get_untracked();
    widget(popover)
        .key("look-character-menu")
        .bind(move |p: &mut Popover| {
            let open = ui.settings_ui.character_menu.get();
            if p.open != open {
                p.open = open;
            }
            let _ = ui.chrome.locale.get();
            let name = current();
            if p.trigger.as_ref() != name.as_str() {
                p.trigger = name.as_str().into();
            }
            let spoken = ui.tr("look-character-menu", &[("name", name.into())]);
            if p.accessible_name.as_ref() != spoken.as_str() {
                p.accessible_name = spoken.into();
            }
        })
        .on(move |e: &PopoverToggled| {
            ui.settings_ui.character_menu.set_if_changed(e.open);
        })
        .on(move |_: &PopoverClosed| {
            ui.settings_ui.character_menu.set_if_changed(false);
        })
        .children(
            widget(
                Stack::column(0.0)
                    .gap_step(gap::step::CONTROL)
                    .width(LengthSpec::Fill),
            )
            .children((
                editor(ui),
                crate::ui::kit::divider(),
                switch_list(ui),
                new_button(ui),
            )),
        )
        .into_any()
}

/// The character in use, rebuilt when another is in use or one is added or
/// removed; typing its name does not rebuild it.
fn editor(ui: Ui) -> AnyView {
    dynamic(
        move || {
            ui.chrome
                .settings
                .with(|s| (s.general.character, s.general.characters.len()))
        },
        move |&(i, n)| {
            if i >= n {
                return widget(Stack::column(0.0)).into_any();
            }
            widget(
                Stack::column(0.0)
                    .gap_step(gap::step::CONTROL)
                    .width(LengthSpec::Fill),
            )
            .key(format!("look-character-editor-{i}"))
            .children((identity_line(ui, i), tools_line(ui, i, n)))
            .into_any()
        },
    )
    .into_any()
}

/// Avatar (press to pick; clear), name and name colour (reset).
fn identity_line(ui: Ui, i: usize) -> AnyView {
    let has = move |f: fn(&nanatype_settings::Character) -> bool| {
        move || {
            ui.chrome
                .settings
                .with(|s| s.general.characters.get(i).is_some_and(f))
        }
    };
    let c = ui
        .chrome
        .settings
        .with_untracked(|s| s.general.characters[i].clone());
    let mut name = crate::ui::kit::text_input(c.name.clone())
        .label(ui.now_t("general-speaker"))
        .size(ControlSize::Small)
        .placeholder(ui.tr("general-character-unnamed", &[("n", (i as u64 + 1).into())]));
    name.accessible_description = Some(ui.now_t("general-speaker-hint").into());
    {
        let l = Arc::make_mut(&mut name.style.layout);
        l.flex_basis = Some(LengthSpec::Px(0.0));
        l.flex_grow = Some(1.0);
        l.min_width = Some(LengthSpec::Px(field::XS));
    }
    widget(
        Stack::row(0.0)
            .gap_step(gap::step::CONTROL)
            .align(AlignSpec::Center)
            .width(LengthSpec::Fill),
    )
    .children((
        avatar_picker(ui, i),
        widget(Stack::row(0.0))
            .visible(has(|c| c.avatar.is_some()))
            .children(icon_action(ui, "general-avatar-clear", ti::X, move || {
                Msg::Settings(SettingsMsg::ClearCharacterAvatar(i))
            })),
        widget(name)
            .key("look-character-name")
            .bind(move |input: &mut nana_ui::runtime::TextInput| {
                let v = ui.chrome.settings.with(|s| {
                    s.general
                        .characters
                        .get(i)
                        .map(|c| c.name.clone())
                        .unwrap_or_default()
                });
                if input.state.value.as_ref() != v.as_str() {
                    input.state.replace_value(v);
                }
            })
            .on_cx(move |_, e: &TextChanged, cx| {
                cx.dispatch_program_all(Msg::Settings(SettingsMsg::SetCharacterName {
                    index: i,
                    name: e.value.to_string(),
                }))
            }),
        widget(
            Stack::row(0.0)
                .gap_step(gap::step::TIGHT)
                .align(AlignSpec::Center)
                .with_layout(|l| l.flex_shrink = Some(0.0)),
        )
        .children((
            widget(Stack::row(0.0).width(LengthSpec::Px(field::XS))).children(
                crate::ui::kit::color_field(
                    c.color.unwrap_or(Rgba8::WHITE),
                    Some(ui.now_t("general-character-color")),
                    move || {
                        ui.chrome
                            .settings
                            .with(|s| s.general.characters.get(i).and_then(|c| c.color))
                            .unwrap_or(Rgba8::WHITE)
                    },
                )
                .key("look-character-color")
                .on_cx(move |_, e: &ColorChanged, cx| {
                    let color = crate::skin_theme::rgba8_from_f32(e.value);
                    cx.dispatch_program_all(Msg::Settings(SettingsMsg::SetCharacterColor {
                        index: i,
                        color: Some(color),
                    }))
                }),
            ),
            widget(Stack::row(0.0))
                .visible(has(|c| c.color.is_some()))
                .children(icon_action(
                    ui,
                    "general-character-color-reset",
                    ti::RESTORE,
                    move || {
                        Msg::Settings(SettingsMsg::SetCharacterColor {
                            index: i,
                            color: None,
                        })
                    },
                )),
        )),
    ))
    .into_any()
}

/// Own look; then order, copy and remove (the last one cannot go).
fn tools_line(ui: Ui, i: usize, n: usize) -> AnyView {
    let when = move |glyph, key: &str, enabled: bool, msg: SettingsMsg| {
        crate::ui::kit::icon_action(glyph, ui.now_t(key), enabled, move || {
            Msg::Settings(msg.clone())
        })
    };
    widget(
        Stack::row(0.0)
            .gap_step(gap::step::CONTROL)
            .align(AlignSpec::Center)
            .wrap(true)
            .width(LengthSpec::Fill),
    )
    .children((
        own_look_switch(ui, i),
        crate::ui::kit::spacer(),
        widget(
            Stack::row(0.0)
                .gap_step(gap::step::TIGHT)
                .align(AlignSpec::Center)
                .with_layout(|l| l.flex_shrink = Some(0.0)),
        )
        .children((
            when(
                ti::ARROW_UP,
                "general-character-up",
                i > 0,
                SettingsMsg::MoveCharacter {
                    index: i,
                    delta: -1,
                },
            ),
            when(
                ti::ARROW_DOWN,
                "general-character-down",
                i + 1 < n,
                SettingsMsg::MoveCharacter { index: i, delta: 1 },
            ),
            when(
                ti::COPY,
                "general-character-duplicate",
                n < nanatype_settings::MAX_CHARACTERS,
                SettingsMsg::DuplicateCharacter(i),
            ),
            (n > 1).then(|| {
                crate::ui::kit::confirm_icon(
                    *ui,
                    ti::TRASH,
                    ui.now_t("assets-remove"),
                    ui.now_t("general-character-remove-confirm"),
                    ui.now_t("assets-remove"),
                    move || Msg::Settings(SettingsMsg::RemoveCharacter(i)),
                )
            }),
        )),
    ))
    .into_any()
}

/// Character `i`'s avatar as the chat shows it: the picked picture over the
/// name's initial, on its name colour (or the accent). Picking, clearing,
/// renaming or recolouring redraws it.
fn avatar(ui: Ui, i: usize, size: f32) -> AnyView {
    dynamic(
        move || {
            ui.chrome.settings.with(|s| {
                s.general.characters.get(i).map(|c| {
                    (
                        c.avatar.clone(),
                        crate::ui::character_name(ui, i, c),
                        c.color,
                    )
                })
            })
        },
        move |c| {
            let (avatar, name, color) = c.clone().unwrap_or_default();
            let accent = color.map_or_else(
                || {
                    crate::ui::kit::theme::palette(ui.chrome())
                        .accent
                        .as_rgba_array()
                },
                crate::ui::c,
            );
            crate::ui::danmaku::asset_avatar(ui.stage, avatar, &name, size, accent)
        },
    )
    .into_any()
}

/// Character `i`'s avatar as a button: pointing at it (or focusing it) lays
/// a dark wash and an open glyph over the picture, and its tooltip says it
/// changes the avatar; pressing it picks a new picture.
fn avatar_picker(ui: Ui, i: usize) -> AnyView {
    let hovered = signal(false);
    let focused = signal(false);
    let mut st = nana_ui::runtime::NodeStyle::default();
    {
        let l = Arc::make_mut(&mut st.layout);
        l.position = nana_ui_core::PositionSpec::Absolute;
        l.offset_left = Some(LengthSpec::Px(0.0));
        l.offset_top = Some(LengthSpec::Px(0.0));
        l.width = Some(LengthSpec::Px(AVATAR));
        l.height = Some(LengthSpec::Px(AVATAR));
        l.padding_left = Some(LengthSpec::Px(0.0));
        l.padding_right = Some(LengthSpec::Px(0.0));
        l.padding_top = Some(LengthSpec::Px(0.0));
        l.padding_bottom = Some(LengthSpec::Px(0.0));
        // A veil over the picture, its glyph light in every mode.
        l.paint_colors.background = Some(nana_ui_core::PaintColor::theme_role(
            nana_ui_core::SemanticColorRole::ModalScrim,
        ));
        l.paint_colors.color = Some(nana_ui_core::PaintColor::theme_role(
            nana_ui_core::SemanticColorRole::OnMedia,
        ));
        l.opacity = Some(0.0);
    }
    st.set_radius(Some(RadiusTier::Full));
    let label = ui.now_t("general-avatar-change");
    let button = widget(
        IconButton::new(ti::FOLDER_OPEN, label.clone())
            .size(ControlSize::Small)
            .colors_from_style()
            .with_tooltip(label)
            .style(st),
    )
    .key(format!("general-avatar-pick:{i}"))
    .on(move |e: &nana_ui::runtime::PointerHoverChanged| hovered.set(e.hovered))
    .on(move |e: &nana_ui::runtime::FocusWithinChanged| focused.set(e.focused))
    .bind(move |b: &mut IconButton| {
        let want = if hovered.get() || focused.get() {
            1.0
        } else {
            0.0
        };
        if b.style.layout.opacity != Some(want) {
            Arc::make_mut(&mut b.style.layout).opacity = Some(want);
        }
    })
    .on_cx(move |_, _: &Activate, cx| {
        cx.dispatch_program_all(Msg::PickFile(FileTarget::Avatar(i)))
    });
    // The preview fills what it is given; it keeps its own size here.
    widget(
        Stack::row(0.0)
            .width(LengthSpec::Px(AVATAR))
            .height(LengthSpec::Px(AVATAR))
            .with_layout(|l| {
                l.position = nana_ui_core::PositionSpec::Relative;
                l.flex_shrink = Some(0.0);
            }),
    )
    .children((avatar(ui, i, AVATAR), button))
    .into_any()
}

/// Whether switching to character `i` brings its own look (skin and
/// Appearance & Playback settings). The last character with one keeps it.
fn own_look_switch(ui: Ui, i: usize) -> AnyView {
    let own = ui
        .chrome
        .settings
        .with_untracked(|s| s.general.characters.get(i).is_some_and(|c| c.own));
    let label = ui.now_t("general-character-own");
    let mut sw = crate::ui::kit::compact_switch(own);
    sw.accessible_name = Some(label.as_str().into());
    sw.accessible_description = Some(ui.now_t("general-character-own-hint").into());
    widget(
        Stack::row(0.0)
            .gap_step(gap::step::TIGHT)
            .align(AlignSpec::Center)
            .with_layout(|l| l.flex_shrink = Some(0.0)),
    )
    .children((
        widget(Type::Caption.text(label)),
        info_tip(ui, "general-character-own-hint"),
        widget(sw)
            .key(format!("general-character-own-{i}"))
            .bind(move |sw: &mut Switch| {
                let (on, last) = ui.chrome.settings.with(|s| {
                    let on = s.general.characters.get(i).is_some_and(|c| c.own);
                    let owners = s.general.characters.iter().filter(|c| c.own).count();
                    (on, on && owners <= 1)
                });
                if sw.checked != on {
                    sw.checked = on;
                }
                if sw.disabled != last {
                    sw.disabled = last;
                }
            })
            .on_cx(move |_, e: &ToggleChanged, cx| {
                cx.dispatch_program_all(Msg::Settings(SettingsMsg::SetCharacterOwn {
                    index: i,
                    own: e.checked,
                }));
            }),
    ))
    .into_any()
}

/// Every character, the one in use checked; pressing one switches to it and
/// leaves the menu open to edit it.
fn switch_list(ui: Ui) -> AnyView {
    let rows = dynamic(
        move || {
            let locale = ui.chrome.locale.get();
            ui.chrome.settings.with(|s| {
                let names: Vec<String> = s
                    .general
                    .characters
                    .iter()
                    .enumerate()
                    .map(|(i, c)| crate::ui::character_name(ui, i, c))
                    .collect();
                (locale, names, s.general.character)
            })
        },
        move |(_, names, active)| {
            let rows: Vec<AnyView> = names
                .iter()
                .enumerate()
                .map(|(i, name)| switch_row(ui, i, name.clone(), i == *active))
                .collect();
            widget(
                Stack::column(0.0)
                    .gap_step(gap::step::TIGHT)
                    .width(LengthSpec::Fill),
            )
            .children(rows)
            .into_any()
        },
    );
    widget(ScrollView::new(ScrollAxes::Vertical).with_layout(|l| {
        l.width = Some(LengthSpec::Fill);
        l.max_height = Some(LengthSpec::Px(LIST_MAX_HEIGHT));
    }))
    .key("look-character-list")
    .children(rows)
    .into_any()
}

fn switch_row(ui: Ui, i: usize, name: String, active: bool) -> AnyView {
    let mut style = nana_ui::runtime::NodeStyle::default();
    {
        let l = Arc::make_mut(&mut style.layout);
        l.width = Some(LengthSpec::Fill);
        l.justify_content = JustifySpec::Start;
    }
    let label = if active {
        format!("{name} · {}", ui.now_t("general-character-active"))
    } else {
        name.clone()
    };
    widget(
        Button::new("")
            .accessible_name(label)
            .kind(ButtonKind::Ghost)
            .size(ControlSize::Small)
            .style(style),
    )
    .key(format!("look-character-{i}"))
    .children(
        widget(
            Stack::row(0.0)
                .gap_step(gap::step::TIGHT)
                .align(AlignSpec::Center)
                .width(LengthSpec::Fill),
        )
        .children((
            avatar(ui, i, LIST_AVATAR),
            widget(
                Text::new(name)
                    .decorative()
                    .style({
                        let mut st = Type::Small.style();
                        let l = Arc::make_mut(&mut st.layout);
                        l.min_width = Some(LengthSpec::Px(0.0));
                        l.flex_grow = Some(1.0);
                        l.flex_shrink = Some(1.0);
                        st
                    })
                    .truncating(),
            ),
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
        if !active {
            cx.dispatch_program_all(Msg::Settings(SettingsMsg::SelectCharacter(i)));
        }
    })
    .into_any()
}

/// New character, switched to at once so the editor above shows it.
fn new_button(ui: Ui) -> AnyView {
    widget(
        Button::new(ui.now_t("look-character-new"))
            .icon(ti::PLUS)
            .kind(ButtonKind::Ghost)
            .size(ControlSize::Small),
    )
    .key("look-character-new")
    .bind(move |b: &mut Button| {
        let full = ui
            .chrome
            .settings
            .with(|s| s.general.characters.len() >= nanatype_settings::MAX_CHARACTERS);
        if b.disabled != full {
            b.disabled = full;
        }
    })
    .on_cx(move |_, _: &Activate, cx| {
        let n = ui
            .chrome
            .settings
            .with_untracked(|s| s.general.characters.len());
        cx.dispatch_program_all(Msg::Settings(SettingsMsg::AddCharacter));
        cx.dispatch_program_all(Msg::Settings(SettingsMsg::SelectCharacter(n)));
    })
    .into_any()
}
