//! Every settings row leaves its copy room to read and stays in its card.
//! A control slot that takes the row (a switching block's full-width
//! column, a confirmation's question on one line) or a wide control beside
//! a long hint squeezed the label and hint into a column a character or two
//! wide; a header sized to its content ran past the card's edge.
mod common;
use nanatype::i18n::Locale;
use nanatype::ui::{Ui, settings};
use nanatype_settings::Settings;
use std::sync::Arc;

/// Narrower than this, a text of a few characters reads as a column.
const MIN_TEXT_W: f32 = 120.0;

fn check_pages(routes: &[settings::SettingsRoute], configure: impl Fn(&mut Settings)) {
    let mut bad = Vec::new();
    for locale in Locale::ALL {
        // The window's narrowest, and a roomier one.
        for width in [720u32, 920] {
            for &route in routes {
                for advanced in [false, true] {
                    let mut s = Settings::default();
                    s.general.onboarding_done = true;
                    configure(&mut s);
                    let ui = Ui::new(Arc::new(s), common::skin("nanatype.halo"), locale);
                    ui.settings_ui.route.set(route);
                    ui.settings_ui.advanced_open.set(advanced);
                    let mut session = common::session().themed(false).locale(locale).mount(
                        width,
                        3000,
                        move || settings::settings_window(ui),
                    );
                    for _ in 0..4 {
                        session.flush().unwrap();
                    }
                    let nodes = session.accessibility_dump();
                    let shown = nodes
                        .iter()
                        .filter(|n| n.bounds.width > 0.0 && n.bounds.height > 0.0);
                    // The cards' outer right edge (`settings-page-column`).
                    let col = nodes.iter().find(|n| {
                        n.agent_path
                            .as_deref()
                            .is_some_and(|p| p.rsplit('/').next() == Some("settings-page-column"))
                    });
                    let right = col.map_or(0.0f32, |n| n.bounds.x + n.bounds.width);
                    assert!(
                        right > 0.0,
                        "{locale:?} {width} {route:?} [adv={advanced}]: missing settings-page-column"
                    );
                    let col_prefix = col
                        .and_then(|n| n.agent_path.as_deref())
                        .map(|p| format!("{p}/"));
                    let mut col_controls = Vec::new();
                    for n in shown {
                        let b = &n.bounds;
                        let chars = n.label.as_deref().map_or(0, |l| l.chars().count());
                        if n.role == "text" && chars >= 3 && b.height > 40.0 && b.width < MIN_TEXT_W
                        {
                            bad.push(format!(
                                "{locale:?} {width} {route:?} [adv={advanced}]: {:?} squeezed to {}px",
                                n.label, b.width
                            ));
                        }
                        let in_col = col_prefix.as_deref().is_some_and(|prefix| {
                            n.agent_path
                                .as_deref()
                                .is_some_and(|p| p.starts_with(prefix))
                        });
                        if n.role != "generic" && in_col && b.x + b.width > right + 0.5 {
                            bad.push(format!(
                                "{locale:?} {width} {route:?} [adv={advanced}]: {} {:?} ends at {}, past the card at {right}",
                                n.role,
                                n.label,
                                b.x + b.width
                            ));
                        }
                        if in_col
                            && matches!(
                                n.role.as_str(),
                                "button" | "text-input" | "combo-box" | "switch"
                            )
                        {
                            col_controls.push(n);
                        }
                    }

                    for (i, a) in col_controls.iter().enumerate() {
                        for b in &col_controls[i + 1..] {
                            let same_branch = a
                                .agent_path
                                .as_deref()
                                .zip(b.agent_path.as_deref())
                                .is_some_and(|(pa, pb)| {
                                    (pa.starts_with(pb)
                                        && pa.as_bytes().get(pb.len()) == Some(&b'/'))
                                        || (pb.starts_with(pa)
                                            && pb.as_bytes().get(pa.len()) == Some(&b'/'))
                                });
                            if same_branch {
                                continue;
                            }
                            let ox = (a.bounds.x + a.bounds.width).min(b.bounds.x + b.bounds.width)
                                - a.bounds.x.max(b.bounds.x);
                            let oy = (a.bounds.y + a.bounds.height)
                                .min(b.bounds.y + b.bounds.height)
                                - a.bounds.y.max(b.bounds.y);
                            if ox > 1.0 && oy > 1.0 {
                                bad.push(format!(
                                    "{locale:?} {width} {route:?} [adv={advanced}]: overlapping controls {:?} ({:?}) and {:?} ({:?})",
                                    a.label, a.bounds, b.label, b.bounds
                                ));
                            }
                        }
                    }
                }
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn settings_rows_leave_their_copy_room() {
    check_pages(settings::SettingsRoute::ALL, |_| {});
}

#[test]
fn separate_danmaku_settings_rows_leave_their_copy_room() {
    check_pages(
        &[
            settings::SettingsRoute::DanmakuHistory(settings::DanmakuHistoryTab::History),
            settings::SettingsRoute::LookPlayback(settings::LookPlaybackTab::Components),
            settings::SettingsRoute::Stream(settings::StreamTab::Output),
        ],
        |s| {
            s.history.chat.separate = true;
            s.output.danmaku.enabled = true;
        },
    );
}

#[test]
fn about_logs_card_places_hint_above_wide_button() {
    for locale in Locale::ALL {
        let ui = Ui::new(
            Arc::new(Settings::default()),
            common::skin("nanatype.halo"),
            locale,
        );
        ui.settings_ui.route.set(settings::SettingsRoute::About);
        let mut session =
            common::session()
                .themed(false)
                .locale(locale)
                .mount(920, 3000, move || settings::settings_window(ui));
        for _ in 0..4 {
            session.flush().unwrap();
        }
        let nodes = session.accessibility_dump();
        let data_label = ui.now_t("about-data");
        let logs_label = ui.now_t("about-logs");
        let data_node = nodes
            .iter()
            .find(|n| n.role == "button" && n.label.as_deref() == Some(data_label.as_str()))
            .unwrap_or_else(|| panic!("{locale:?}: missing about-data button"));
        let logs_node = nodes
            .iter()
            .find(|n| n.role == "button" && n.label.as_deref() == Some(logs_label.as_str()))
            .unwrap_or_else(|| panic!("{locale:?}: missing about-logs button"));
        let right = nodes
            .iter()
            .find(|n| {
                n.agent_path
                    .as_deref()
                    .is_some_and(|p| p.rsplit('/').next() == Some("settings-page-column"))
            })
            .map_or(0.0f32, |n| n.bounds.x + n.bounds.width);
        assert!(
            data_node.bounds.width > 0.0 && logs_node.bounds.width > 0.0,
            "{locale:?}: folder buttons must have positive width"
        );
        assert!(
            (data_node.bounds.y - logs_node.bounds.y).abs() <= 4.0,
            "{locale:?}: folder buttons should share one row: data={:?}, logs={:?}",
            data_node.bounds,
            logs_node.bounds
        );
        assert!(
            data_node.bounds.x + data_node.bounds.width <= logs_node.bounds.x + 0.5,
            "{locale:?}: folder buttons overlap: data={:?}, logs={:?}",
            data_node.bounds,
            logs_node.bounds
        );
        assert!(
            right == 0.0 || logs_node.bounds.x + logs_node.bounds.width <= right + 0.5,
            "{locale:?}: logs button ({:?}) outside card bounds (right={right})",
            logs_node.bounds
        );
    }
}

#[test]
fn settings_cards_omit_internal_separators() {
    for &(route, obs_enabled, vts_enabled) in &[
        (settings::SettingsRoute::General, false, false),
        (
            settings::SettingsRoute::Stream(settings::StreamTab::Output),
            true,
            false,
        ),
        (
            settings::SettingsRoute::Stream(settings::StreamTab::Integrations),
            false,
            true,
        ),
        (settings::SettingsRoute::About, false, false),
    ] {
        let mut s = Settings::default();
        s.general.onboarding_done = true;
        s.output.obs.enabled = obs_enabled;
        s.output.display.enabled = obs_enabled;
        s.integrations.vts.enabled = vts_enabled;
        let ui = Ui::new(Arc::new(s), common::skin("nanatype.halo"), Locale::ZhCn);
        ui.settings_ui.route.set(route);
        let mut session =
            common::session()
                .themed(false)
                .locale(Locale::ZhCn)
                .mount(920, 3000, move || settings::settings_window(ui));
        for _ in 0..4 {
            session.flush().unwrap();
        }
        let nodes = session.accessibility_dump();
        let col_prefix = nodes
            .iter()
            .find(|n| {
                n.agent_path
                    .as_deref()
                    .is_some_and(|p| p.rsplit('/').next() == Some("settings-page-column"))
            })
            .and_then(|n| n.agent_path.as_deref())
            .map(|p| format!("{p}/"))
            .expect("missing settings-page-column");

        let inner_seps: Vec<_> = nodes
            .iter()
            .filter(|n| {
                n.role == "separator"
                    && n.bounds.width > 0.0
                    && n.bounds.height > 0.0
                    && n.agent_path
                        .as_deref()
                        .is_some_and(|p| p.starts_with(&col_prefix))
            })
            .collect();
        if route == settings::SettingsRoute::Stream(settings::StreamTab::Integrations) {
            assert_eq!(
                inner_seps.len(),
                1,
                "Stream[Integrations] should keep its single structural table-header separator: {inner_seps:#?}"
            );
        } else {
            assert!(
                inner_seps.is_empty(),
                "{route:?} should have no separators inside settings cards: {inner_seps:#?}"
            );
        }

        let outer_rules = nodes
            .iter()
            .filter(|n| {
                n.role == "separator"
                    && n.bounds.width > 0.0
                    && n.bounds.height > 0.0
                    && n.agent_path
                        .as_deref()
                        .is_none_or(|p| !p.starts_with(&col_prefix))
            })
            .count();
        assert!(
            outer_rules >= 1,
            "{route:?} should keep the full-width page header rule"
        );
    }
}

#[test]
fn single_line_settings_rows_keep_uniform_pitch() {
    use nanatype::ui::{InputPopupPanel, input};

    // 1. Settings window single-line rows (a component's Window card mixes Switch, Select,
    //    and Size inputs; About mixes text/badge/button rows) keep uniform compact control heights
    //    and single-line row pitch.
    let mut s = Settings::default();
    s.general.onboarding_done = true;
    let ui = Ui::new(Arc::new(s), common::skin("nanatype.halo"), Locale::ZhCn);
    ui.settings_ui
        .route
        .set(settings::SettingsRoute::LookPlayback(
            settings::LookPlaybackTab::Components,
        ));
    ui.settings_ui
        .component
        .set(Some(nanatype::windows::OverlayId::Display));
    let mut settings_session =
        common::session()
            .themed(false)
            .locale(Locale::ZhCn)
            .mount(920, 1200, move || settings::settings_window(ui));
    for _ in 0..4 {
        settings_session.flush().unwrap();
    }
    let win_nodes = settings_session.accessibility_dump();
    // The Display's own page keeps its switch card and window card at the
    // same compact row pitch, without treating the gap between cards as a row.
    let output_key = if cfg!(target_os = "macos") {
        "output-syphon"
    } else {
        "output-spout"
    };
    for target_names in [
        vec![ui.now_t("windows-visible"), ui.now_t(output_key)],
        vec![ui.now_t("windows-lock"), ui.now_t("windows-on-top")],
    ] {
        let mut win_controls: Vec<(f32, f32)> = target_names
            .iter()
            .map(|name| {
                let n = win_nodes
                    .iter()
                    .find(|n| {
                        matches!(n.role.as_str(), "switch" | "combo-box")
                            && n.label.as_deref() == Some(name.as_str())
                            && n.bounds.width > 0.0
                            && n.bounds.height > 0.0
                    })
                    .unwrap_or_else(|| panic!("missing Display window control {name:?}"));
                (n.bounds.y + n.bounds.height / 2.0, n.bounds.height)
            })
            .collect();
        win_controls.sort_by(|a, b| a.0.total_cmp(&b.0));
        let min_ch = win_controls
            .iter()
            .map(|c| c.1)
            .fold(f32::INFINITY, f32::min);
        let max_ch = win_controls
            .iter()
            .map(|c| c.1)
            .fold(f32::NEG_INFINITY, f32::max);
        assert!(
            (max_ch - min_ch) <= 1.0,
            "Settings controls should share compact height: min={min_ch}, max={max_ch}, all={win_controls:?}"
        );
        let win_pitches: Vec<f32> = win_controls.windows(2).map(|p| p[1].0 - p[0].0).collect();
        let min_wp = win_pitches.iter().copied().fold(f32::INFINITY, f32::min);
        let max_wp = win_pitches
            .iter()
            .copied()
            .fold(f32::NEG_INFINITY, f32::max);
        assert!(
            (34.0..=42.0).contains(&min_wp) && (max_wp - min_wp) <= 2.0,
            "SettingsWindow switch/select single-line pitch should stay uniform: pitches={win_pitches:?}, controls={win_controls:?}"
        );
    }
    let mut s2 = Settings::default();
    s2.general.onboarding_done = true;
    let ui2 = Ui::new(Arc::new(s2), common::skin("nanatype.halo"), Locale::ZhCn);
    ui2.input.popup.set(InputPopupPanel::QuickSettings);
    let mut quick_session =
        common::session()
            .themed(false)
            .locale(Locale::ZhCn)
            .mount(480, 560, move || input::input_window(ui2));
    for _ in 0..4 {
        quick_session.flush().unwrap();
    }
    let quick_nodes = quick_session.accessibility_dump();
    let mut control_centers: Vec<f32> = quick_nodes
        .iter()
        .filter(|n| {
            matches!(n.role.as_str(), "slider" | "switch")
                && n.bounds.width > 0.0
                && n.bounds.height > 0.0
        })
        .map(|n| n.bounds.y + n.bounds.height / 2.0)
        .collect();
    control_centers.sort_by(f32::total_cmp);
    assert_eq!(
        control_centers.len(),
        5,
        "expected 5 slider/switch rows in QuickSettings main card, got {control_centers:?}"
    );
    let pitches: Vec<f32> = control_centers.windows(2).map(|p| p[1] - p[0]).collect();
    let min_pitch = pitches.iter().copied().fold(f32::INFINITY, f32::min);
    let max_pitch = pitches.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    assert!(
        (34.0..=42.0).contains(&min_pitch) && (max_pitch - min_pitch) <= 2.0,
        "QuickSettings row pitch should stay uniform across sliders and switches: pitches={pitches:?}, centers={control_centers:?}"
    );

    // 2. Output overlay card switches & OBS status row keep uniform ~40px pitch.
    let mut s3 = Settings::default();
    s3.general.onboarding_done = true;
    let ui3 = Ui::new(Arc::new(s3), common::skin("nanatype.halo"), Locale::ZhCn);
    ui3.input.popup.set(InputPopupPanel::Output);
    let mut output_session =
        common::session()
            .themed(false)
            .locale(Locale::ZhCn)
            .mount(480, 560, move || input::input_window(ui3));
    for _ in 0..4 {
        output_session.flush().unwrap();
    }
    let output_nodes = output_session.accessibility_dump();
    let spout = output_nodes
        .iter()
        .find(|n| {
            n.agent_path
                .as_deref()
                .is_some_and(|p| p.rsplit('/').next() == Some("input-output-spout-toggle"))
        })
        .expect("missing input-output-spout-toggle");
    let display = output_nodes
        .iter()
        .find(|n| {
            n.agent_path
                .as_deref()
                .is_some_and(|p| p.rsplit('/').next() == Some("input-output-display-toggle"))
        })
        .expect("missing input-output-display-toggle");
    let obs = output_nodes
        .iter()
        .find(|n| {
            n.agent_path
                .as_deref()
                .is_some_and(|p| p.rsplit('/').next() == Some("input-output-obs-row"))
        })
        .expect("missing input-output-obs-row");
    let spout_center = spout.bounds.y + spout.bounds.height / 2.0;
    let display_center = display.bounds.y + display.bounds.height / 2.0;
    let obs_center = obs.bounds.y + obs.bounds.height / 2.0;
    let delta1 = display_center - spout_center;
    let delta2 = obs_center - display_center;
    // The OBS size link sits in its own card below, so only its distance
    // from the last output row includes the gap between the cards.
    assert!(
        (34.0..=42.0).contains(&delta1) && delta2 > delta1,
        "Output card rows should keep a single-line pitch, with the OBS link card below: delta1={delta1}, delta2={delta2}"
    );
    assert!(
        (spout.bounds.height - display.bounds.height).abs() <= 0.5 && obs.bounds.height >= 34.0,
        "Output row/switch heights should match and not collapse: spout={}, display={}, obs_row={}",
        spout.bounds.height,
        display.bounds.height,
        obs.bounds.height
    );
}

#[test]
fn narrow_lyrics_and_voice_rows_never_overlap_controls() {
    for locale in Locale::ALL {
        for width in [720u32, 920] {
            for route in [
                settings::SettingsRoute::Stream(settings::StreamTab::Lyrics),
                settings::SettingsRoute::AssetsVoice(settings::AssetsVoiceTab::Voice),
            ] {
                let mut s = Settings::default();
                s.general.onboarding_done = true;
                s.lyrics.enabled = true;
                let ui = Ui::new(Arc::new(s), common::skin("nanatype.halo"), locale);
                ui.media
                    .lyrics
                    .update(|st| Arc::make_mut(st).app_id = Some("Spotify.exe".into()));
                ui.settings_ui.route.set(route);
                ui.settings_ui.advanced_open.set(true);
                let mut session =
                    common::session()
                        .themed(false)
                        .locale(locale)
                        .mount(width, 3000, move || settings::settings_window(ui));
                for _ in 0..4 {
                    session.flush().unwrap();
                }

                let nodes = session.accessibility_dump();
                let controls: Vec<_> = nodes
                    .iter()
                    .filter(|n| {
                        n.bounds.width > 0.0
                            && n.bounds.height > 0.0
                            && matches!(
                                n.role.as_str(),
                                "button" | "text-input" | "combo-box" | "switch"
                            )
                    })
                    .collect();
                for (i, a) in controls.iter().enumerate() {
                    for b in &controls[i + 1..] {
                        let ox = (a.bounds.x + a.bounds.width).min(b.bounds.x + b.bounds.width)
                            - a.bounds.x.max(b.bounds.x);
                        let oy = (a.bounds.y + a.bounds.height).min(b.bounds.y + b.bounds.height)
                            - a.bounds.y.max(b.bounds.y);
                        assert!(
                            ox <= 1.0 || oy <= 1.0,
                            "{locale:?} {width} {route:?}: overlapping controls {:?} ({:?}) and {:?} ({:?})",
                            a.label,
                            a.bounds,
                            b.label,
                            b.bounds
                        );
                    }
                }
            }
        }
    }
}
