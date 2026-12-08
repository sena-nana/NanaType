use super::*;
use crate::ui::input::popup;
const SKIN_GRID_GAP: f32 = gap::CONTROL;
const SKIN_THUMB_H: f32 = 72.0;
const SKIN_CARD_PAD: f32 = inset::TIGHT;
const SKIN_GRID_NARROW_W: f32 = 480.0;

fn choice_card_style(active: bool) -> NodeStyle {
    let mut st = NodeStyle::default();
    {
        let l = Arc::make_mut(&mut st.layout);
        l.padding_left = Some(LengthSpec::Px(inset::CHIP_X));
        l.padding_right = Some(LengthSpec::Px(inset::CHIP_X));
        l.padding_top = Some(LengthSpec::Px(inset::TIGHT));
        l.padding_bottom = Some(LengthSpec::Px(inset::TIGHT));
    }
    st.radius = Some(RadiusTier::Md);
    FramePaint::chosen_or(active, FramePaint::CARD).apply(&mut st);
    st
}

fn mode_card_style(active: bool) -> NodeStyle {
    let mut st = choice_card_style(active);
    let l = Arc::make_mut(&mut st.layout);
    l.width = Some(LengthSpec::Fill);
    l.padding_left = Some(LengthSpec::Px(inset::PANEL));
    l.padding_right = Some(LengthSpec::Px(inset::PANEL));
    l.padding_top = Some(LengthSpec::Px(inset::BAR_Y));
    l.padding_bottom = Some(LengthSpec::Px(inset::BAR_Y));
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

/// Overlay card ②: Profile switching and Quick Skin switching.
pub(in crate::ui::input) fn appearance_card(ui: Ui) -> AnyView {
    let skins_list = dynamic(
        move || {
            (
                ui.locale.get(),
                ui.media.skins.with(|rows| Arc::as_ptr(rows) as usize),
                ui.chrome_dark.get(),
                popup::popover_width(InputPopupPanel::Appearance, ui.input.width.get())
                    < SKIN_GRID_NARROW_W,
            )
        },
        move |(_, _, dark, narrow)| {
            let rows = ui.media.skins.get_untracked();
            let cols = if *narrow { 2.0 } else { 3.0 };
            let col_pct = 100.0 / cols;
            let col_offset = -(SKIN_GRID_GAP * (cols - 1.0) / cols) - kit::HAIRLINE;
            let cards: Vec<AnyView> = rows
                .iter()
                .map(|row| {
                    let id = row.id.clone();
                    let id_for_check = id.clone();
                    let id_for_style = id.clone();
                    let initial_active = ui.settings.with_untracked(|s| s.skin.id == id);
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
                        widget(
                            IconGlyph::new(ti::CHECK)
                                .size(icon::SM)
                                .role(SemanticColorRole::AccentOnSoft)
                                .decorative(),
                        )
                        .visible(move || ui.settings.with(|s| s.skin.id == id_for_check)),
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
                        .style(skin_thumb_card_style(initial_active));

                    let broken = row.error.is_some();
                    let card_btn = widget(b)
                        .key(format!("input-skin-choice-{}", row.id))
                        .bind(move |b: &mut Button| {
                            b.disabled = broken;
                            let active = ui.settings.with(|s| s.skin.id == id_for_style);
                            let next = skin_thumb_card_style(active);
                            if b.style != next {
                                b.style = next;
                            }
                        })
                        .children(body)
                        .on_cx(move |_, _: &Activate, cx| {
                            if broken {
                                return;
                            }
                            let id = id.clone();
                            cx.dispatch_program_all(controls::edit(move |s| s.skin.id = id));
                        });

                    widget(Stack::column(0.0).with_layout(move |l| {
                        l.min_width = Some(LengthSpec::Px(0.0));
                        l.width = Some(crate::ui::surface::calc(col_pct, col_offset));
                    }))
                    .children(card_btn)
                    .into_any()
                })
                .collect();
            widget(
                Stack::row(0.0)
                    .gap_step(gap::step::CONTROL)
                    .wrap(true)
                    .width(LengthSpec::Fill),
            )
            .children(cards)
            .into_any()
        },
    );

    let profiles_list = dynamic(
        move || {
            (
                ui.locale.get(),
                ui.settings_ui.backup.with(|b| b.profiles.clone()),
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
                                        .style({
                                            let mut st = Type::Small.style();
                                            Arc::make_mut(&mut st.layout).min_width =
                                                Some(LengthSpec::Px(0.0));
                                            st
                                        })
                                        .truncating(),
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

    let skins_header = Type::Overline.view(ui.now_t("settings-skins"));
    let profiles_header = Type::Overline.view(ui.now_t("general-profiles"));

    let footer = widget(
        Stack::row(0.0)
            .gap_step(gap::step::TIGHT)
            .wrap(true)
            .align(AlignSpec::Center)
            .width(LengthSpec::Fill),
    )
    .children((
        kit::spacer(),
        widget(
            Button::new(ui.now_t("wb-open-profiles-settings"))
                .icon(ti::EXTERNAL_LINK)
                .icon_size(icon::SM)
                .kind(ButtonKind::Ghost)
                .size(ControlSize::Small),
        )
        .key("input-appearance-open-profiles")
        .on_cx(move |_, _: &Activate, cx| {
            InputPopupPanel::None.show(ui, cx);
            cx.dispatch_program_all(Msg::Window(WindowMsg::SettingsTarget {
                page: Page::RolesProfiles,
                subtab: 0,
                advanced: false,
            }));
        }),
        widget(
            Button::new(ui.now_t("wb-open-skins-settings"))
                .icon(ti::EXTERNAL_LINK)
                .icon_size(icon::SM)
                .kind(ButtonKind::Ghost)
                .size(ControlSize::Small),
        )
        .key("input-appearance-open-skins")
        .on_cx(move |_, _: &Activate, cx| {
            InputPopupPanel::None.show(ui, cx);
            cx.dispatch_program_all(Msg::Window(WindowMsg::SettingsTarget {
                page: Page::LookPlayback,
                subtab: 0,
                advanced: false,
            }));
        }),
    ))
    .into_any();

    let single_line_row =
        widget(kit::card_frame(RadiusTier::Lg).width(LengthSpec::Fill)).children(switch_row(
            ui.now_t("skins-single-line"),
            "input-single-line-toggle",
            move || ui.settings.with(|s| s.skin.single_line),
            |v| controls::edit(move |s| s.skin.single_line = v),
        ));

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
        .children((profiles_header, profiles_list)),
        kit::rule(),
        widget(
            Stack::column(0.0)
                .gap_step(gap::step::TIGHT)
                .width(LengthSpec::Fill),
        )
        .children((skins_header, single_line_row, skins_list)),
    ))
    .into_any();

    overlay_card_shell_with_footer("input-overlay-appearance", body, Some(footer))
}

/// Overlay card ③: Active speaker name editing and multi-character switching.
pub(in crate::ui::input) fn character_card(ui: Ui) -> AnyView {
    let speaker_focused = signal(false);
    let initial_speaker = ui
        .settings
        .with_untracked(|s| s.general.active_character().name);
    let speaker_row = widget(
        Stack::column(0.0)
            .gap_step(gap::step::TIGHT)
            .width(LengthSpec::Fill),
    )
    .children((
        Type::Overline.view(ui.now_t("onboard-speaker")),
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
        move |(_, (names, _active))| {
            let active = ui.settings.with(|s| s.general.character);
            let buttons: Vec<AnyView> = names
                .iter()
                .enumerate()
                .map(|(i, name)| {
                    let is_active = i == active;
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
                                        .style({
                                            let mut st = Type::Small.style();
                                            Arc::make_mut(&mut st.layout).min_width =
                                                Some(LengthSpec::Px(0.0));
                                            st
                                        })
                                        .truncating(),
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
                kit::rule(),
                Type::Overline.view(ui.now_t("settings-roles-profiles")),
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
    )
    .visible(move || ui.settings.with(|s| s.general.characters.len() >= 2));

    let footer = widget(
        Stack::row(0.0)
            .width(LengthSpec::Fill)
            .align(AlignSpec::Center),
    )
    .children((
        widget(Stack::spacer()),
        widget(
            Button::new(ui.now_t("wb-open-characters-settings"))
                .icon(ti::EXTERNAL_LINK)
                .icon_size(icon::SM)
                .kind(ButtonKind::Ghost)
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
    .children((speaker_row, characters_list))
    .into_any();

    overlay_card_shell_with_footer("input-overlay-character", body, Some(footer))
}

/// Overlay card ④: Input Mode switcher (Compose / Mirror / Script) with descriptions.
pub(in crate::ui::input) fn mode_card(ui: Ui) -> AnyView {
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
                let mut st = mode_card_style(active);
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
                                    .style(Type::Caption.style())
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

    overlay_card_shell("input-overlay-mode", body)
}
