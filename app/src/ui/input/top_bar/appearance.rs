use super::*;
use crate::i18n::Locale;
use crate::ui::input::popup;
use nana_ui::runtime::view::{each_virtual, segmented_option};
use nana_ui::runtime::{SegmentedControl, SegmentedOptionChosen};

const SKIN_GRID_GAP: f32 = gap::CONTROL;
const SKIN_THUMB_H: f32 = 72.0;
const SKIN_CARD_PAD: f32 = inset::TIGHT;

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
pub(in crate::ui::input) fn appearance_card(ui: Ui) -> AnyView {
    let skins_list = dynamic(
        move || {
            (
                ui.chrome.locale.get(),
                ui.media.skins.with(|rows| Arc::as_ptr(rows) as usize),
                ui.scene
                    .external_templates
                    .with(|e| Arc::as_ptr(e) as usize),
                ui.chrome
                    .settings
                    .with(|s| crate::ui::scene::global_skin_compat_key(s)),
                ui.chrome.chrome_dark.get(),
            )
        },
        move |(locale, _, _, _, dark)| {
            let locale = *locale;
            let rows = ui.media.skins.get_untracked();
            let active = ui.chrome.settings.with_untracked(|s| s.skin.id.clone());
            let dark = *dark;
            let rows = signal(rows.as_ref().clone());
            each_virtual(
                rows,
                |row: &crate::ui::SkinRow| row.id.clone(),
                SKIN_THUMB_H + 36.0,
                move |row| skin_choice_card(ui, row, &active, dark, locale),
            )
            .grid(172.0, SKIN_GRID_GAP)
            .measured()
            .overscan(180.0)
            .within_nearest_scroll()
            .into_any()
        },
    );

    let skins_header = Type::Overline.view(ui.now_t("settings-skins"));

    let footer = widget(
        Stack::row(0.0)
            .gap_step(gap::step::TIGHT)
            .wrap(true)
            .align(AlignSpec::Center)
            .width(LengthSpec::Fill),
    )
    .children((
        kit::spacer(),
        kit::settings_link_button(ui.now_t("wb-open-skins-settings"), move |cx| {
            InputPopupPanel::None.show(cx);
            cx.dispatch_program_all(Msg::Window(WindowMsg::SettingsTarget {
                route: SettingsRoute::LookPlayback(LookPlaybackTab::Skins),
                advanced: false,
            }));
        })
        .key("input-appearance-open-skins"),
    ))
    .into_any();

    let single_line_row =
        widget(kit::card_frame(RadiusTier::Lg).width(LengthSpec::Fill)).children(kit::switch_row(
            ui.now_t("skins-single-line"),
            "input-single-line-toggle",
            move || ui.chrome.settings.with(|s| s.skin.single_line),
            |v| Msg::Settings(SettingsMsg::SetSkinSingleLine(v)),
        ));

    let body = widget(
        Stack::column(0.0)
            .gap_step(gap::step::TIGHT)
            .width(LengthSpec::Fill),
    )
    .children((skins_header, single_line_row, skins_list))
    .into_any();

    overlay_card_shell_with_footer("input-overlay-appearance", body, Some(footer))
}

fn skin_choice_card(
    ui: Ui,
    row: crate::ui::SkinRow,
    active_skin: &str,
    dark: bool,
    locale: Locale,
) -> AnyView {
    let id = row.id.clone();
    let id_for_check = id.clone();
    let id_for_style = id.clone();
    let initially_active = active_skin == id;
    let well = crate::ui::settings::skin_grid::thumb_well(&row, SKIN_THUMB_H, dark);
    let (compat_short, compat_full) = row.skin.as_ref().map_or((None, None), |skin| {
        crate::ui::scene::check_global_skin_compat_for_ui(*ui, skin, locale)
    });
    let incompatible = compat_full.is_some();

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
        incompatible.then(|| {
            widget(
                StatusBadge::new(I18N.t_in(locale, "skins-incompatible"), StatusTone::Danger)
                    .compact(true),
            )
        }),
        widget(
            IconGlyph::new(ti::CHECK)
                .size(icon::SM)
                .role(SemanticColorRole::AccentOnSoft)
                .decorative(),
        )
        .visible(move || ui.chrome.settings.with(|s| s.skin.id == id_for_check)),
    ));

    let compat_note = compat_short.map(|reason| {
        widget(
            Text::new(reason)
                .decorative()
                .style(Type::Caption.one_line())
                .color(SemanticColorRole::Danger),
        )
    });
    let body = kit::skin_card_tile(
        well,
        label_row.into_any(),
        compat_note.map(|note| note.into_any()),
        gap::step::TIGHT,
        0.0,
    );

    let button = Button::new("")
        .accessible_name(match &compat_full {
            Some(reason) => format!("{} ({reason})", row.name),
            None => row.name.clone(),
        })
        .kind(ButtonKind::Ghost)
        .size(ControlSize::Small)
        .style(skin_thumb_card_style(initially_active));
    let broken = row.error.is_some() || incompatible;

    widget(button)
        .key(format!("input-skin-choice-{}", row.id))
        .bind(move |button: &mut Button| {
            button.disabled = broken;
            let active = ui.chrome.settings.with(|s| s.skin.id == id_for_style);
            let next = skin_thumb_card_style(active);
            if button.style != next {
                button.style = next;
            }
        })
        .children(body)
        .on_cx(move |_, _: &Activate, cx| {
            if !broken {
                cx.dispatch_program_all(Msg::Settings(SettingsMsg::SetSkin(id.clone())));
            }
        })
        .into_any()
}

/// Saved profile switching.
fn profiles_section(ui: Ui) -> AnyView {
    let profiles_list = dynamic(
        move || {
            (
                ui.chrome.locale.get(),
                ui.settings_ui.backup.with(|b| b.profiles.clone()),
                ui.chrome.settings.with(|s| s.general.profile.clone()),
            )
        },
        move |(_, profiles, active)| {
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

    let profiles_header = Type::Overline.view(ui.now_t("general-profiles"));
    widget(
        Stack::column(0.0)
            .gap_step(gap::step::TIGHT)
            .width(LengthSpec::Fill),
    )
    .visible(move || ui.settings_ui.backup.with(|b| b.profiles.len() >= 2))
    .children((profiles_header, profiles_list))
    .into_any()
}

fn character_row(
    ui: Ui,
    i: usize,
    renaming: nana_ui::runtime::view::Signal<Option<usize>>,
) -> AnyView {
    let key = move |part: &str| {
        if i == 0 {
            format!("input-character-{part}")
        } else {
            format!("input-character-{part}-{i}")
        }
    };
    let name_line = dynamic(
        move || {
            let locale = ui.chrome.locale.get();
            ui.chrome.settings.with(|s| {
                let name = s
                    .general
                    .characters
                    .get(i)
                    .map(|c| crate::ui::character_name(ui, i, c))
                    .unwrap_or_default();
                (locale, name, s.general.character == i)
            })
        },
        move |(_, name, active)| {
            let is_active = *active;
            let mut style = choice_card_style(is_active);
            let layout = Arc::make_mut(&mut style.layout);
            layout.flex_grow = Some(1.0);
            layout.flex_shrink = Some(1.0);
            layout.min_width = Some(LengthSpec::Px(0.0));
            let b = Button::new("")
                .accessible_name(name.clone())
                .kind(ButtonKind::Ghost)
                .size(ControlSize::Small)
                .style(style);
            let choice = widget(b)
                .key(format!("input-character-choice-{i}"))
                .children(
                    widget(
                        Stack::row(0.0)
                            .gap_step(gap::step::TIGHT)
                            .width(LengthSpec::Fill)
                            .align(AlignSpec::Center),
                    )
                    .children((
                        widget(
                            Text::new(name.clone())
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
                    renaming.set(None);
                    cx.dispatch_program_all(Msg::Hotkey(GlobalAction::Character(i)));
                });
            widget(
                Stack::row(0.0)
                    .gap_step(gap::step::TIGHT)
                    .align(AlignSpec::Center)
                    .width(LengthSpec::Fill),
            )
            .children((
                choice,
                widget(
                    Button::new(ui.now_t("wb-character-rename"))
                        .icon(ti::PENCIL)
                        .icon_size(icon::SM)
                        .kind(ButtonKind::Subtle)
                        .size(ControlSize::Small),
                )
                .key(key("rename"))
                .on(move |_: &Activate| renaming.set(Some(i))),
            ))
            .into_any()
        },
    )
    .visible(move || renaming.get() != Some(i));

    // Keep the editor mounted while the name changes so typing preserves focus.
    let speaker_focused = signal(false);
    let initial_speaker = ui
        .chrome
        .settings
        .with_untracked(|s| s.general.characters[i].name.clone());
    let mut input = kit::text_input(initial_speaker)
        .placeholder(ui.now_t("general-speaker-hint"))
        .size(ControlSize::Small);
    let layout = Arc::make_mut(&mut input.style.layout);
    layout.flex_basis = Some(LengthSpec::Px(0.0));
    layout.flex_grow = Some(1.0);
    layout.min_width = Some(LengthSpec::Px(0.0));
    let field = widget(
        Stack::row(0.0)
            .gap_step(gap::step::TIGHT)
            .width(LengthSpec::Fill),
    )
    .visible(move || renaming.get() == Some(i))
    .children((
        widget(input)
            .key(key("speaker"))
            .on(move |e: &FocusWithinChanged| {
                speaker_focused.set_if_changed(e.focused);
            })
            .bind(move |t: &mut nana_ui::runtime::TextInput| {
                if !speaker_focused.get() {
                    let next = ui.chrome.settings.with(|s| {
                        s.general
                            .characters
                            .get(i)
                            .map(|c| c.name.clone())
                            .unwrap_or_default()
                    });
                    if t.state.value.as_ref() != next.as_str() {
                        t.state.replace_value(next);
                    }
                }
            })
            .on_cx(move |_, e: &TextChanged, cx| {
                cx.dispatch_program_all(Msg::Settings(SettingsMsg::SetCharacterName {
                    index: i,
                    name: e.value.to_string(),
                }));
            }),
        widget(
            Button::new(ui.now_t("wb-character-rename-done"))
                .kind(ButtonKind::Subtle)
                .size(ControlSize::Small),
        )
        .key(key("rename-done"))
        .on(move |_: &Activate| renaming.set(None)),
    ));
    widget(Stack::column(0.0).width(LengthSpec::Fill))
        .children((name_line, field))
        .into_any()
}

/// Overlay card ③: one switch and inline rename action per character.
pub(in crate::ui::input) fn character_card(ui: Ui) -> AnyView {
    let renaming = signal(None);
    let characters_list = dynamic(
        move || ui.chrome.settings.with(|s| s.general.characters.len()),
        move |count| {
            let rows: Vec<_> = (0..*count)
                .map(|i| character_row(ui, i, renaming))
                .collect();
            widget(
                Stack::column(0.0)
                    .gap_step(gap::step::TIGHT)
                    .width(LengthSpec::Fill),
            )
            .children((
                (*count > 1).then(|| Type::Overline.view(ui.now_t("wb-character-switch"))),
                rows,
            ))
            .into_any()
        },
    );

    let footer = widget(
        Stack::row(0.0)
            .gap_step(gap::step::TIGHT)
            .wrap(true)
            .width(LengthSpec::Fill)
            .align(AlignSpec::Center),
    )
    .children((
        kit::spacer(),
        kit::settings_link_button(ui.now_t("settings-roles-profiles"), move |cx| {
            InputPopupPanel::None.show(cx);
            cx.dispatch_program_all(Msg::Window(WindowMsg::SettingsTarget {
                route: SettingsRoute::RolesProfiles,
                advanced: false,
            }));
        })
        .key("input-character-open-settings"),
    ))
    .into_any();

    let body = widget(
        Stack::column(0.0)
            .gap_step(gap::step::CONTROL)
            .width(LengthSpec::Fill),
    )
    .bind(move |_: &mut Stack| {
        if !popup::is_panel_active(ui, InputPopupPanel::Character) {
            renaming.set_if_changed(None);
        }
    })
    .children((characters_list, profiles_section(ui)))
    .into_any();

    overlay_card_shell_with_footer("input-overlay-character", body, Some(footer))
}

pub(in crate::ui::input) fn mode_card(ui: Ui) -> AnyView {
    let tabs = dynamic(
        move || ui.chrome.locale.get(),
        move |_| {
            let tab = |mode, key: &'static str, label: &'static str| {
                segmented_option(ui.now_t(label))
                    .key(key)
                    .selected(move || ui.chrome.settings.with(|s| s.general.input_mode == mode))
                    .on_cx(move |_, _: &SegmentedOptionChosen, cx| {
                        InputPopupPanel::None.show(cx);
                        cx.dispatch_program_all(Msg::Settings(SettingsMsg::SetInputMode(mode)));
                    })
                    .into_any()
            };
            let modes = widget(
                SegmentedControl::new()
                    .label(ui.now_t("wb-mode-title"))
                    .size(ControlSize::Small)
                    .fill(true)
                    .wrap(false),
            )
            .children((
                tab(
                    InputMode::Compose,
                    "input-mode-choice-compose",
                    "mode-compose-short",
                ),
                tab(
                    InputMode::Mirror,
                    "input-mode-choice-mirror",
                    "mode-mirror-short",
                ),
            ));
            // Script works with either mode: a switch of its own beside them.
            let script = kit::switch_row(
                ui.now_t("general-script"),
                "input-mode-script-toggle",
                move || ui.chrome.settings.with(|s| s.general.script),
                |on| Msg::Settings(SettingsMsg::SetScript(on)),
            );
            widget(
                Stack::column(0.0)
                    .gap_step(gap::step::CONTROL)
                    .width(LengthSpec::Fill),
            )
            .children((modes, script))
            .into_any()
        },
    );

    widget(
        Stack::column(0.0)
            .width(LengthSpec::Fill)
            .padding_step(inset::step::TIGHT, inset::step::TIGHT),
    )
    .key("input-overlay-mode")
    .children(tabs)
    .into_any()
}
