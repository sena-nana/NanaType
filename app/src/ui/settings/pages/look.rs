//! Appearance & Playback edits the look in use: the active character's, or
//! the one it borrows (`nanatype_settings::CharacterSetup`). The tab bar
//! names whose it is and switches characters; a note says when the edits
//! reach another character's look.
use super::*;

/// The sub-tabs, and on their right the character whose look is edited.
pub(super) fn look_bar(ui: Ui) -> AnyView {
    widget(
        Stack::row(0.0)
            .gap_step(gap::step::CONTROL)
            .align(AlignSpec::Center)
            .wrap(true)
            .width(LengthSpec::Fill),
    )
    .children((
        subtabs_bar(ui, Page::LookPlayback),
        crate::ui::kit::spacer(),
        character_menu(ui),
    ))
    .into_any()
}

/// The characters, the one in use checked, then new, copy and manage.
fn character_menu(ui: Ui) -> AnyView {
    dynamic(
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
            let active = *active;
            let n = names.len();
            let open = signal(false);
            let mut items: Vec<AnyView> = names
                .iter()
                .enumerate()
                .map(|(i, name)| {
                    widget(ActionMenuItem::new(name.clone()).radio(i == active))
                        .key(format!("look-character-{i}"))
                        .on_cx(move |_, _: &Activate, cx| {
                            open.set(false);
                            cx.dispatch_program_all(Msg::Settings(SettingsMsg::SelectCharacter(i)));
                        })
                        .into_any()
                })
                .collect();
            items.push(nana_ui::runtime::view::divider().into_any());
            let room = n < nanatype_settings::MAX_CHARACTERS;
            items.push(
                widget(
                    ActionMenuItem::new(ui.now_t("look-character-new"))
                        .leading(ti::PLUS)
                        .disabled(!room),
                )
                .key("look-character-new")
                .on_cx(move |_, _: &Activate, cx| {
                    open.set(false);
                    cx.dispatch_program_all(Msg::Settings(SettingsMsg::AddCharacter));
                    cx.dispatch_program_all(Msg::Settings(SettingsMsg::SelectCharacter(n)));
                })
                .into_any(),
            );
            items.push(
                widget(
                    ActionMenuItem::new(ui.now_t("look-character-copy"))
                        .leading(ti::COPY)
                        .disabled(!room),
                )
                .key("look-character-copy")
                .on_cx(move |_, _: &Activate, cx| {
                    open.set(false);
                    cx.dispatch_program_all(Msg::Settings(SettingsMsg::DuplicateCharacter(active)));
                })
                .into_any(),
            );
            items.push(
                widget(ActionMenuItem::new(ui.now_t("look-character-manage")).leading(ti::USERS))
                    .key("look-character-manage")
                    .on_cx(move |_, _: &Activate, cx| {
                        open.set(false);
                        cx.dispatch_program_all(Msg::Window(WindowMsg::SettingsTarget {
                            route: SettingsRoute::Characters,
                            advanced: false,
                        }));
                    })
                    .into_any(),
            );
            let current = names.get(active).cloned().unwrap_or_default();
            let mut menu = ActionMenu::new().accessible_name(
                ui.tr("look-character-menu", &[("name", current.as_str().into())]),
            );
            menu.popover = menu
                .popover
                .trigger_picker(Some(ti::USER), current, ButtonKind::Ghost);
            menu.popover.alignment = nana_ui::runtime::PopoverAlignment::End;
            widget(menu)
                .key("look-character-menu")
                .bind(move |m: &mut ActionMenu| m.popover.open = open.get())
                .on(move |e: &PopoverToggled| open.set(e.open))
                .on(move |_: &PopoverClosed| open.set(false))
                .children(items)
                .into_any()
        },
    )
    .into_any()
}

/// Whose look the edits below reach, when it is not the active character's
/// own, with a way to give it one.
pub(super) fn look_notice(ui: Ui) -> AnyView {
    dynamic(
        move || {
            let locale = ui.chrome.locale.get();
            ui.chrome.settings.with(|s| {
                let g = &s.general;
                let active = g.character;
                let borrows = g.characters.get(active).is_some_and(|c| !c.own);
                let owner = g.look_owner().and_then(|o| {
                    g.characters
                        .get(o)
                        .map(|c| crate::ui::character_name(ui, o, c))
                });
                let name = g
                    .characters
                    .get(active)
                    .map(|c| crate::ui::character_name(ui, active, c))
                    .unwrap_or_default();
                (locale, borrows.then_some((active, name, owner)))
            })
        },
        move |(_, borrowed)| {
            let Some((active, name, owner)) = borrowed.clone() else {
                return widget(Stack::row(0.0)).into_any();
            };
            let text = match owner {
                Some(owner) => ui.tr(
                    "look-borrowed",
                    &[("name", name.into()), ("owner", owner.into())],
                ),
                None => ui.tr("look-borrowed-nobody", &[("name", name.into())]),
            };
            widget(
                Stack::row(0.0)
                    .gap_step(gap::step::CONTROL)
                    .align(AlignSpec::Center)
                    .wrap(true)
                    .width(LengthSpec::Fill),
            )
            .children((
                widget(Stack::row(0.0).shrink(1.0).grow(1.0))
                    .children(crate::ui::kit::callout(crate::ui::kit::Tone::Accent, text)),
                widget(
                    Button::new(ui.now_t("look-make-own"))
                        .icon(ti::PALETTE)
                        .size(ControlSize::Small),
                )
                .key("look-make-own")
                .on_cx(move |_, _: &Activate, cx| {
                    cx.dispatch_program_all(Msg::Settings(SettingsMsg::SetCharacterOwn {
                        index: active,
                        own: true,
                    }));
                }),
            ))
            .into_any()
        },
    )
    .into_any()
}
