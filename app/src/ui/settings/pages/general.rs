use super::*;

pub(super) fn general(ui: Ui) -> AnyView {
    settings_body(ui)
}

/// A small icon button that sends `msg`.
fn icon_action_when(
    ui: Ui,
    glyph: nana_ui::runtime::Icon,
    key: &str,
    enabled: bool,
    msg: impl Fn() -> Msg + Send + 'static,
) -> AnyView {
    crate::ui::kit::icon_action(glyph, ui.now_t(key), enabled, msg)
}

/// Character `i`'s avatar as the chat shows it: the picked picture over the
/// name's initial, on its name colour (or the accent). Picking, clearing,
/// renaming or recolouring redraws it.
fn avatar_preview(ui: Ui, i: usize) -> AnyView {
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
            crate::ui::danmaku::asset_avatar(ui.stage, avatar, &name, AVATAR_PREVIEW, accent)
        },
    )
    .into_any()
}

/// The avatar preview, which is also the button that picks a new one.
const AVATAR_PREVIEW: f32 = 32.0;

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
        l.width = Some(LengthSpec::Px(AVATAR_PREVIEW));
        l.height = Some(LengthSpec::Px(AVATAR_PREVIEW));
        l.padding_left = Some(LengthSpec::Px(0.0));
        l.padding_right = Some(LengthSpec::Px(0.0));
        l.padding_top = Some(LengthSpec::Px(0.0));
        l.padding_bottom = Some(LengthSpec::Px(0.0));
        l.paint_colors.background = Some(nana_ui_core::PaintColor::srgb([0.0, 0.0, 0.0, 0.45]));
        l.paint_colors.color = Some(nana_ui_core::PaintColor::srgb([1.0; 4]));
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
            .width(LengthSpec::Px(AVATAR_PREVIEW))
            .height(LengthSpec::Px(AVATAR_PREVIEW))
            .with_layout(|l| {
                l.position = nana_ui_core::PositionSpec::Relative;
                l.flex_shrink = Some(0.0);
            }),
    )
    .children((avatar_preview(ui, i), button))
    .into_any()
}

/// Character `i` of `n` on one line: its avatar (press to pick; clear), name, name
/// colour (reset); then which one is in use, order and remove.
fn character_row(ui: Ui, i: usize, n: usize, active: bool) -> Row {
    let c = ui
        .chrome
        .settings
        .with_untracked(|s| s.general.characters[i].clone());
    let has = move |f: fn(&nanatype_settings::Character) -> bool| {
        move || {
            ui.chrome
                .settings
                .with(|s| s.general.characters.get(i).is_some_and(f))
        }
    };
    let start = c.color.unwrap_or(Rgba8::WHITE);
    // The one in use is the selected mark; any other switches to itself.
    let in_use = active_circle_button(
        ui,
        active,
        "general-character-active",
        "general-character-use",
        move || Msg::Settings(SettingsMsg::SelectCharacter(i)),
    );
    // One line; a narrow window moves in-use, order and remove under it.
    let line = widget(
        Stack::row(0.0)
            .gap_step(gap::step::CONTROL)
            .align(AlignSpec::Center)
            .wrap(true)
            .width(LengthSpec::Fill),
    )
    .children((
        avatar_picker(ui, i),
        widget(Stack::row(0.0))
            .visible(has(|c| c.avatar.is_some()))
            .children(icon_action(ui, "general-avatar-clear", ti::X, move || {
                Msg::Settings(SettingsMsg::ClearCharacterAvatar(i))
            })),
        // The name gives way first when the page is narrow, so the tools
        // stay on the card.
        widget(
            Stack::row(0.0)
                .width(LengthSpec::Px(field::SM))
                .shrink(1.0)
                .with_layout(|l| l.min_width = Some(LengthSpec::Px(field::XS))),
        )
        .children(
            widget(
                crate::ui::kit::text_input(c.name.clone())
                    .label(ui.now_t("general-speaker"))
                    .size(ControlSize::Small)
                    .placeholder(
                        ui.tr("general-character-unnamed", &[("n", (i as u64 + 1).into())]),
                    ),
            )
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
                let name = e.value.to_string();
                cx.dispatch_program_all(Msg::Settings(SettingsMsg::SetCharacterName {
                    index: i,
                    name,
                }))
            }),
        ),
        widget(
            Stack::row(0.0)
                .gap_step(gap::step::TIGHT)
                .align(AlignSpec::Center),
        )
        .children((
            widget(
                Stack::row(0.0)
                    .width(LengthSpec::Px(field::XS))
                    .with_layout(|l| l.flex_shrink = Some(0.0)),
            )
            .children(
                crate::ui::kit::color_field(
                    start,
                    Some(ui.now_t("general-character-color")),
                    move || {
                        ui.chrome
                            .settings
                            .with(|s| s.general.characters.get(i).and_then(|c| c.color))
                            .unwrap_or(Rgba8::WHITE)
                    },
                )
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
                .children(icon_action_when(
                    ui,
                    ti::RESTORE,
                    "general-character-color-reset",
                    true,
                    move || {
                        Msg::Settings(SettingsMsg::SetCharacterColor {
                            index: i,
                            color: None,
                        })
                    },
                )),
        )),
        own_look_switch(ui, i, c.own),
        crate::ui::kit::spacer(),
        widget(
            Stack::row(0.0)
                .gap_step(gap::step::TIGHT)
                .align(AlignSpec::Center)
                .with_layout(|l| l.flex_shrink = Some(0.0)),
        )
        .children((
            in_use,
            icon_action_when(
                ui,
                ti::COPY,
                "general-character-duplicate",
                n < nanatype_settings::MAX_CHARACTERS,
                move || Msg::Settings(SettingsMsg::DuplicateCharacter(i)),
            ),
            icon_action_when(ui, ti::ARROW_UP, "general-character-up", i > 0, move || {
                Msg::Settings(SettingsMsg::MoveCharacter {
                    index: i,
                    delta: -1,
                })
            }),
            icon_action_when(
                ui,
                ti::ARROW_DOWN,
                "general-character-down",
                i + 1 < n,
                move || Msg::Settings(SettingsMsg::MoveCharacter { index: i, delta: 1 }),
            ),
            // The last character cannot go.
            (n > 1).then(|| {
                confirm_icon(
                    *ui,
                    ti::TRASH,
                    ui.now_t("assets-remove"),
                    ui.now_t("general-character-remove-confirm"),
                    ui.now_t("assets-remove"),
                    move || Msg::Settings(SettingsMsg::RemoveCharacter(i)),
                )
            }),
        )),
    ));
    block(line)
}

/// Whether switching to character `i` brings its own look (skin and
/// Appearance & Playback settings). The last character with one keeps it.
fn own_look_switch(ui: Ui, i: usize, own: bool) -> AnyView {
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

/// The characters lines can be said by. Adding, removing, reordering or
/// switching rebuilds the list; typing a name does not.
fn characters(ui: Ui) -> Row {
    Row::inset(dynamic(
        move || {
            ui.chrome
                .settings
                .with(|s| (s.general.characters.len(), s.general.character))
        },
        move |(n, active)| {
            let rows: Vec<Row> = (0..*n)
                .map(|i| character_row(ui, i, *n, i == *active))
                .collect();
            Row::inset(widget(Stack::column(0.0)).children(crate::ui::kit::rows(rows)))
        },
    ))
}

/// The characters' group: what an empty name does and Add on its title.
fn characters_section(ui: Ui) -> AnyView {
    let room = move || {
        ui.chrome
            .settings
            .with(|s| s.general.characters.len() < nanatype_settings::MAX_CHARACTERS)
    };
    anchor(
        "general-characters",
        section_tools(
            ui,
            "general-characters",
            vec![
                info_tip(ui, "general-speaker-hint"),
                widget(Stack::row(0.0))
                    .visible(room)
                    .children(tool(ui, ti::PLUS, "general-character-add", || {
                        Msg::Settings(SettingsMsg::AddCharacter)
                    }))
                    .into_any(),
            ],
            vec![(characters(ui), None)],
        ),
    )
}

/// High contrast and the UI scale of the app's own windows. Reduced motion
/// lives with the other motion settings, under Playback. "Follow system"
/// shows only where the system has a text size (Windows).
fn accessibility(ui: Ui) -> AnyView {
    let (lo, hi, step) = nanatype_settings::UI_SCALE;
    let has_system = move || ui.settings_ui.system_text_scale.get().is_some();
    let follows = move || {
        has_system()
            && ui
                .chrome
                .settings
                .with(|s| s.accessibility.ui_scale_follows_system)
    };
    anchor(
        "general-accessibility",
        section_with(
            ui,
            "general-accessibility",
            vec![
                (
                    row(
                        ui,
                        "general-contrast",
                        Some("general-contrast-hint"),
                        select(
                            ui,
                            select_keys(
                                ui,
                                &[
                                    ("system", "general-appearance-system"),
                                    ("off", "general-contrast-off"),
                                    ("on", "general-contrast-on"),
                                ],
                            ),
                            |s| match s.accessibility.contrast {
                                ContrastMode::System => "system".into(),
                                ContrastMode::Off => "off".into(),
                                ContrastMode::On => "on".into(),
                            },
                            |v| {
                                SettingsMsg::SetContrastMode(match v {
                                    "off" => ContrastMode::Off,
                                    "on" => ContrastMode::On,
                                    _ => ContrastMode::System,
                                })
                            },
                        ),
                    ),
                    None,
                ),
                shown_if(
                    toggle_row!(
                        ui,
                        "general-ui-scale-system",
                        accessibility.ui_scale_follows_system,
                        SettingsMsg::SetUiScaleFollowsSystem
                    ),
                    has_system,
                ),
                shown_if(
                    row(
                        ui,
                        "general-ui-scale",
                        Some("general-ui-scale-hint"),
                        select(
                            ui,
                            (lo..=hi)
                                .step_by(step as usize)
                                .map(|p| (p.to_string(), format!("{p}%")))
                                .collect(),
                            |s| s.accessibility.ui_scale.to_string(),
                            |v| SettingsMsg::SetUiScale(v.parse().unwrap_or(100)),
                        ),
                    ),
                    move || !follows(),
                ),
            ],
        ),
    )
}

fn settings_body(ui: Ui) -> AnyView {
    use nanatype_settings::CloseAction;
    let close_options = select_keys(
        ui,
        &[
            ("ask", crate::ui::close_action_label_key(CloseAction::Ask)),
            (
                "tray",
                crate::ui::close_action_label_key(CloseAction::MinimizeToTray),
            ),
            ("quit", crate::ui::close_action_label_key(CloseAction::Quit)),
        ],
    );
    crate::ui::kit::sections((
        section(
            ui,
            "",
            vec![
                anchor_row(
                    "general-language",
                    row(ui, "general-language", None, language_select(ui)),
                ),
                anchor_row(
                    "general-appearance",
                    row(
                        ui,
                        "general-appearance",
                        None,
                        select(
                            ui,
                            select_keys(
                                ui,
                                &[
                                    ("system", "general-appearance-system"),
                                    ("light", "general-appearance-light"),
                                    ("dark", "general-appearance-dark"),
                                ],
                            ),
                            |s| match s.accessibility.chrome {
                                ChromeMode::System => "system".into(),
                                ChromeMode::Light => "light".into(),
                                ChromeMode::Dark => "dark".into(),
                            },
                            |v| {
                                SettingsMsg::SetChromeMode(match v {
                                    "light" => ChromeMode::Light,
                                    "dark" => ChromeMode::Dark,
                                    _ => ChromeMode::System,
                                })
                            },
                        ),
                    ),
                ),
                anchor_row(
                    "general-accent",
                    row(
                        ui,
                        "general-accent",
                        None,
                        segmented(
                            ui,
                            select_keys(
                                ui,
                                &[
                                    ("blue", "general-accent-blue"),
                                    ("pink", "general-accent-pink"),
                                ],
                            ),
                            |s| match s.accessibility.accent {
                                nanatype_settings::ChromeAccent::Blue => "blue".into(),
                                nanatype_settings::ChromeAccent::Pink => "pink".into(),
                            },
                            |v| {
                                SettingsMsg::SetChromeAccent(match v {
                                    "pink" => nanatype_settings::ChromeAccent::Pink,
                                    _ => nanatype_settings::ChromeAccent::Blue,
                                })
                            },
                        ),
                    ),
                ),
                anchor_row(
                    "close-action",
                    row(
                        ui,
                        "wb-close-action",
                        None,
                        select(
                            ui,
                            close_options,
                            |s| match s.general.close_action {
                                CloseAction::Ask => "ask".into(),
                                CloseAction::MinimizeToTray => "tray".into(),
                                CloseAction::Quit => "quit".into(),
                            },
                            |v| {
                                SettingsMsg::SetCloseAction(match v {
                                    "tray" => CloseAction::MinimizeToTray,
                                    "quit" => CloseAction::Quit,
                                    _ => CloseAction::Ask,
                                })
                            },
                        ),
                    ),
                ),
            ],
        ),
        accessibility(ui),
        collapsible_advanced(
            ui,
            "settings-advanced-title",
            crate::ui::kit::sections((
                anchor(
                    "general-network",
                    section_with(ui, "general-network", network(ui)),
                ),
                crate::UPDATES.then(|| {
                    anchor(
                        "general-updates",
                        section_with(ui, "general-updates", updates(ui)),
                    )
                }),
            )),
        ),
    ))
}

/// Profiles, and carrying the settings to another machine.
pub(super) fn characters_page(ui: Ui) -> AnyView {
    crate::ui::kit::sections((
        characters_section(ui),
        anchor(
            "general-backup",
            section_with(ui, "general-backup", super::backup::backup(ui)),
        ),
    ))
}

/// How the input window is there and how it sends, and the quick bar.
pub(super) fn input_page(ui: Ui) -> AnyView {
    section(
        ui,
        "",
        vec![
            anchor_row(
                "general-presence",
                row(
                    ui,
                    "general-presence",
                    None,
                    segmented(
                        ui,
                        select_keys(
                            ui,
                            &[
                                ("resident", "general-presence-resident"),
                                ("summon", "general-presence-summon"),
                            ],
                        ),
                        |s| match s.general.input_presence {
                            InputPresence::Resident => "resident".into(),
                            InputPresence::Summon => "summon".into(),
                        },
                        |v| {
                            SettingsMsg::SetInputPresence(if v == "summon" {
                                InputPresence::Summon
                            } else {
                                InputPresence::Resident
                            })
                        },
                    ),
                ),
            ),
            anchor_row(
                "general-mode",
                row(
                    ui,
                    "general-mode",
                    None,
                    segmented(
                        ui,
                        select_keys(
                            ui,
                            &[("compose", "mode-compose"), ("mirror", "mode-mirror")],
                        ),
                        |s| match s.general.input_mode {
                            InputMode::Compose => "compose".into(),
                            InputMode::Mirror => "mirror".into(),
                        },
                        |v| {
                            SettingsMsg::SetInputMode(match v {
                                "mirror" => InputMode::Mirror,
                                _ => InputMode::Compose,
                            })
                        },
                    ),
                ),
            ),
            anchor_row(
                "general-script",
                row(
                    ui,
                    "general-script",
                    Some("mode-script-hint"),
                    switch(ui, |s| s.general.script, SettingsMsg::SetScript),
                ),
            ),
            anchor_row(
                "general-input-opacity",
                row(
                    ui,
                    "general-input-opacity",
                    Some("general-input-opacity-hint"),
                    percent_range(
                        ui,
                        f64::from(nanatype_settings::INPUT_OPACITY.0) * 100.0,
                        f64::from(nanatype_settings::INPUT_OPACITY.1) * 100.0,
                        |s| f64::from(s.general.input_opacity),
                        SettingsMsg::SetInputOpacity,
                    ),
                ),
            ),
            anchor_row(
                "general-input-edge-snap",
                row(
                    ui,
                    "general-input-edge-snap",
                    Some("general-input-edge-snap-hint"),
                    switch(
                        ui,
                        |s| s.general.input_edge_snap,
                        SettingsMsg::SetInputEdgeSnap,
                    ),
                ),
            ),
            anchor_row(
                "general-quick-opacity",
                row(
                    ui,
                    "general-quick-opacity",
                    Some("general-quick-opacity-hint"),
                    percent_range(
                        ui,
                        f64::from(nanatype_settings::INPUT_OPACITY.0) * 100.0,
                        f64::from(nanatype_settings::INPUT_OPACITY.1) * 100.0,
                        |s| f64::from(s.general.quick_opacity),
                        SettingsMsg::SetQuickOpacity,
                    ),
                ),
            ),
        ],
    )
}

pub(super) fn mirror_stagger_row(ui: Ui) -> Row {
    anchor_row(
        "playback-stagger",
        row(
            ui,
            "playback-stagger",
            None,
            slider(
                ui,
                (0.0, 120.0, 5.0),
                "ms",
                |s| f64::from(s.playback.mirror_stagger_ms),
                |v| SettingsMsg::SetPlaybackMirrorStaggerMs(v as u32),
            ),
        ),
    )
}

/// The one proxy every download goes through: updates, speech models,
/// Telegram stickers, sticker packs and the Spout plugin.
fn network(ui: Ui) -> Vec<(Row, Shown)> {
    vec![(
        anchor_row(
            "general-proxy",
            row_tip(
                ui,
                "general-proxy",
                "general-proxy-hint",
                code_text(
                    ui,
                    ui.now_t("general-proxy-placeholder"),
                    field::LG,
                    |s| s.general.proxy.clone(),
                    SettingsMsg::SetProxy,
                ),
            ),
        ),
        None,
    )]
}

/// Automatic checks.
fn updates(ui: Ui) -> Vec<(Row, Shown)> {
    vec![(
        toggle_row!(
            ui,
            "general-check-updates",
            general.check_updates,
            SettingsMsg::SetCheckUpdates
        ),
        None,
    )]
}
