use super::*;

pub(super) fn general(ui: Ui) -> AnyView {
    settings_body(ui)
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
        input_window_settings(ui),
        accessibility(ui),
        anchor(
            "general-backup",
            section_with(ui, "general-backup", super::backup::backup(ui)),
        ),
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

/// The input window is not a skin component, so its two headline switches
/// live in General.
fn input_window_settings(ui: Ui) -> AnyView {
    let visible = widget(crate::ui::kit::compact_switch(
        ui.input.shown.get_untracked(),
    ))
    .bind(move |s: &mut Switch| s.checked = ui.input.shown.get())
    .on_cx(|_, e: &ToggleChanged, cx| {
        let msg = if e.checked {
            Msg::Window(WindowMsg::Show(crate::windows::AppWindow::Input))
        } else {
            Msg::Window(WindowMsg::HideInput)
        };
        cx.dispatch_program_all(msg);
    })
    .into_any();
    let on_top = widget(crate::ui::kit::compact_switch(
        ui.chrome.settings.with_untracked(|s| s.input.always_on_top),
    ))
    .bind(move |s: &mut Switch| {
        s.checked = ui.chrome.settings.with(|x| x.input.always_on_top);
    })
    .on_cx(move |_, e: &ToggleChanged, cx| {
        cx.dispatch_program_all(Msg::Settings(SettingsMsg::SetInputAlwaysOnTop(e.checked)));
    })
    .into_any();
    anchor(
        "general-input-window",
        section(
            ui,
            "windows-input",
            vec![
                row(ui, "windows-visible", None, visible),
                row(ui, "windows-on-top", None, on_top),
            ],
        ),
    )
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
