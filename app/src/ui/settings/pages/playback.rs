use super::*;

/// The sound pack layered over the skin's sounds, and where packs come from:
/// an imported `.ntpkg` lands in the packages folder like any package.
fn sound_pack(ui: Ui) -> AnyView {
    let packages = crate::paths::Paths::resolve().packages();
    let picker = live_select(
        ui,
        move || {
            let locale = ui.locale.get();
            let packs = ui.sound_packs.get();
            let chosen = ui.settings.with(|s| s.sound.pack.clone());
            let mut options = vec![(String::new(), I18N.t_in(locale, "sound-pack-skin"))];
            options.extend(
                packs
                    .iter()
                    .filter(|p| p.error.is_none())
                    .map(|p| (p.id.clone(), p.name.clone())),
            );
            // A pack this build cannot see stays chosen, and says so.
            if let Some(id) = chosen
                && !options.iter().any(|(v, _)| v == &id)
            {
                options.push((
                    id.clone(),
                    I18N.tr_in(locale, "sound-pack-unavailable", &[("id", id.as_str().into())]),
                ));
            }
            options
        },
        |s| s.sound.pack.clone().unwrap_or_default(),
        |s, v| s.sound.pack = (!v.is_empty()).then(|| v.to_owned()),
    );
    controls(vec![
        picker,
        icon_action(ui, "sound-pack-import", ti::FILE_IMPORT, || {
            Msg::PickFile(FileTarget::ImportPackage)
        }),
        icon_action(ui, "sound-pack-folder", ti::FOLDER_OPEN, move || {
            Msg::OpenFolder(packages.clone())
        }),
    ])
}

pub(super) fn after_key(a: &AfterLine) -> String {
    match a {
        AfterLine::Hold => "hold".into(),
        AfterLine::Fade { .. } => "fade".into(),
        AfterLine::Clear { .. } => "clear".into(),
    }
}

pub(super) fn after_delay(a: &AfterLine) -> f64 {
    match a {
        AfterLine::Fade { delay_ms, .. } | AfterLine::Clear { delay_ms } => {
            f64::from(*delay_ms) / 1000.0
        }
        AfterLine::Hold => 3.0,
    }
}

pub(super) fn playback(ui: Ui) -> AnyView {
    let entrance_opts = select_keys(
        ui,
        &[
            ("skin", "tb-entrance-skin"),
            ("none", "tb-entrance-none"),
            ("fade", "tb-entrance-fade"),
            ("pop", "tb-entrance-pop"),
            ("slide", "tb-entrance-slide"),
        ],
    );
    let holds = move || {
        ui.settings
            .with(|s| matches!(s.playback.after, AfterLine::Hold))
    };
    crate::ui::kit::sections((
        // Pace and pauses only mean something while lines are typed out.
        section_with(
            ui,
            "",
            vec![
                (toggle_row!(ui, "playback-typing", playback.typing), None),
                when_on(
                    ui,
                    |s| s.playback.typing,
                    vec![
                        row(
                            ui,
                            "playback-speed",
                            None,
                            slider(
                                ui,
                                (0.25, 3.0, 0.05),
                                "×",
                                |s| f64::from(1.0 / s.playback.speed_scale.max(0.01)),
                                |s, v| s.playback.speed_scale = (1.0 / v.max(0.01)) as f32,
                            ),
                        ),
                        toggle_row!(ui, "playback-punct", playback.punctuation_pauses),
                    ],
                ),
                (
                    row(
                        ui,
                        "playback-entrance",
                        None,
                        select(
                            ui,
                            entrance_opts,
                            |s| {
                                s.playback
                                    .entrance
                                    .map(|e| e.key().to_owned())
                                    .unwrap_or_else(|| "skin".into())
                            },
                            |s, v| s.playback.entrance = EntranceKind::from_key(v),
                        ),
                    ),
                    None,
                ),
            ],
        ),
        section_with(
                ui,
                "playback-flow",
                vec![
                    (
                        row(
                            ui,
                            "playback-after",
                            None,
                            segmented(
                                ui,
                                select_keys(
                                    ui,
                                    &[
                                        ("hold", "playback-after-hold"),
                                        ("fade", "playback-after-fade"),
                                        ("clear", "playback-after-clear"),
                                    ],
                                ),
                                |s| after_key(&s.playback.after),
                                |s, v| {
                                    let delay = (after_delay(&s.playback.after) * 1000.0) as u32;
                                    s.playback.after = match v {
                                        "fade" => AfterLine::Fade {
                                            delay_ms: delay,
                                            per_unit_ms: 40,
                                        },
                                        "clear" => AfterLine::Clear { delay_ms: delay },
                                        _ => AfterLine::Hold,
                                    }
                                },
                            ),
                        ),
                        None,
                    ),
                    shown_if(
                        row(
                            ui,
                            "playback-after-delay",
                            None,
                            slider(
                                ui,
                                (0.5, 30.0, 0.5),
                                "s",
                                |s| after_delay(&s.playback.after),
                                |s, v| {
                                    let ms = (v * 1000.0) as u32;
                                    match &mut s.playback.after {
                                        AfterLine::Fade { delay_ms, .. }
                                        | AfterLine::Clear { delay_ms } => *delay_ms = ms,
                                        AfterLine::Hold => {}
                                    }
                                },
                            ),
                        ),
                        move || !holds(),
                    ),
                    (
                        row(
                            ui,
                            "playback-auto",
                            Some("playback-auto-hint"),
                            slider(
                                ui,
                                (0.0, 10.0, 0.5),
                                "s",
                                |s| {
                                    s.playback
                                        .auto_advance_ms
                                        .map(|v| f64::from(v) / 1000.0)
                                        .unwrap_or(0.0)
                                },
                                |s, v| {
                                    s.playback.auto_advance_ms =
                                        (v > 0.0).then_some((v * 1000.0) as u32)
                                },
                            ),
                        ),
                        None,
                    ),
                    (
                        row(
                            ui,
                            "playback-queue",
                            None,
                            segmented(
                                ui,
                                select_keys(
                                    ui,
                                    &[
                                        ("replace", "playback-queue-replace-short"),
                                        ("finish", "playback-queue-finish-short"),
                                        ("queue", "playback-queue-queue-short"),
                                    ],
                                ),
                                |s| match s.playback.queue {
                                    QueuePolicy::Replace => "replace".into(),
                                    QueuePolicy::FinishThenNext => "finish".into(),
                                    QueuePolicy::Queue => "queue".into(),
                                },
                                |s, v| {
                                    s.playback.queue = match v {
                                        "finish" => QueuePolicy::FinishThenNext,
                                        "queue" => QueuePolicy::Queue,
                                        _ => QueuePolicy::Replace,
                                    }
                                },
                            ),
                        ),
                        None,
                    ),
                    (
                        row(
                            ui,
                            "playback-reduced",
                            None,
                            switch(
                                ui,
                                |s| s.playback.reduced_motion,
                                |s, v| s.playback.reduced_motion = v,
                            ),
                        ),
                        None,
                    ),
                ],
            ),
    ))
}

pub(super) fn sound(ui: Ui) -> AnyView {
    // The sounds every line makes first; then typing and keystroke
    // sounds, whose own settings fold away with their switches.
    section_tools(
        ui,
        "playback-audio",
        vec![tool(ui, ti::REFRESH, "audio-refresh", || Msg::RefreshAudio)],
        vec![
                    shown_if(
                        block(
                            widget(
                                Text::new("")
                                    .style(Type::Caption.style())
                                    .color(SemanticColorRole::Muted)
                                    .width(LengthSpec::Fill),
                            )
                            .bind(move |t: &mut Text| {
                                let label = ui.audio_status.with(|a| a.label.clone());
                                if t.value != label {
                                    t.value = label;
                                }
                            }),
                        ),
                        move || !ui.audio_status.get().label.is_empty(),
                    ),
                    (
                        row(
                            ui,
                            "playback-volume",
                            None,
                            percent(
                                ui,
                                |s| f64::from(s.sound.master),
                                |s, v| s.sound.master = v as f32,
                            ),
                        ),
                        None,
                    ),
                    (
                        row(
                            ui,
                            "playback-device",
                            None,
                            live_select(
                                ui,
                                move || {
                                    let chosen = ui.settings.with(|s| s.sound.device.clone());
                                    let mut devices = vec![(
                                        "default".to_owned(),
                                        ui.now_t("playback-device-default"),
                                    )];
                                    let available = ui.audio_status.get().devices.clone();
                                    devices.extend(
                                        available.iter().map(|d| (d.clone(), d.clone())),
                                    );
                                    if let Some(saved) = chosen
                                        && !saved.is_empty()
                                        && !available.iter().any(|d| d == &saved)
                                    {
                                        devices.push((saved.clone(), saved));
                                    }
                                    devices
                                },
                                |s| s.sound.device.clone().unwrap_or_else(|| "default".into()),
                                |s, v| s.sound.device = (v != "default").then(|| v.to_owned()),
                            ),
                        ),
                        None,
                    ),
                    (
                        row_tip(ui, "sound-pack", "sound-pack-hint", sound_pack(ui)),
                        None,
                    ),
                    (
                        row(
                            ui,
                            "playback-volume-effects",
                            None,
                            percent(
                                ui,
                                |s| f64::from(s.sound.effects_volume),
                                |s, v| s.sound.effects_volume = v as f32,
                            ),
                        ),
                        None,
                    ),
                    (toggle_row!(ui, "playback-sound", sound.typing), None),
                    when_on(
                        ui,
                        |s| s.sound.typing,
                        vec![row(
                            ui,
                            "playback-volume-typing",
                            None,
                            percent(
                                ui,
                                |s| f64::from(s.sound.typing_volume),
                                |s, v| s.sound.typing_volume = v as f32,
                            ),
                        )],
                    ),
                    (
                        row_tip(
                            ui,
                            "playback-keystroke",
                            "playback-keystroke-hint",
                            switch(ui, |s| s.sound.keystroke, |s, v| s.sound.keystroke = v),
                        ),
                        None,
                    ),
                    when_on(
                        ui,
                        |s| s.sound.keystroke,
                        vec![row(
                            ui,
                            "playback-volume-keystroke",
                            None,
                            percent(
                                ui,
                                |s| f64::from(s.sound.keystroke_volume),
                                |s, v| s.sound.keystroke_volume = v as f32,
                            ),
                        )],
                    ),
                    when_on(
                        ui,
                        |s| s.sound.typing || s.sound.keystroke,
                        vec![row_tip(
                            ui,
                            "playback-sound-prevent-overlap",
                            "playback-sound-prevent-overlap-hint",
                            switch(
                                ui,
                                |s| s.sound.prevent_overlap,
                                |s, v| s.sound.prevent_overlap = v,
                            ),
                        )],
                    ),
                ],
    )
}
