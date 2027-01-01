use std::fs;

use crate::*;

#[test]
fn old_enabled_ids_do_not_create_trust_and_revoked_approvals_are_removed() {
    let mut settings: Settings =
        serde_json::from_str(r#"{"enabled_plugins":["example.plugin"]}"#).unwrap();
    settings.sanitize();
    assert!(settings.plugin_approvals.is_empty());
    settings.plugin_approvals.insert(
        "example.plugin".into(),
        PluginApproval {
            digest: "a".repeat(64),
            trusted_source: false,
            policy: PLUGIN_CONSENT_POLICY,
        },
    );
    settings.sanitize();
    assert!(settings.plugin_approvals.is_empty());
    settings.plugin_approvals.insert(
        "example.plugin".into(),
        PluginApproval {
            digest: "a".repeat(64),
            trusted_source: true,
            policy: PLUGIN_CONSENT_POLICY - 1,
        },
    );
    settings.sanitize();
    assert!(
        settings.plugin_approvals.is_empty(),
        "consent under an older policy does not cover newer script capabilities"
    );
    settings.plugin_approvals.insert(
        "example.plugin".into(),
        PluginApproval {
            digest: "a".repeat(64),
            trusted_source: true,
            policy: PLUGIN_CONSENT_POLICY,
        },
    );
    settings.sanitize();
    assert_eq!(settings.plugin_approvals.len(), 1);
    settings.enabled_plugins.clear();
    settings.sanitize();
    assert!(settings.plugin_approvals.is_empty());
}

#[test]
fn separate_proxies_move_into_the_one_general_proxy() {
    let migrate = |text: &str| {
        let mut value: serde_json::Value = serde_json::from_str(text).unwrap();
        crate::schema::migrate_legacy(&mut value);
        value
    };
    // Telegram's proxy wins: it was always a real proxy, which reaches GitHub too.
    let value = migrate(
        r#"{"assets":{"sticker_dirs":["a"],"telegram":{"proxy":"socks5://127.0.0.1:7890"}},
            "speech":{"download_proxy":"https://gh-proxy.com/"},
            "update":{"proxy":"https://mirror.example/","last_check":5}}"#,
    );
    assert_eq!(value["general"]["proxy"], "socks5://127.0.0.1:7890");
    assert!(value["assets"].get("telegram").is_none());
    assert!(value["speech"].get("download_proxy").is_none());
    assert!(value["update"].get("proxy").is_none());
    assert_eq!(value["update"]["last_check"], 5);
    let s: Settings = serde_json::from_value(value).unwrap();
    assert_eq!(s.general.proxy, "socks5://127.0.0.1:7890");
    assert_eq!(s.assets.sticker_dirs, vec!["a"]);

    // Empty ones are skipped; the next one set moves over.
    let value = migrate(
        r#"{"assets":{"telegram":{"proxy":" "}},"update":{"proxy":"https://mirror.example/"}}"#,
    );
    assert_eq!(value["general"]["proxy"], "https://mirror.example/");

    // A general proxy already set is kept.
    let value = migrate(
        r#"{"general":{"proxy":"http://127.0.0.1:1"},"update":{"proxy":"https://mirror.example/"}}"#,
    );
    assert_eq!(value["general"]["proxy"], "http://127.0.0.1:1");
    assert!(value["update"].get("proxy").is_none());

    // Nothing set: no proxy appears.
    let value = migrate(r#"{"general":{"script":false}}"#);
    assert!(value["general"].get("proxy").is_none());
}

#[test]
fn overlays_default_to_interactive_and_preserve_explicit_locks() {
    for s in [
        Settings::default(),
        serde_json::from_str::<Settings>(r#"{"overlays":{"display":{}}}"#).unwrap(),
    ] {
        assert_eq!(s.overlays.display.lock, Lock::Interactive);
        assert_eq!(s.overlays.history.lock, Lock::Interactive);
    }
    let s: Settings =
        serde_json::from_str(r#"{"overlays":{"display":{"lock":"locked"}}}"#).unwrap();
    assert_eq!(s.overlays.display.lock, Lock::Locked);
}

#[test]
fn input_window_settings_round_trip_and_default_cleanly() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("settings.json");
    let mut s = Settings::default();
    assert!(s.input.visible);
    assert!(!s.input.always_on_top);
    assert_eq!(s.input.folded_controls, 0);
    assert!(s.input.chat_open);
    s.input.visible = false;
    s.input.always_on_top = true;
    s.input.toggle_control_group(2);
    s.input.chat_open = false;
    s.general.characters[0].name = "Nana".into();
    save_json(&path, &s).unwrap();
    let loaded = load_settings(&path).value;
    assert_eq!(loaded.general.active_character().name, "Nana");
    assert!(!loaded.input.visible);
    assert!(loaded.input.always_on_top);
    assert!(loaded.input.control_group_folded(2));
    assert!(!loaded.input.chat_open);
    let saved: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(saved["input"]["visible"], false);
    assert_eq!(saved["input"]["always_on_top"], true);
    assert_eq!(saved["input"]["folded_controls"], 4);
    assert_eq!(saved["input"]["chat_open"], false);
    assert!(saved["overlays"].get("input").is_none());
    assert!(saved["input"].get("lock").is_none());
    assert!(saved["input"].get("size").is_none());
}

#[test]
fn chat_panel_style_defaults_and_round_trips_without_a_schema_change() {
    let old: Settings =
        serde_json::from_str(r#"{"integrations":{"chat":{"panel_open":true}}}"#).unwrap();
    assert_eq!(old.integrations.chat.panel_style, ChatPanelStyle::Compact);
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("settings.json");
    for (style, wire) in [
        (ChatPanelStyle::Compact, "compact"),
        (ChatPanelStyle::History, "history"),
    ] {
        let mut settings = old.clone();
        settings.integrations.chat.panel_style = style;
        save_json(&path, &settings).unwrap();
        let json: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(json["integrations"]["chat"]["panel_style"], wire);
        let loaded = load_settings(&path).value;
        assert_eq!(loaded.integrations.chat.panel_style, style);
        assert_eq!(loaded.schema, SETTINGS_SCHEMA);
    }
}

#[test]
fn input_keys_default_round_trip_and_match_their_chords() {
    let keys = InputKeys::default();
    for key in InputKey::ALL {
        let Some(chord) = key.get(&keys) else {
            assert_eq!(key.default_binding(), None, "{key:?}");
            continue;
        };
        assert_eq!(keys.matching(chord), Some(key));
        assert_eq!(key.refusal(chord), None, "{key:?}");
    }
    let hotkeys = HotkeySettings::default();
    for chord in [&hotkeys.summon, &hotkeys.quick_input]
        .into_iter()
        .flatten()
    {
        assert_eq!(chord.refusal_global(false), None, "{chord:?}");
    }
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("settings.json");
    let mut settings = Settings::default();
    settings.hotkeys.input.send = Some(Hotkey {
        alt: true,
        ..Hotkey::bare("KeyS")
    });
    settings.hotkeys.input.italic = None;
    save_json(&path, &settings).unwrap();
    assert_eq!(load_settings(&path).value, settings);
}

#[test]
fn local_keys_may_be_bare_only_when_they_do_not_type() {
    for key in [
        "Enter",
        "Escape",
        "Tab",
        "ArrowUp",
        "Insert",
        "Home",
        "End",
        "PageUp",
        "PageDown",
        "PrintScreen",
        "ScrollLock",
        "Pause",
        "NumLock",
        "ContextMenu",
        "Help",
        "F1",
        "F5",
        "F13",
        "F24",
        "Delete",
        "MediaPlayPause",
        "AudioVolumeMute",
        "BrowserBack",
        "LaunchApp1",
    ] {
        assert!(Hotkey::bare(key).is_safe_local(), "{key}");
    }
    for key in ["KeyA", "Digit1", "Space", "Backquote", "", "Unidentified"] {
        assert!(!Hotkey::bare(key).is_safe_local(), "{key}");
        assert!(!Hotkey::shift(key).is_safe_local(), "Shift+{key}");
    }
    assert!(Hotkey::ctrl("KeyA").is_safe_local());
    assert!(!Hotkey::bare("Enter").is_safe_global());
    assert_eq!(Hotkey::ctrl("ArrowUp").label("Win"), "Ctrl+↑");
    assert_eq!(Hotkey::bare("Escape").label("Win"), "Esc");
    assert_eq!(Hotkey::bare("PrintScreen").label("Win"), "PrtSc");
    assert_eq!(Hotkey::bare("ScrollLock").label("Win"), "ScrLk");
    assert_eq!(Hotkey::bare("PageUp").label("Win"), "PgUp");
    assert_eq!(Hotkey::bare("PageDown").label("Win"), "PgDn");
    assert_eq!(Hotkey::bare("NumLock").label("Win"), "NumLk");
    assert_eq!(Hotkey::bare("ContextMenu").label("Win"), "Menu");
    assert_eq!(Hotkey::bare("NumpadAdd").label("Win"), "NumAdd");
    assert_eq!(Hotkey::bare("MediaPlayPause").label("Win"), "Play/Pause");
    assert_eq!(
        Hotkey::ctrl("NumpadAdd").label_parts("Win"),
        vec!["Ctrl", "NumAdd"]
    );
}

#[test]
fn unknown_fields_survive_a_round_trip() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("settings.json");
    fs::write(
        &path,
        r#"{ "future_feature": { "x": 1 }, "general": { "characters": [{"name": "a"}], "later": true } }"#,
    )
    .unwrap();
    let loaded = load_settings(&path);
    assert!(matches!(loaded.note, LoadNote::Loaded));
    assert_eq!(loaded.value.general.active_character().name, "a");
    assert!(loaded.value.unknown.contains_key("future_feature"));
    save_json(&path, &loaded.value).unwrap();
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains("future_feature"));
}

#[test]
fn an_older_schema_is_set_aside_instead_of_being_read() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("settings.json");
    fs::write(
        &path,
        r#"{ "schema": 13, "skin": { "id": "nanatype.rpg" } }"#,
    )
    .unwrap();
    let loaded = load_settings(&path);
    assert!(matches!(loaded.note, LoadNote::Quarantined { .. }));
    assert_eq!(loaded.value, Settings::default());
}

#[test]
fn missing_fields_take_defaults_instead_of_resetting_everything() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("settings.json");
    fs::write(&path, r#"{ "skin": { "id": "nanatype.rpg" } }"#).unwrap();
    let s = load_settings(&path).value;
    assert_eq!(s.skin.id, "nanatype.rpg");
    assert_eq!(s.history.max_items, 200);
}

#[test]
fn the_old_script_input_mode_becomes_compose_with_script_on() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("settings.json");
    fs::write(&path, r#"{ "general": { "input_mode": "script" } }"#).unwrap();
    let s = load_settings(&path).value;
    assert_eq!(s.general.input_mode, InputMode::Compose);
    assert!(s.general.script);

    // Read anywhere else, the old value still parses: as plain compose.
    let s: Settings = serde_json::from_str(r#"{ "general": { "input_mode": "script" } }"#).unwrap();
    assert_eq!(s.general.input_mode, InputMode::Compose);
    assert!(!s.general.script);

    let mirror = r#"{ "general": { "input_mode": "mirror", "script": true } }"#;
    fs::write(&path, mirror).unwrap();
    let s = load_settings(&path).value;
    assert_eq!(s.general.input_mode, InputMode::Mirror);
    assert!(s.general.script);
}

#[test]
fn files_from_before_chat_settings_get_their_defaults() {
    let json = r#"{"integrations": {"osc": {"enabled": true}}}"#;
    let s: Settings = serde_json::from_str(json).unwrap();
    let b = &s.integrations.chat;
    assert!(b.quote_on_display && b.panel.text && b.panel.gift);
    assert_eq!(
        s.history.chat.filter.min_gift_coin, 1,
        "no free gifts in history"
    );
    assert!(s.history.show_quote);
    let a = &s.history.archive;
    assert!(
        a.enabled && !a.chat,
        "own lines are saved, viewer chat is not"
    );
    assert_eq!(a.keep_days, 30);
}

#[test]
fn blivechat_values_are_clamped() {
    let mut s = Settings::default();
    s.integrations.blivechat.room_id = " 123 ".into();
    assert!(s.sanitize());
    assert_eq!(s.integrations.blivechat.room_id, "123");
}

#[test]
fn corrupt_files_are_quarantined_not_overwritten() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("settings.json");
    fs::write(&path, "{ not json").unwrap();
    let loaded = load_settings(&path);
    match loaded.note {
        LoadNote::Quarantined { moved_to, .. } => {
            assert!(moved_to.exists());
            assert_eq!(fs::read_to_string(moved_to).unwrap(), "{ not json");
        }
        other => panic!("{other:?}"),
    }
    assert!(!path.exists());
}

#[test]
fn older_schemas_are_rejected_and_interaction_defaults_are_locale_neutral() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("settings.json");
    fs::write(
        &path,
        r#"{ "schema": 14, "general": { "characters": [{ "name": "z" }] } }"#,
    )
    .unwrap();
    let loaded = load_settings(&path);
    assert!(matches!(
        loaded.note,
        LoadNote::Quarantined { ref reason, .. } if reason.contains("schema 14")
    ));

    let interaction = InteractionSettings::default();
    assert!(interaction.song_keyword.is_empty());
    assert!(interaction.song_cancel_keyword.is_empty());
    assert!(interaction.counter_label.is_empty());
}

#[test]
fn atomic_writes_keep_a_backup() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("settings.json");
    save_json(&path, &Settings::default()).unwrap();
    let mut s = Settings::default();
    s.general.characters[0].name = "b".into();
    save_json(&path, &s).unwrap();
    assert!(path.with_extension("json.bak").exists());
    assert_eq!(load_settings(&path).value.general.characters[0].name, "b");
}

#[test]
fn sanitize_clamps_hand_edited_values() {
    let mut s = Settings::default();
    s.playback.speed_scale = f32::NAN;
    s.general.quick_opacity = 2.0;
    s.general.onboarding_step = ONBOARDING_STEPS;
    s.sound.master = 7.0;
    s.history.visible_items = 99_999;
    s.skin.frame_rate = 144;
    s.assets.sticker_scale = 9.0;
    assert!(s.sanitize());
    assert_eq!(s.assets.sticker_scale, STICKER_SCALE.1);
    assert_eq!(s.playback.speed_scale, 1.0);
    assert_eq!(s.general.quick_opacity, 1.0);
    assert_eq!(s.general.onboarding_step, 0);
    assert_eq!(s.sound.master, 1.0);
    assert_eq!(s.history.visible_items, s.history.max_items);
    assert_eq!(s.skin.frame_rate, 30);
    s.skin.frame_rate = 60;
    s.assets.sticker_scale = f32::NAN;
    assert!(s.sanitize());
    assert_eq!(s.assets.sticker_scale, 1.0);
    assert!(!s.sanitize());
}

#[test]
fn input_opacity_and_edge_snap_defaults_and_sanitization() {
    let mut s = Settings::default();
    assert_eq!(s.general.input_opacity, 1.0);
    assert!(s.general.input_edge_snap);

    let legacy: Settings = serde_json::from_str(r#"{}"#).unwrap();
    assert_eq!(legacy.general.input_opacity, 1.0);
    assert!(legacy.general.input_edge_snap);

    for (raw, expected) in [
        (-0.5_f32, INPUT_OPACITY.0),
        (0.0, INPUT_OPACITY.0),
        (2.0, INPUT_OPACITY.1),
        (f32::NAN, 1.0),
        (0.65, 0.65),
    ] {
        s.general.input_opacity = raw;
        let changed = s.sanitize();
        assert_eq!(s.general.input_opacity, expected);
        assert_eq!(
            changed,
            !raw.is_finite() || (raw - expected).abs() > f32::EPSILON
        );
    }
}

#[test]
fn accessibility_defaults_load_into_older_files_and_stay_global() {
    // A file from before the setting: system contrast, the system's size.
    let s: Settings = serde_json::from_str(r#"{}"#).unwrap();
    assert_eq!(s.accessibility, AccessibilitySettings::default());
    assert_eq!(s.accessibility.contrast, ContrastMode::System);
    assert_eq!(s.accessibility.scale(), 1.0);
    assert!(!s.accessibility.ui_scale_follows_system);
    // Following the system takes its text size where it reports one.
    let follows = AccessibilitySettings {
        ui_scale: 150,
        ui_scale_follows_system: true,
        ..Default::default()
    };
    assert_eq!(follows.zoom(Some(1.25)), 1.25);
    assert_eq!(follows.zoom(None), 1.5);
    assert_eq!(AccessibilitySettings::default().zoom(Some(2.0)), 1.0);
    for (mode, system, on) in [
        (ContrastMode::System, false, false),
        (ContrastMode::System, true, true),
        (ContrastMode::Off, true, false),
        (ContrastMode::On, false, true),
    ] {
        let a = AccessibilitySettings {
            contrast: mode,
            ..Default::default()
        };
        assert_eq!(a.high_contrast(system), on, "{mode:?} with system {system}");
    }
    // Round trips, and a hand-edited size lands on a step in range.
    let mut s = Settings {
        accessibility: AccessibilitySettings {
            contrast: ContrastMode::On,
            ui_scale: 150,
            ui_scale_follows_system: true,
            ..Default::default()
        },
        ..Default::default()
    };
    let back: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
    assert_eq!(back.accessibility, s.accessibility);
    assert!(!s.sanitize());
    for (written, kept) in [(5, 80), (1000, 200), (144, 140), (146, 150)] {
        s.accessibility.ui_scale = written;
        s.sanitize();
        assert_eq!(s.accessibility.ui_scale, kept, "{written}%");
    }
}

#[test]
fn hotkey_labels_and_global_safety() {
    let h = Hotkey {
        ctrl: true,
        shift: true,
        ..Hotkey::bare("KeyN")
    };
    assert_eq!(h.label("Win"), "Ctrl+Shift+N");
    assert!(h.is_safe_global());
    assert!(Hotkey::bare("F9").is_safe_global());
    assert!(!Hotkey::bare("Space").is_safe_global());
    assert!(!Hotkey::bare("KeyA").is_safe_global());
}

fn monitor(key: &str, x: f64, primary: bool) -> MonitorInfo {
    MonitorInfo {
        key: MonitorKey(key.into()),
        work_area: [x, 0.0, 1920.0, 1040.0],
        primary,
    }
}

#[test]
fn geometry_store_ignores_legacy_workbench_fields_and_round_trips_profiles() {
    let old: GeometryStore = serde_json::from_str(
        r#"{"profiles":{},"input_sidebar_width":420,"input_chat_open":false,"input_dock":{"tab":"future_panel","chat_pinned":true,"chat_height":180,"collapsed":true,"folded_controls":4}}"#,
    )
    .unwrap();
    assert!(old.profiles.is_empty());

    let mut input = InputWindowSettings::default();
    input.toggle_control_group(2);
    assert!(input.control_group_folded(2) && !input.control_group_folded(0));
    input.toggle_control_group(2);
    assert!(!input.control_group_folded(2));

    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("geometry.json");
    let monitors = [monitor("A", 0.0, true)];
    let frame = Placement {
        x: 10.0,
        y: 20.0,
        w: 920.0,
        h: 480.0,
    };
    let mut geometry = GeometryStore::default();
    geometry.remember(&monitors, "input", frame);
    save_json(&path, &geometry).unwrap();
    let raw: serde_json::Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    assert!(raw.as_object().unwrap().keys().eq(["profiles"]));
    let restored: GeometryStore = load_json(&path).value;
    assert_eq!(restored.restore(&monitors, "input"), Some(frame));
}

#[test]
fn geometry_restores_per_layout_and_falls_back_to_a_connected_monitor() {
    let desk = [monitor("A", 0.0, true), monitor("B", 1920.0, false)];
    let mut store = GeometryStore::default();
    let rect = Placement {
        x: 1920.0 + 960.0,
        y: 520.0,
        w: 760.0,
        h: 200.0,
    };
    store.remember(&desk, "display", rect);
    assert_eq!(store.restore(&desk, "display"), Some(rect));

    // Laptop alone: B is gone, so there is nothing to restore.
    let laptop = [monitor("A", 0.0, true)];
    assert_eq!(store.restore(&laptop, "display"), None);

    // B reconnected on the left: same relative spot on B.
    let moved = [monitor("B", -1920.0, false), monitor("A", 0.0, true)];
    let p = store.restore(&moved, "display").unwrap();
    assert_eq!(p.x, -1920.0 + 960.0);

    // A frame partly off its monitor is pulled back inside.
    let mut store = GeometryStore::default();
    store.remember(
        &laptop,
        "history",
        Placement {
            x: 1800.0,
            y: 900.0,
            w: 400.0,
            h: 600.0,
        },
    );
    let p = store.restore(&laptop, "history").unwrap();
    assert!(p.x + p.w <= 1920.0 && p.y + p.h <= 1040.0);
}

#[test]
fn newer_schemas_load_read_only() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("settings.json");
    fs::write(
        &path,
        r#"{ "schema": 99, "general": { "characters": [{ "name": "z" }] } }"#,
    )
    .unwrap();
    let loaded = load_settings(&path);
    assert!(matches!(loaded.note, LoadNote::TooNew { schema: 99 }));
    assert_eq!(loaded.value.general.active_character().name, "z");
}

#[test]
fn output_sizes_fit_1080p_either_way_round() {
    assert_eq!(fit_output_size(960.0, 320.0), Some([960, 320]));
    assert_eq!(fit_output_size(3840.0, 2160.0), Some([1920, 1080]));
    assert_eq!(fit_output_size(2560.0, 1440.0), Some([1920, 1080]));
    // Portrait keeps 1080 across and 1920 down.
    assert_eq!(fit_output_size(1200.0, 2400.0), Some([960, 1920]));
    // Wider than 16:9 is held by the long side, taller boxes by the short.
    assert_eq!(fit_output_size(3840.0, 960.0), Some([1920, 480]));
    assert_eq!(fit_output_size(1600.0, 1600.0), Some([1080, 1080]));
    assert_eq!(fit_output_size(959.6, 320.4), Some([960, 320]));
    assert_eq!(fit_output_size(4.0, 4.0), Some([16, 16]));
    for bad in [
        (0.0, 10.0),
        (10.0, -1.0),
        (f64::NAN, 10.0),
        (f64::INFINITY, 10.0),
    ] {
        assert_eq!(fit_output_size(bad.0, bad.1), None);
    }
}

#[test]
fn obs_link_round_trips_without_the_runtime_size() {
    let old: Settings = serde_json::from_str(r#"{}"#).unwrap();
    assert_eq!(old.output.obs, ObsLink::default());
    assert_eq!(
        (old.output.obs.host.as_str(), old.output.obs.port),
        ("127.0.0.1", 4455)
    );
    assert!(old.output.history.obs_source.is_empty());
    let mut s = Settings::default();
    s.output.obs.enabled = true;
    s.output.history.obs_source = "NanaType History".into();
    s.output.history.size = Some([3840, 2160]);
    s.sanitize();
    assert_eq!(s.output.history.size, Some([1920, 1080]));
    let json = serde_json::to_string(&s).unwrap();
    assert!(!json.contains("obs_size"));
    let loaded: Settings = serde_json::from_str(&json).unwrap();
    assert_eq!(loaded.output.history.size, Some([1920, 1080]));
    assert_eq!(loaded.output.history.obs_source, "NanaType History");
    assert!(loaded.output.obs.enabled);
}

#[test]
fn per_skin_personalizations_survive_restart() {
    let mut s = Settings::default();
    let mut p = SkinPersonalization {
        font_family: Some("Consolas".into()),
        palette: SkinPalette {
            text: Some(nanatype_model::Rgba8::rgb(10, 20, 30)),
            accent: Some(nanatype_model::Rgba8::rgb(4, 5, 6)),
            surface: Some(nanatype_model::Rgba8::rgb(1, 2, 3)),
            secondary: Some(nanatype_model::Rgba8::rgb(7, 8, 9)),
        },
        ..Default::default()
    };
    p.surface_mut(SURFACE_DISPLAY).text_size = Some(42.0);
    p.surface_mut(SURFACE_DISPLAY).line_height = Some(1.7);
    p.surface_mut(SURFACE_HISTORY).text_size = Some(18.0);
    s.skin
        .personalizations
        .insert("test.skin".into(), p.clone());
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    save_json(&path, &s).unwrap();
    let loaded: Settings = load_settings(&path).value;
    assert_eq!(loaded.skin.personalizations["test.skin"], p);
    assert_eq!(loaded.skin.id, s.skin.id);
    let saved: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    let profile = &saved["skin"]["personalizations"]["test.skin"];
    assert_eq!(profile["palette"]["text"], "#0a141e");
    assert_eq!(profile["palette"]["accent"], "#040506");
    assert_eq!(profile["palette"]["surface"], "#010203");
    assert_eq!(profile["palette"]["secondary"], "#070809");
    assert!(profile.get("text_color").is_none());
    assert!(profile.get("name_color").is_none());
    assert!(profile.get("box_color").is_none());
    assert!(profile.get("accent").is_none());
}

#[test]
fn personalization_rejects_invalid_inputs_and_sanitizes_hand_edited_files() {
    let p = SurfacePersonalization {
        text_size: Some(f32::NAN),
        line_height: Some(9.0),
    };
    assert!(!p.valid());
    let mut s = Settings::default();
    s.skin.personalizations.insert(
        "test".into(),
        SkinPersonalization {
            font_family: Some("  ".into()),
            surfaces: [(SURFACE_DISPLAY.to_owned(), p)].into(),
            ..Default::default()
        },
    );
    assert!(s.sanitize());
    let profile = &s.skin.personalizations["test"];
    assert_eq!(profile.font_family, None);
    let p = profile.display();
    assert!(p.valid());
    assert_eq!(p.line_height, Some(3.0));
}

#[test]
fn earlier_overrides_and_window_text_move_into_the_profile_of_the_skin_in_use() {
    let mut loaded: Settings = serde_json::from_str(
        r##"{"skin":{"id":"a","overrides":{"box_color":"#010203","overflow":"page"},
            "personalizations":{"a":{"display":{"text_size":30},"history":{"line_height":2.0},"accent":"#040506"},
            "b":{"display":{"text_size":20}}}}}"##,
    )
    .unwrap();
    assert!(loaded.sanitize());
    let a = &loaded.skin.personalizations["a"];
    assert_eq!(a.display().text_size, Some(30.0));
    assert_eq!(a.history().line_height, Some(2.0));
    assert_eq!(a.palette.surface, Some(nanatype_model::Rgba8::rgb(1, 2, 3)));
    // What the profile set itself stays.
    assert_eq!(a.palette.accent, Some(nanatype_model::Rgba8::rgb(4, 5, 6)));
    assert_eq!(a.overflow, Some(nanatype_model::Overflow::Page));
    // Another skin is not given them.
    let b = &loaded.skin.personalizations["b"];
    assert_eq!(b.palette.surface, None);
    assert_eq!(b.display().text_size, Some(20.0));
    assert!(loaded.skin.legacy_overrides.is_empty());
    let json = serde_json::to_value(&loaded.skin).unwrap();
    assert!(json.get("overrides").is_none());
    assert!(json["personalizations"]["a"].get("display").is_none());
    assert!(json["personalizations"]["a"].get("text").is_none());
    assert_eq!(
        json["personalizations"]["a"]["palette"]["surface"],
        "#010203"
    );
    assert_eq!(
        json["personalizations"]["a"]["palette"]["accent"],
        "#040506"
    );
    assert!(json["personalizations"]["a"].get("box_color").is_none());
    assert!(json["personalizations"]["a"].get("accent").is_none());
    assert_eq!(
        json["personalizations"]["a"]["surfaces"]["display"]["text_size"],
        30.0
    );
    assert!(!loaded.sanitize());
}

#[test]
fn skin_params_round_trip_and_bad_values_never_fail_the_file() {
    use nanatype_model::ParamValue;
    let mut s = Settings::default();
    let mut p = SkinPersonalization::default();
    p.params
        .insert("ear_height".into(), ParamValue::Number(42.0));
    p.params
        .insert("fur".into(), ParamValue::Text("#fff7ec".into()));
    p.params.insert("tail".into(), ParamValue::Bool(false));
    s.skin
        .personalizations
        .insert("test.skin".into(), p.clone());
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    save_json(&path, &s).unwrap();
    assert_eq!(
        load_settings(&path).value.skin.personalizations["test.skin"],
        p
    );
    // Without params the field is not written at all.
    let plain = serde_json::to_value(SkinPersonalization::default()).unwrap();
    assert!(plain.get("params").is_none());

    let loaded: Settings = serde_json::from_str(
        r#"{"skin":{"personalizations":{"a":{"display":{"text_size":30},"params":{"ok":1,"Bad":2,"n":null,"arr":[1],"obj":{}}}, "b":{"params":"nonsense"}}}}"#,
    )
    .unwrap();
    let a = &loaded.skin.personalizations["a"];
    assert_eq!(a.display().text_size, Some(30.0));
    assert_eq!(a.params.len(), 1);
    assert_eq!(a.params["ok"], ParamValue::Number(1.0));
    assert!(loaded.skin.personalizations["b"].params.is_empty());

    let mut big = SkinPersonalization::default();
    for i in 0..70 {
        big.params.insert(format!("p{i}"), ParamValue::Bool(true));
    }
    big.params
        .insert("long".into(), ParamValue::Text("x".repeat(300)));
    assert!(!big.valid());
    let mut s = Settings::default();
    s.skin.personalizations.insert("big".into(), big);
    s.sanitize();
    let big = &s.skin.personalizations["big"];
    assert!(big.valid());
    assert_eq!(big.params.len(), 64);
}

#[test]
fn third_party_chat_defaults_off_and_round_trips() {
    let old: Settings = serde_json::from_str(r#"{}"#).unwrap();
    let i = &old.integrations;
    assert_eq!(i.bilibili, BilibiliSettings::default());
    assert!(!i.bilibili.enabled);
    assert_eq!(i.bilibili.source, BilibiliSource::Link);
    let b = &i.blivechat;
    assert_eq!((b.host.as_str(), b.port), ("127.0.0.1", BLIVECHAT_PORT));
    assert_eq!(i.comet, CometSettings::default());
    assert_eq!(i.comet.port, COMET_PORT);
    assert_eq!(i.laplace.url, LAPLACE_URL);
    assert_eq!(i.comet_rooms(), CometRooms::default());
}

#[test]
fn third_party_chat_values_are_repaired() {
    let mut s = Settings::default();
    let b = &mut s.integrations.blivechat;
    b.host = "  ".into();
    b.port = 0;
    b.room_id = " 42 ".into();
    s.integrations.comet.port = 0;
    s.integrations.laplace.url = "  ".into();
    assert!(s.sanitize());
    let b = &s.integrations.blivechat;
    assert_eq!(b.host, "127.0.0.1");
    assert_eq!(b.port, BLIVECHAT_PORT);
    assert!(!b.tls);
    assert_eq!(s.integrations.comet.port, COMET_PORT);
    assert_eq!(b.room_id, "42");
    assert_eq!(s.integrations.laplace.url, LAPLACE_URL);

    let mut tls_settings = Settings::default();
    tls_settings.integrations.blivechat.tls = true;
    tls_settings.integrations.blivechat.port = 0;
    assert!(tls_settings.sanitize());
    assert_eq!(tls_settings.integrations.blivechat.port, 443);

    let legacy: Settings = serde_json::from_value(serde_json::json!({
        "integrations": {
            "blivechat": { "host": "chat.lan", "port": 12450 }
        }
    }))
    .unwrap();
    assert!(!legacy.integrations.blivechat.tls);

    let round_trip: Settings =
        serde_json::from_value(serde_json::to_value(&tls_settings).expect("serialize settings"))
            .unwrap();
    assert!(round_trip.integrations.blivechat.tls);
    assert_eq!(round_trip.integrations.blivechat.port, 443);
}

#[test]
fn only_one_chat_source_connects_at_a_time() {
    let mut i = Integrations::default();
    i.set_chat_source(ChatSource::Bilibili, true);
    assert_eq!(i.chat_source(), Some(ChatSource::Bilibili));
    // Turning another on turns the first off.
    i.set_chat_source(ChatSource::Twitch, true);
    assert!(!i.bilibili.enabled && i.twitch.enabled);
    i.set_chat_source(ChatSource::OtherPlatforms, true);
    assert!(!i.twitch.enabled && i.comet.other_platforms);
    assert_eq!(i.chat_source(), Some(ChatSource::OtherPlatforms));
    // Turning it off leaves none.
    i.set_chat_source(ChatSource::OtherPlatforms, false);
    assert_eq!(i.chat_source(), None);

    // A file with more than one keeps the first, in settings order.
    let mut s = Settings::default();
    s.integrations.twitch.enabled = true;
    s.integrations.comet.other_platforms = true;
    assert!(s.sanitize());
    assert_eq!(s.integrations.chat_source(), Some(ChatSource::Twitch));
    assert!(!s.integrations.comet.other_platforms);
    s.integrations.bilibili.enabled = true;
    assert!(s.sanitize());
    assert_eq!(s.integrations.chat_source(), Some(ChatSource::Bilibili));
    assert!(!s.integrations.twitch.enabled);
    assert!(!s.sanitize(), "one source is already settled");
}

#[test]
fn diagnostics_default_off_round_trip_and_peek_without_touching_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    assert_eq!(
        peek_startup(&path).diagnostics,
        DiagnosticsSettings::default()
    );

    let mut settings = Settings::default();
    assert!(!settings.diagnostics.verbose);
    settings.diagnostics.verbose = true;
    settings.diagnostics.crash_seen = 42;
    save_json(&path, &settings).unwrap();
    let peeked = peek_startup(&path).diagnostics;
    assert!(peeked.verbose);
    assert_eq!(peeked.crash_seen, 42);

    // Older files have no section; a broken file stays where it is.
    fs::write(&path, r#"{"general":{}}"#).unwrap();
    assert_eq!(
        peek_startup(&path).diagnostics,
        DiagnosticsSettings::default()
    );
    fs::write(&path, "{not json").unwrap();
    assert_eq!(
        peek_startup(&path).diagnostics,
        DiagnosticsSettings::default()
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), "{not json");
}

#[test]
fn performance_defaults_off_and_round_trips() {
    // Older files have no section: every preference starts off.
    let settings: Settings = serde_json::from_str(r#"{"general":{}}"#).unwrap();
    assert_eq!(settings.performance, PerformanceSettings::default());
    assert!(!settings.performance.gpu_high);

    let settings = Settings {
        performance: PerformanceSettings {
            gpu_high: true,
            cpu_high: true,
            cpu_performance_cores: true,
            gpu_adapter: Some("GPU B".into()),
        },
        ..Settings::default()
    };
    let json = serde_json::to_string(&settings).unwrap();
    let back: Settings = serde_json::from_str(&json).unwrap();
    assert_eq!(back.performance, settings.performance);
    assert!(back.unknown.is_empty());
}

#[test]
fn performance_peeks_the_gpu_choice_before_startup() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    assert_eq!(
        peek_startup(&path).performance,
        PerformanceSettings::default()
    );

    let mut settings = Settings::default();
    settings.performance.gpu_adapter = Some("GPU B".into());
    save_json(&path, &settings).unwrap();
    assert_eq!(
        peek_startup(&path).performance.gpu_adapter.as_deref(),
        Some("GPU B")
    );

    fs::write(&path, "{not json").unwrap();
    assert_eq!(
        peek_startup(&path).performance,
        PerformanceSettings::default()
    );
}

#[test]
fn speech_defaults_migrate_and_activation_is_not_persisted() {
    let mut settings: Settings = serde_json::from_str("{}").unwrap();
    assert_eq!(settings.speech.mode, SpeechMode::Manual);
    assert_eq!(settings.speech.backend, SpeechBackend::Auto);
    assert_eq!(settings.speech.silence_seconds, 3);
    settings.speech.silence_seconds = 999;
    settings.speech.language = Some("invalid/path".into());
    settings.sanitize();
    assert_eq!(settings.speech.silence_seconds, 10);
    assert_eq!(settings.speech.language, None);
    settings.speech.silence_seconds = 0;
    settings.sanitize();
    assert_eq!(settings.speech.silence_seconds, 1);
    let value = serde_json::to_value(&settings).unwrap();
    assert!(value["speech"].get("active").is_none());
    settings.speech.mode = SpeechMode::Auto;
    settings.speech.language = Some("ja-JP".into());
    assert_eq!(
        serde_json::from_value::<Settings>(serde_json::to_value(&settings).unwrap()).unwrap(),
        settings
    );
}

#[test]
fn tts_is_off_by_default_and_older_files_load_without_it() {
    let mut settings: Settings =
        serde_json::from_str(r#"{"general":{"characters":[{"name":"Nana"}]}}"#).unwrap();
    assert_eq!(settings.tts, TtsSettings::default());
    assert!(!settings.tts.enabled && !settings.tts.chat);
    assert_eq!((settings.tts.rate, settings.tts.volume), (1.0, 1.0));
    assert_eq!(settings.general.characters[0].voice, None);
    // An older file's characters get their ids once.
    assert!(settings.sanitize());
    assert_eq!(settings.general.characters[0].id, "c1");
    assert!(!settings.sanitize());

    settings.tts.rate = 9.0;
    settings.tts.volume = f32::NAN;
    settings.tts.voice = Some(String::new());
    settings.general.characters[0].voice = Some("x".repeat(600));
    settings.sanitize();
    assert_eq!(settings.tts.rate, TTS_RATE.1);
    assert_eq!(settings.tts.volume, 1.0);
    assert_eq!(settings.tts.voice, None);
    assert_eq!(settings.general.characters[0].voice, None);

    settings.tts.enabled = true;
    settings.general.characters[0].voice = Some("com.apple.voice.compact.ja-JP.Kyoko".into());
    let value = serde_json::to_value(&settings).unwrap();
    settings.schema = SETTINGS_SCHEMA;
    assert_eq!(serde_json::from_value::<Settings>(value).unwrap(), settings);
}

#[test]
fn character_voices_stay_with_their_character_and_tts_stays_global() {
    let mut s = Settings::default();
    s.general.characters[0].voice = Some("narrator".into());
    s.general.characters.push(Character {
        name: "Singer".into(),
        voice: Some("singer".into()),
        ..Character::default()
    });
    s.sanitize();
    s.set_character_own(1, true);
    s.tts.enabled = true;
    let before = s.clone();
    s.select_character(1);
    assert_eq!(
        s.general.active_character().voice.as_deref(),
        Some("singer")
    );
    assert_eq!(s.tts, before.tts);
    s.select_character(0);
    assert_eq!(
        s.general.active_character().voice.as_deref(),
        Some("narrator")
    );
}

#[test]
fn only_the_send_key_takes_enter_and_ctrl_enter() {
    let meta = |key: &str| Hotkey {
        meta: true,
        ..Hotkey::bare(key)
    };
    for chord in [
        Hotkey::bare("Enter"),
        Hotkey::ctrl("Enter"),
        meta("Enter"),
        Hotkey::bare("NumpadEnter"),
    ] {
        assert_eq!(InputKey::Send.refusal(&chord), None, "{chord:?}");
        for key in InputKey::ALL.into_iter().filter(|k| *k != InputKey::Send) {
            assert_eq!(
                key.refusal(&chord),
                Some(Refusal::SendOnly),
                "{key:?} {chord:?}"
            );
        }
        assert_eq!(chord.refusal_global(false), Some(Refusal::SendOnly));
    }
    // Shift+Enter and Alt+Enter are anyone's.
    let alt_enter = Hotkey {
        alt: true,
        ..Hotkey::bare("Enter")
    };
    for chord in [Hotkey::shift("Enter"), alt_enter] {
        assert_eq!(InputKey::Newline.refusal(&chord), None, "{chord:?}");
    }
}

#[test]
fn chords_the_system_or_editor_owns_are_refused() {
    let alt = |key: &str| Hotkey {
        alt: true,
        ..Hotkey::bare(key)
    };
    let ctrl_alt = |key: &str| Hotkey {
        ctrl: true,
        ..alt(key)
    };
    // Shift alone still types: system-wide and locally it would interfere with typing.
    assert_eq!(
        Hotkey::shift("KeyA").refusal_global(false),
        Some(Refusal::Types)
    );
    assert_eq!(
        InputKey::Hide.refusal(&Hotkey::shift("KeyA")),
        Some(Refusal::Types)
    );
    assert_eq!(
        Hotkey::bare("Unidentified").refusal_global(false),
        Some(Refusal::Types)
    );
    assert_eq!(
        InputKey::Hide.refusal(&Hotkey::bare("Unidentified")),
        Some(Refusal::Types)
    );
    assert_eq!(Hotkey::shift("F8").refusal_global(false), None);
    // Function, navigation cluster, media and browser single keys are safe both globally and locally.
    for key in [
        "F1",
        "F12",
        "F13",
        "F24",
        "PrintScreen",
        "ScrollLock",
        "Pause",
        "Insert",
        "Home",
        "End",
        "PageUp",
        "PageDown",
        "NumLock",
        "ContextMenu",
        "Help",
        "MediaPlayPause",
        "MediaStop",
        "MediaTrackNext",
        "MediaTrackPrevious",
        "MediaSelect",
        "AudioVolumeMute",
        "AudioVolumeDown",
        "AudioVolumeUp",
        "BrowserBack",
        "BrowserForward",
        "BrowserRefresh",
        "BrowserStop",
        "BrowserSearch",
        "BrowserFavorites",
        "BrowserHome",
        "LaunchMail",
        "LaunchApp1",
        "LaunchApp2",
    ] {
        let bare = Hotkey::bare(key);
        assert_eq!(bare.refusal_global(false), None, "global {key}");
        assert_eq!(InputKey::Hide.refusal(&bare), None, "local {key}");
        assert_eq!(
            Hotkey::shift(key).refusal_global(false),
            None,
            "global Shift+{key}"
        );
        assert_eq!(
            InputKey::Hide.refusal(&Hotkey::shift(key)),
            None,
            "local Shift+{key}"
        );
    }
    for chord in [
        Hotkey::ctrl("KeyC"),
        Hotkey::ctrl("KeyV"),
        Hotkey::ctrl("KeyZ"),
        Hotkey::ctrl("KeyA"),
        alt("F4"),
        alt("Tab"),
        Hotkey::ctrl("Space"),
        Hotkey::ctrl("ArrowLeft"),
        Hotkey::ctrl("Backspace"),
    ] {
        assert_eq!(
            chord.refusal_global(false),
            Some(Refusal::Reserved),
            "{chord:?}"
        );
        assert_eq!(
            InputKey::Reply.refusal(&chord),
            Some(Refusal::Reserved),
            "{chord:?}"
        );
    }
    // Caret keys and Tab stay the editor's inside the input window.
    for chord in [
        Hotkey::bare("ArrowLeft"),
        Hotkey::bare("Delete"),
        Hotkey::bare("Tab"),
        Hotkey::shift("Tab"),
        ctrl_alt("ArrowLeft"),
    ] {
        assert_eq!(
            InputKey::Hide.refusal(&chord),
            Some(Refusal::Reserved),
            "{chord:?}"
        );
    }
    assert_eq!(ctrl_alt("ArrowLeft").refusal_global(false), None);
    assert_eq!(Hotkey::ctrl("KeyB").refusal_global(false), None);
    assert_eq!(InputKey::Hide.refusal(&Hotkey::bare("Escape")), None);
    assert_eq!(InputKey::ChatPrev.refusal(&alt("ArrowUp")), None);
}

#[test]
fn sanitize_hands_enter_back_to_the_send_key() {
    let mut s = Settings::default();
    s.hotkeys.input.send = Some(Hotkey::ctrl("Enter"));
    s.hotkeys.input.newline = Some(Hotkey::bare("Enter"));
    s.hotkeys.input.reply = Some(Hotkey::ctrl("Enter"));
    s.hotkeys.summon = Some(Hotkey::ctrl("Enter"));
    assert!(s.sanitize());
    let input = &s.hotkeys.input;
    assert_eq!(input.send, Some(Hotkey::ctrl("Enter")));
    assert_eq!(input.newline, Some(Hotkey::shift("Enter")));
    assert_eq!(input.reply, InputKey::Reply.default_binding());
    assert_eq!(s.hotkeys.summon, None);
    // A default another key now holds is not handed out twice.
    let mut s = Settings::default();
    s.hotkeys.input.hide = Some(Hotkey::shift("Enter"));
    s.hotkeys.input.newline = Some(Hotkey::bare("Enter"));
    s.sanitize();
    assert_eq!(s.hotkeys.input.newline, None);
    assert!(!s.sanitize());
}

#[test]
fn characters_switch_wrap_and_keep_the_last_one() {
    let mut s = Settings::default();
    for name in ["A", "B", "C"] {
        s.general.characters.push(Character {
            name: name.into(),
            ..Character::default()
        });
    }
    s.general.characters.remove(0);
    s.sanitize();
    s.select_character(2);
    assert_eq!(s.general.active_character().name, "C");
    s.cycle_character(1);
    assert_eq!(s.general.active_character().name, "A");
    s.cycle_character(-1);
    assert_eq!(s.general.active_character().name, "C");
    s.select_character(9);
    assert_eq!(s.general.character, 2);
    // The active character moves and survives removals before it.
    s.general.move_character(2, -1);
    let g = &s.general;
    assert_eq!((g.character, g.active_character().name.as_str()), (1, "C"));
    s.remove_character(0);
    assert_eq!(s.general.active_character().name, "C");
    s.remove_character(0);
    assert_eq!(s.general.active_character().name, "B");
    s.remove_character(0);
    assert_eq!(s.general.characters.len(), 1, "the last character stays");
    // A hand-edited file cannot leave the list empty or point past it.
    let mut s = Settings::default();
    s.general.characters.clear();
    s.general.character = 4;
    s.sanitize();
    assert_eq!(s.general.characters.len(), 1);
    assert_eq!(s.general.character, 0);
}

#[test]
fn the_active_character_survives_a_restart() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("settings.json");
    let mut s = Settings::default();
    s.general.characters.push(Character {
        name: "Two".into(),
        color: Some(nanatype_model::Rgba8::rgb(255, 0, 0)),
        hotkey: Some(Hotkey::ctrl("Digit2")),
        ..Character::default()
    });
    s.select_character(1);
    s.sanitize();
    save_json(&path, &s).unwrap();
    let loaded = load_settings(&path);
    assert!(matches!(loaded.note, LoadNote::Loaded));
    assert_eq!(loaded.value, s);
    assert_eq!(loaded.value.general.active_character().name, "Two");
}

/// Settings that touch every kind of section an export or profile handles.
fn busy_settings() -> Settings {
    let mut s = Settings::default();
    s.general.locale = Some("ja-JP".into());
    s.general.characters[0].name = "Nana".into();
    s.playback.speed_scale = 1.5;
    s.sound.master = 0.4;
    s.sound.device = Some("Speakers".into());
    s.skin.id = "nanatype.night".into();
    s.overlays.display.always_on_top = false;
    s.hotkeys.summon = Some(Hotkey::ctrl("KeyJ"));
    s.integrations.twitch.channel = "nana".into();
    s.general.proxy = "http://user:pass@proxy.example:8080/".into();
    s.assets.phrases.push(QuickPhrase {
        label: "hi".into(),
        markup: "hello".into(),
        send: false,
        hotkey: None,
    });
    s.sanitize();
    s
}

#[test]
fn export_then_import_round_trips_without_credentials() {
    let s = busy_settings();
    let exported = export(&s, "1.0", 7);
    let text = serde_json::to_string(&exported.envelope).unwrap();
    assert!(!text.contains("user:pass"), "proxy credentials stay behind");
    assert!(text.contains(r#""app":"NanaType""#));
    assert!(
        exported.envelope.settings["integrations"]["vts"]
            .get("token")
            .is_none()
    );
    assert!(
        exported.envelope.settings["integrations"]["nanalive"]
            .get("token")
            .is_none()
    );

    let incoming = parse_import(&text).unwrap();
    assert_eq!(incoming.exported_at, Some(7));
    // Onto a fresh install: everything travels but this computer's devices.
    let other = Settings::default();
    let merged = incoming
        .apply(&other, ImportMode::Replace)
        .unwrap()
        .settings;
    assert_eq!(merged.playback, s.playback);
    assert_eq!(merged.skin, s.skin);
    assert_eq!(merged.hotkeys, s.hotkeys);
    assert_eq!(merged.general.locale, s.general.locale);
    assert_eq!(merged.integrations.twitch.channel, "nana");
    assert_eq!(merged.sound.device, None);
    assert_eq!(merged.general.proxy, "http://proxy.example:8080/");
    // Back onto itself, nothing changes.
    let mut same = s.clone();
    same.general.proxy = "http://proxy.example:8080/".into();
    for mode in [ImportMode::Replace, ImportMode::Merge] {
        assert_eq!(incoming.apply(&s, mode).unwrap().settings, same, "{mode:?}");
    }
    assert_eq!(changed_sections(&s, &same), vec!["general"]);
}

#[test]
fn exports_carry_everything_but_what_fits_only_this_computer() {
    let mut s = busy_settings();
    s.assets.sticker_dirs = vec!["D:/stickers".into()];
    s.hotkeys.profiles = vec![ProfileHotkey {
        id: "p1".into(),
        name: "Mine".into(),
        hotkey: Some(Hotkey::bare("F2")),
    }];
    let envelope = export(&s, "1.0", 1).envelope;
    assert_eq!(envelope.includes, ExportOptions::default());
    assert!(envelope.includes.integrations && envelope.includes.avatars);
    assert!(envelope.geometry.is_none(), "window positions stay");
    assert_eq!(
        envelope.settings["integrations"]["twitch"]["channel"],
        "nana"
    );
    assert!(envelope.settings.pointer("/assets/sticker_dirs").is_none());
    assert!(envelope.settings.pointer("/hotkeys/profiles").is_none());
    assert!(envelope.settings.pointer("/sound/device").is_none());

    // This install's folders and profile hotkeys stay through an import.
    let incoming = parse_import(&serde_json::to_string(&envelope).unwrap()).unwrap();
    let mut here = Settings::default();
    here.assets.sticker_dirs = vec!["E:/mine".into()];
    for mode in [ImportMode::Replace, ImportMode::Merge] {
        let next = incoming.apply(&here, mode).unwrap().settings;
        assert_eq!(
            next.assets.sticker_dirs, here.assets.sticker_dirs,
            "{mode:?}"
        );
        assert!(next.hotkeys.profiles.is_empty(), "{mode:?}");
    }
}

#[test]
fn an_earlier_file_without_integrations_keeps_these() {
    let s = busy_settings();
    let mut envelope = export(&s, "0.9", 1).envelope;
    envelope
        .settings
        .as_object_mut()
        .unwrap()
        .remove("integrations");
    envelope.includes.integrations = false;
    envelope.includes.window_positions = true;
    let geometry = GeometryStore::default();
    envelope.geometry = Some(geometry.clone());
    let incoming = parse_import(&serde_json::to_string(&envelope).unwrap()).unwrap();
    assert_eq!(incoming.geometry, Some(geometry));
    let mut here = Settings::default();
    here.integrations.twitch.channel = "mine".into();
    let merged = incoming.apply(&here, ImportMode::Replace).unwrap().settings;
    assert_eq!(
        merged.integrations, here.integrations,
        "kept when not carried"
    );
    assert_eq!(merged.playback, s.playback);
}

#[test]
fn merge_keeps_what_the_file_lacks_and_joins_characters_and_phrases() {
    let phrase = |label: &str, markup: &str| QuickPhrase {
        label: label.into(),
        markup: markup.into(),
        send: false,
        hotkey: None,
    };
    let character = |name: &str, voice: Option<&str>| Character {
        name: name.into(),
        voice: voice.map(Into::into),
        ..Character::default()
    };
    let mut theirs = Settings::default();
    theirs.general.characters = vec![character("Nana", Some("v2")), character("Kai", None)];
    theirs.general.character = 1;
    theirs.assets.phrases = vec![phrase("hi", "hello!"), phrase("bye", "bye")];
    theirs.playback.speed_scale = 1.5;
    let mut envelope = export(&theirs, "1.0", 1).envelope;
    // A section the file does not carry.
    envelope.settings.as_object_mut().unwrap().remove("sound");

    let mut here = Settings::default();
    here.general.characters = vec![character("Mio", None), character("Nana", Some("v1"))];
    here.general.character = 0;
    here.assets.phrases = vec![phrase("hi", "hey"), phrase("gg", "good game")];
    here.sound.master = 0.3;
    let incoming = parse_import(&serde_json::to_string(&envelope).unwrap()).unwrap();

    let merged = incoming.apply(&here, ImportMode::Merge).unwrap();
    let names: Vec<_> = merged
        .settings
        .general
        .characters
        .iter()
        .map(|c| c.name.as_str())
        .collect();
    assert_eq!(names, ["Mio", "Nana", "Kai"]);
    assert_eq!(
        merged.settings.general.characters[1].voice.as_deref(),
        Some("v2")
    );
    assert_eq!(merged.settings.general.character, 0, "the active one stays");
    let phrases: Vec<_> = merged
        .settings
        .assets
        .phrases
        .iter()
        .map(|p| (p.label.as_str(), p.markup.as_str()))
        .collect();
    assert_eq!(
        phrases,
        [("hi", "hello!"), ("gg", "good game"), ("bye", "bye")]
    );
    assert_eq!(merged.settings.playback.speed_scale, 1.5);
    assert_eq!(merged.settings.sound.master, 0.3, "not in the file: kept");

    let replaced = incoming.apply(&here, ImportMode::Replace).unwrap().settings;
    let who = |s: &Settings| -> Vec<(String, Option<String>)> {
        s.general
            .characters
            .iter()
            .map(|c| (c.name.clone(), c.voice.clone()))
            .collect()
    };
    assert_eq!(who(&replaced), who(&theirs));
    assert_eq!(replaced.general.character, 1);
    assert_eq!(replaced.assets.phrases, theirs.assets.phrases);
    assert_eq!(
        replaced.sound,
        SoundSettings::default(),
        "not in the file: default"
    );
}

#[test]
fn merge_preserves_distinct_own_character_looks_and_updates_matching_owner() {
    let mut theirs = Settings::default();
    theirs.general.characters = vec![
        Character {
            name: "Nana".into(),
            own: true,
            ..Character::default()
        },
        Character {
            name: "Kai".into(),
            own: true,
            ..Character::default()
        },
    ];
    theirs.general.character = 0;
    theirs.sanitize();
    theirs.skin.id = "nanatype.ink".into();
    theirs.select_character(1);
    theirs.skin.id = "nanatype.gothic".into();
    theirs.playback.speed_scale = 1.6;
    theirs.sanitize();

    let mut here = Settings::default();
    here.general.characters = vec![Character {
        name: "Mio".into(),
        own: true,
        ..Character::default()
    }];
    here.general.character = 0;
    here.skin.id = "nanatype.halo".into();
    here.playback.speed_scale = 1.0;
    here.sanitize();

    let incoming =
        parse_import(&serde_json::to_string(&export(&theirs, "1.0", 1).envelope).unwrap()).unwrap();
    let mut merged = incoming.apply(&here, ImportMode::Merge).unwrap().settings;
    assert_eq!(merged.general.characters[0].name, "Mio");
    assert_eq!(merged.skin.id, "nanatype.halo");
    assert_eq!(merged.playback.speed_scale, 1.0);

    // Switching to incoming characters applies each one's exported look.
    merged.select_character(1);
    assert_eq!(merged.general.active_character().name, "Nana");
    assert_eq!(merged.skin.id, "nanatype.ink");
    merged.select_character(2);
    assert_eq!(merged.general.active_character().name, "Kai");
    assert_eq!(merged.skin.id, "nanatype.gothic");
    assert_eq!(merged.playback.speed_scale, 1.6);
    merged.select_character(0);
    assert_eq!(merged.skin.id, "nanatype.halo");

    // Same-name owner in import updates the matching character's look.
    let mut same_name = Settings::default();
    same_name.general.characters[0].name = "Mio".into();
    same_name.general.characters[0].own = true;
    same_name.skin.id = "nanatype.sakura".into();
    same_name.sanitize();
    let incoming_same =
        parse_import(&serde_json::to_string(&export(&same_name, "1.0", 1).envelope).unwrap())
            .unwrap();
    let merged_same = incoming_same
        .apply(&here, ImportMode::Merge)
        .unwrap()
        .settings;
    assert_eq!(merged_same.general.characters[0].name, "Mio");
    assert_eq!(merged_same.skin.id, "nanatype.sakura");
}

#[test]
fn merged_avatars_land_on_their_characters() {
    let tmp = tempfile::tempdir().unwrap();
    let avatar = tmp.path().join("kai.png");
    fs::write(&avatar, b"kai").unwrap();
    let mut theirs = Settings::default();
    theirs.general.characters = vec![Character {
        name: "Kai".into(),
        avatar: Some(avatar.display().to_string()),
        ..Character::default()
    }];
    let text = serde_json::to_string(&export(&theirs, "", 1).envelope).unwrap();
    let incoming = parse_import(&text).unwrap();
    let mut here = Settings::default();
    here.general.characters[0].name = "Mio".into();
    let mut applied = incoming.apply(&here, ImportMode::Merge).unwrap();
    let dir = tmp.path().join("avatars");
    assert_eq!(incoming.unpack_avatars(&dir, &mut applied, 9).unwrap(), 1);
    let characters = &applied.settings.general.characters;
    assert_eq!(characters[0].avatar, None);
    assert_eq!(characters[1].name, "Kai");
    assert_eq!(
        fs::read(characters[1].avatar.as_ref().unwrap()).unwrap(),
        b"kai"
    );
}

#[test]
fn avatars_travel_inside_the_export() {
    let tmp = tempfile::tempdir().unwrap();
    let avatar = tmp.path().join("face.png");
    fs::write(&avatar, b"not really a png").unwrap();
    let mut s = Settings::default();
    s.general.characters[0].avatar = Some(avatar.display().to_string());
    s.general.characters.push(Character {
        avatar: Some(tmp.path().join("gone.png").display().to_string()),
        ..Character::default()
    });
    let exported = export(&s, "", 1);
    assert_eq!(exported.missing_avatars, 1);
    let text = serde_json::to_string(&exported.envelope).unwrap();
    let incoming = parse_import(&text).unwrap();
    let mut applied = incoming
        .apply(&Settings::default(), ImportMode::Replace)
        .unwrap();
    let dir = tmp.path().join("avatars");
    assert_eq!(incoming.unpack_avatars(&dir, &mut applied, 9).unwrap(), 1);
    let placed = applied.settings.general.characters[0]
        .avatar
        .clone()
        .unwrap();
    assert!(placed.starts_with(&dir.display().to_string()) && placed.ends_with(".png"));
    assert_eq!(fs::read(placed).unwrap(), b"not really a png");
}

#[test]
fn older_and_newer_imports_are_refused() {
    let v9 = r#"{"app":"NanaType","format":1,"schema":9,"settings":
        {"schema":9,"skin":{"chrome":"dark"},"general":{"characters":[{"name":"Old"}],"onboarding_done":true}}}"#;
    assert_eq!(parse_import(v9).unwrap_err(), ImportError::TooOld(9));
    let too_bare = parse_import(r#"{"theme":"night","speaker_name":"Zero"}"#);
    assert_eq!(
        too_bare.unwrap_err(),
        ImportError::NotSettings,
        "too bare to tell"
    );

    let newer = format!(
        r#"{{"app":"NanaType","format":1,"schema":{n},"settings":{{"schema":{n}}}}}"#,
        n = SETTINGS_SCHEMA + 1
    );
    assert_eq!(
        parse_import(&newer).unwrap_err(),
        ImportError::TooNew(SETTINGS_SCHEMA + 1)
    );
    let format = r#"{"app":"NanaType","format":99,"schema":1,"settings":{}}"#;
    assert_eq!(
        parse_import(format).unwrap_err(),
        ImportError::FormatTooNew(99)
    );
    assert_eq!(
        parse_import(r#"{"app":"Other","settings":{}}"#).unwrap_err(),
        ImportError::NotSettings
    );
    assert!(matches!(
        parse_import("not json"),
        Err(ImportError::Unreadable(_))
    ));
}

#[test]
fn reset_keeps_language_onboarding_and_crash_seen() {
    let mut s = busy_settings();
    s.general.onboarding_done = true;
    s.diagnostics.crash_seen = 99;
    let reset = s.reset_from();
    assert_eq!(reset.general.locale.as_deref(), Some("ja-JP"));
    assert!(reset.general.onboarding_done);
    assert_eq!(reset.diagnostics.crash_seen, 99);
    let mut expected = Settings::default();
    expected.general.locale = s.general.locale.clone();
    expected.general.onboarding_done = true;
    expected.diagnostics.crash_seen = 99;
    assert_eq!(reset, expected);
}

#[test]
fn switching_characters_brings_their_own_look_only() {
    let mut s = busy_settings();
    s.sanitize();
    let base = s.clone();
    s.general.characters.push(Character {
        name: "Utaite".into(),
        ..Character::default()
    });
    s.sanitize();
    let singer = s.general.characters.len() - 1;
    // A look of its own starts as a copy of the one in use.
    s.set_character_own(singer, true);
    s.select_character(singer);
    assert_eq!(s.skin, base.skin);
    s.skin.id = "nanatype.parchment".into();
    s.playback.speed_scale = 0.5;
    s.sound.master = 0.9;
    s.assets.phrases.clear();
    // Global settings change under either look.
    s.hotkeys.summon = Some(Hotkey::ctrl("KeyK"));
    s.general.locale = Some("en-US".into());
    s.sound.device = Some("Headset".into());
    s.history.archive.keep_days = 3;
    s.accessibility.chrome = ChromeMode::Dark;
    let singing = s.clone();

    s.select_character(0);
    assert_eq!(s.skin.id, base.skin.id);
    assert_eq!(s.playback, base.playback);
    assert_eq!(s.assets.phrases, base.assets.phrases);
    assert_eq!(s.hotkeys, singing.hotkeys);
    assert_eq!(s.general.locale, singing.general.locale);
    assert_eq!(s.sound.device, singing.sound.device);
    assert_eq!(s.history, singing.history);
    assert_eq!(s.accessibility, singing.accessibility);
    assert_eq!(
        changed_sections(&singing, &s),
        vec!["general", "playback", "sound", "skin", "assets"]
    );
    s.select_character(singer);
    assert_eq!(s.skin.id, "nanatype.parchment");
    assert_eq!(s.sound.device.as_deref(), Some("Headset"));
    // Settings round-trip with the stored look.
    s.sanitize();
    let back: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
    assert_eq!(back, s);

    // A character without a look of its own keeps the one in use.
    s.general.characters.push(Character {
        name: "Guest".into(),
        ..Character::default()
    });
    s.sanitize();
    let owner = s.general.look.clone();
    s.select_character(s.general.characters.len() - 1);
    assert_eq!(s.skin.id, "nanatype.parchment");
    assert_eq!(s.general.look, owner);
    // The last character with a look of its own keeps it.
    s.set_character_own(0, false);
    s.set_character_own(singer, false);
    assert_eq!(s.general.characters.iter().filter(|c| c.own).count(), 1);
}

#[test]
fn old_profiles_load_from_their_folder() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join(PROFILE_DIR);
    fs::create_dir_all(&dir).unwrap();
    let file = |name: &str, settings: &Settings| serde_json::json!({ "name": name, "saved_at": 1, "settings": settings });
    save_json(&dir.join("pa.json"), &file("杂谈", &busy_settings())).unwrap();
    save_json(&dir.join("pb.json"), &file("歌回", &Settings::default())).unwrap();
    fs::write(dir.join("broken.json"), "{").unwrap();
    fs::write(dir.join("Bad Name.json"), "{}").unwrap();
    let mut newer = file("新", &Settings::default());
    newer["settings"]["schema"] = (SETTINGS_SCHEMA + 1).into();
    save_json(&dir.join("pnew.json"), &newer).unwrap();
    let (profiles, skipped) = load_profiles(&dir);
    let names: Vec<&str> = profiles.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["杂谈", "歌回"]);
    assert_eq!(profiles[0].id, "pa");
    assert_eq!(skipped.len(), 2, "{skipped:?}");
}

#[test]
fn profiles_move_into_the_characters_once() {
    let mut s = Settings::default();
    s.general.characters[0].name = "A".into();
    s.general.characters.push(Character {
        name: "B".into(),
        ..Character::default()
    });
    s.general.profile = Some("pa".into());
    let one = Hotkey::ctrl("Digit1");
    let two = Hotkey::ctrl("Digit2");
    let next = Hotkey::ctrl("KeyN");
    s.hotkeys.profiles = vec![
        ProfileHotkey {
            id: "pa".into(),
            name: "杂谈".into(),
            hotkey: Some(one.clone()),
        },
        ProfileHotkey {
            id: "pb".into(),
            name: "歌回".into(),
            hotkey: Some(two.clone()),
        },
    ];
    s.hotkeys.next_profile = Some(next.clone());
    for (scene, profile) in [("Sing", "pb"), ("Talk", "pa"), ("Gone", "px")] {
        s.output.obs.scene_characters.push(SceneCharacter {
            scene: scene.into(),
            profile: profile.into(),
            ..Default::default()
        });
    }
    s.sanitize();
    assert!(has_legacy_profiles(&s));
    let talking = s.skin.clone();

    let mut singing = Settings::default();
    singing.general.characters = vec![
        Character {
            name: "A".into(),
            voice: Some("singer".into()),
            ..Character::default()
        },
        Character {
            name: "C".into(),
            ..Character::default()
        },
    ];
    singing.skin.id = "nanatype.parchment".into();
    let profiles = [
        Profile {
            id: "pa".into(),
            name: "杂谈".into(),
            settings: serde_json::to_value(&s).unwrap(),
        },
        Profile {
            id: "pb".into(),
            name: "歌回".into(),
            settings: serde_json::to_value(&singing).unwrap(),
        },
    ];
    migrate_profiles(&mut s, &profiles);

    let names: Vec<&str> = s
        .general
        .characters
        .iter()
        .map(|c| c.name.as_str())
        .collect();
    assert_eq!(names, ["A", "B", "C", "A · 歌回"]);
    let own: Vec<bool> = s.general.characters.iter().map(|c| c.own).collect();
    assert_eq!(own, [true, false, false, true]);
    let a = s.general.characters[0].id.clone();
    let sing = s.general.characters[3].id.clone();
    assert_eq!(s.general.look.as_deref(), Some(a.as_str()));
    assert_eq!(s.general.characters[0].hotkey.as_ref(), Some(&one));
    assert_eq!(s.general.characters[3].hotkey.as_ref(), Some(&two));
    assert_eq!(s.general.characters[3].voice.as_deref(), Some("singer"));
    assert_eq!(s.hotkeys.next_character.as_ref(), Some(&next));
    let rules: Vec<&str> = s
        .output
        .obs
        .scene_characters
        .iter()
        .map(|r| r.character.as_str())
        .collect();
    assert_eq!(rules, [sing.as_str(), a.as_str(), ""]);
    assert!(!has_legacy_profiles(&s));
    let raw = serde_json::to_value(&s).unwrap();
    assert!(raw.pointer("/general/profile").is_none());
    assert!(raw.pointer("/hotkeys/profiles").is_none());

    s.select_character(3);
    assert_eq!(s.skin.id, "nanatype.parchment");
    s.select_character(0);
    assert_eq!(s.skin, talking);
}

#[test]
fn separate_danmaku_defaults_sanitize_and_toggle_lock() {
    let mut s = Settings::default();
    assert!(!s.history.chat.separate);
    assert_eq!(s.output.danmaku.name, "NanaType Danmaku");
    assert!(!s.output.danmaku.enabled);
    assert_eq!(s.overlays.danmaku.lock, Lock::Interactive);

    s.history.chat.separate = true;

    s.overlays.danmaku.size = Some([10.0, 99999.0]);
    s.output.danmaku.name = "   ".into();
    s.output.danmaku.size = Some([3840, 2160]);
    assert!(s.sanitize());
    assert_eq!(s.overlays.danmaku.size, Some([160.0, 8192.0]));
    assert_eq!(s.output.danmaku.name, "NanaType Danmaku");
    assert_eq!(s.output.danmaku.size, Some([1920, 1080]));

    s.overlays.toggle_lock();
    assert_eq!(s.overlays.display.lock, Lock::Locked);
    assert_eq!(s.overlays.history.lock, Lock::Locked);
    assert_eq!(s.overlays.danmaku.lock, Lock::Locked);
    assert!(s.overlays.any_locked());
    s.overlays.toggle_lock();
    assert_eq!(s.overlays.danmaku.lock, Lock::Interactive);
    assert!(!s.overlays.any_locked());

    // Locking only history or danmaku makes any_locked() true and toggle_lock() unlocks all.
    s.overlays.history.lock = Lock::Locked;
    assert!(s.overlays.any_locked());
    s.overlays.toggle_lock();
    assert!(!s.overlays.any_locked());
    assert_eq!(s.overlays.display.lock, Lock::Interactive);
    assert_eq!(s.overlays.history.lock, Lock::Interactive);
}

#[test]
fn add_custom_overlay_picks_free_ids_caps_and_shares_lock() {
    let mut s = Settings::default();
    assert!(!s.overlays.any_custom_visible());
    assert_eq!(
        s.overlays.add_custom("nanatype.now_playing").as_deref(),
        Some("scene-1")
    );
    assert_eq!(
        s.overlays.add_custom("nanatype.lyrics").as_deref(),
        Some("scene-2")
    );
    s.overlays.custom.retain(|c| c.id != "scene-1");
    assert_eq!(
        s.overlays.add_custom("nanatype.now_playing").as_deref(),
        Some("scene-1")
    );
    assert!(s.overlays.any_custom_visible());
    assert!(!s.sanitize());

    s.overlays.toggle_lock();
    assert!(
        s.overlays
            .custom
            .iter()
            .all(|c| c.overlay.lock == Lock::Locked)
    );
    s.overlays.toggle_lock();
    assert!(!s.overlays.any_locked());

    while s.overlays.add_custom("nanatype.now_playing").is_some() {}
    assert_eq!(s.overlays.custom.len(), MAX_CUSTOM_OVERLAYS);

    for c in &mut s.overlays.custom {
        c.overlay.visible = false;
    }
    assert!(!s.overlays.any_custom_visible());
}

#[test]
fn default_overlays_keep_input_and_display_visible() {
    for s in [
        Settings::default(),
        serde_json::from_str::<Settings>("{}").unwrap(),
        serde_json::from_str::<Settings>(r#"{"overlays":{}}"#).unwrap(),
    ] {
        assert!(s.input.visible);
        assert!(s.input.chat_open);
        assert_eq!(s.input.folded_controls, 0);
        assert!(s.overlays.display.visible);
        assert!(!s.overlays.history.visible);
        assert!(!s.overlays.danmaku.visible);
    }
    let explicit_empty: Settings = serde_json::from_str(r#"{"overlays":{"display":{}}}"#).unwrap();
    assert!(explicit_empty.input.visible);
    assert!(!explicit_empty.overlays.display.visible);
}

#[test]
fn accessibility_changes_are_reported_by_changed_sections_and_preserved_on_import() {
    let mut imported = Settings::default();
    imported.accessibility.ui_scale = 150;
    imported.accessibility.contrast = ContrastMode::On;
    imported.accessibility.chrome = ChromeMode::Dark;
    let exported = export(&imported, "1.0", 1);
    let text = serde_json::to_string(&exported.envelope).unwrap();
    let incoming = parse_import(&text).unwrap();
    let current = Settings::default();
    let merged = incoming
        .apply(&current, ImportMode::Merge)
        .unwrap()
        .settings;
    assert_eq!(merged.accessibility, imported.accessibility);
    assert_eq!(changed_sections(&current, &merged), vec!["accessibility"]);
}

#[test]
fn profile_part_scales_are_kept_in_range_and_dropped_at_the_skins_size() {
    let mut s = Settings::default();
    let mut p = SkinPersonalization {
        name_scale: Some(9.0),
        decor_scale: Some(1.0),
        ..Default::default()
    };
    assert!(!p.valid());
    s.skin.personalizations.insert("test".into(), p.clone());
    assert!(s.sanitize());
    p = s.skin.personalizations["test"].clone();
    assert!(p.valid());
    assert_eq!(p.name_scale, Some(SKIN_PART_SCALE.1 as f32));
    assert_eq!(p.decor_scale, None);
    // Unset parts are not written out.
    let json = serde_json::to_value(SkinPersonalization::default()).unwrap();
    assert!(json.get("name_visible").is_none());
}

#[test]
fn another_editions_bilibili_source_loads_and_is_written_back() {
    // The Steam edition shares this settings folder and has a source this
    // build lacks: the file must load, not be quarantined, and keep it.
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("settings.json");
    let mut file = serde_json::to_value(Settings::default()).unwrap();
    file["general"]["characters"][0]["name"] = "kept".into();
    file["integrations"]["bilibili"] = serde_json::json!({"enabled": true, "source": "nana"});
    fs::write(&path, file.to_string()).unwrap();

    let loaded = load_settings(&path);
    assert!(matches!(loaded.note, LoadNote::Loaded), "{:?}", loaded.note);
    let s = loaded.value;
    assert_eq!(s.general.characters[0].name, "kept");
    let b = &s.integrations.bilibili;
    assert_eq!(b.source, BilibiliSource::Other("nana".into()));
    // This build reads no chat from it.
    assert!(!s.integrations.blivechat_on() && !s.integrations.laplace_on());
    assert!(!s.integrations.comet_rooms().bilibili);

    save_json(&path, &s).unwrap();
    let saved: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(saved["integrations"]["bilibili"]["source"], "nana");
    // Its own sources still read as before.
    let comet: BilibiliSource = serde_json::from_str(r#""comet""#).unwrap();
    assert_eq!(comet, BilibiliSource::Comet);
}

#[test]
fn history_direction_defaults_to_top_to_bottom_and_round_trips() {
    assert_eq!(
        Settings::default().history.direction,
        HistoryDirection::TopToBottom
    );
    let legacy: Settings = serde_json::from_str(r#"{"history":{"visible_items":10}}"#).unwrap();
    assert_eq!(legacy.history.direction, HistoryDirection::TopToBottom);
    assert_eq!(legacy.history.visible_items, 10);

    for (dir, wire) in [
        (HistoryDirection::TopToBottom, "top_to_bottom"),
        (HistoryDirection::BottomToTop, "bottom_to_top"),
    ] {
        let mut s = Settings::default();
        s.history.direction = dir;
        let json = serde_json::to_value(&s).unwrap();
        assert_eq!(json["history"]["direction"], wire);
        let restored: Settings = serde_json::from_value(json).unwrap();
        assert_eq!(restored.history.direction, dir);
    }
}

#[test]
fn close_action_defaults_to_ask_and_round_trips_and_onboarding_is_five_steps() {
    assert_eq!(ONBOARDING_STEPS, 5);
    let mut s = Settings::default();
    assert_eq!(s.general.close_action, CloseAction::Ask);
    assert!(s.overlays.display.visible);

    s.general.onboarding_step = 5;
    assert!(s.sanitize());
    assert_eq!(s.general.onboarding_step, 0);

    let legacy: Settings = serde_json::from_str(r#"{"general":{"onboarding_done":true}}"#).unwrap();
    assert_eq!(legacy.general.close_action, CloseAction::Ask);
    assert!(legacy.general.onboarding_done);

    for (action, wire) in [
        (CloseAction::Ask, "ask"),
        (CloseAction::MinimizeToTray, "minimize_to_tray"),
        (CloseAction::Quit, "quit"),
    ] {
        let mut cfg = Settings::default();
        cfg.general.close_action = action;
        let json = serde_json::to_value(&cfg).unwrap();
        assert_eq!(json["general"]["close_action"], wire);
        let restored: Settings = serde_json::from_value(json).unwrap();
        assert_eq!(restored.general.close_action, action);
    }
}

#[test]
fn speech_preset_load_and_style_settings_default_and_sanitize() {
    let legacy: Settings =
        serde_json::from_str(r#"{"speech":{"backend":"local","silence_seconds":4}}"#).unwrap();
    assert_eq!(legacy.speech.backend, SpeechBackend::Local);
    assert_eq!(legacy.speech.silence_seconds, 4);
    assert_eq!(legacy.speech.preset, SpeechModelPreset::SenseVoiceInt8);
    assert_eq!(legacy.speech.load_profile, SpeechLoadProfile::Eco);
    assert!(legacy.speech.style.enabled);
    assert!(legacy.speech.style.learn_from_edits);
    assert!(legacy.speech.style.learn_from_history);
    assert!(legacy.speech.style.clean_fillers);
    assert_eq!(legacy.speech.style.strip_trailing_period, None);

    let mut s = Settings::default();
    s.speech.preset = SpeechModelPreset::Qwen3AsrInt8;
    s.speech.load_profile = SpeechLoadProfile::Balanced;
    s.speech.style.custom_hotwords = vec![
        "  NanaType  ".into(),
        "".into(),
        "NanaType".into(),
        "VTube Studio".into(),
    ];
    s.speech.style.custom_replacements = vec![
        (" 同音 ".into(), "同音词".into()),
        ("".into(), "ignored".into()),
        ("same".into(), "same".into()),
        ("同音".into(), "dup".into()),
    ];
    assert!(s.sanitize());
    assert_eq!(
        s.speech.style.custom_hotwords,
        vec!["NanaType".to_string(), "VTube Studio".to_string()]
    );
    assert_eq!(
        s.speech.style.custom_replacements,
        vec![("同音".to_string(), "同音词".to_string())]
    );
    let json = serde_json::to_value(&s).unwrap();
    let restored: Settings = serde_json::from_value(json).unwrap();
    assert_eq!(restored.speech, s.speech);
}

#[test]
fn speech_whisper_base_preset_round_trips_and_legacy_custom_whisper_falls_back() {
    let loaded: Settings =
        serde_json::from_str(r#"{"speech":{"preset":"whisper_base_int8"}}"#).unwrap();
    assert_eq!(loaded.speech.preset, SpeechModelPreset::WhisperBaseInt8);

    let mut s = Settings::default();
    s.speech.preset = SpeechModelPreset::WhisperBaseInt8;
    let json = serde_json::to_value(&s).unwrap();
    assert_eq!(json["speech"]["preset"], "whisper_base_int8");
    let restored: Settings = serde_json::from_value(json).unwrap();
    assert_eq!(restored.speech.preset, SpeechModelPreset::WhisperBaseInt8);

    let legacy: Settings =
        serde_json::from_str(r#"{"speech":{"preset":"custom_whisper"}}"#).unwrap();
    assert_eq!(legacy.speech.preset, SpeechModelPreset::SenseVoiceInt8);
}

#[test]
fn speech_legacy_whisper_falls_back_and_download_network_settings_round_trip() {
    let legacy: Settings = serde_json::from_str(
        r#"{"speech":{"preset":"custom_whisper","model":"/old/ggml-base.bin"}}"#,
    )
    .unwrap();
    assert_eq!(legacy.speech.preset, SpeechModelPreset::SenseVoiceInt8);

    let mut s = Settings::default();
    s.speech.download_source = SpeechDownloadSource::ChinaMirror;
    s.general.proxy = "  socks5://user:secret@127.0.0.1:7890  ".into();
    assert!(s.sanitize());
    assert_eq!(s.general.proxy, "socks5://user:secret@127.0.0.1:7890");

    let json = serde_json::to_value(&s).unwrap();
    let restored: Settings = serde_json::from_value(json).unwrap();
    assert_eq!(
        restored.speech.download_source,
        SpeechDownloadSource::ChinaMirror
    );
    assert_eq!(
        restored.general.proxy,
        "socks5://user:secret@127.0.0.1:7890"
    );

    let exported = export(&s, "0.6.0", 0);
    assert_eq!(
        exported.envelope.settings["general"]["proxy"],
        "socks5://127.0.0.1:7890"
    );
}

#[test]
fn speech_web_backend_text_learning_and_vocab_limit_round_trip() {
    let mut s = Settings::default();
    assert!(s.speech.style.learn_from_text);
    assert_eq!(s.speech.style.max_vocab_size, DEFAULT_SPEECH_VOCAB_LIMIT);

    s.speech.backend = SpeechBackend::Web;
    s.speech.style.learn_from_text = false;
    s.speech.style.max_vocab_size = 5;
    assert!(s.sanitize());
    assert_eq!(s.speech.style.max_vocab_size, MIN_SPEECH_VOCAB_LIMIT);

    s.speech.style.max_vocab_size = 9999;
    assert!(s.sanitize());
    assert_eq!(s.speech.style.max_vocab_size, MAX_SPEECH_VOCAB_LIMIT);

    let json = serde_json::to_value(&s).unwrap();
    assert_eq!(json["speech"]["backend"], "web");
    let restored: Settings = serde_json::from_value(json).unwrap();
    assert_eq!(restored.speech, s.speech);
}

#[test]
fn load_settings_recovers_from_bak_when_primary_is_corrupt() {
    let dir = std::env::temp_dir().join(format!(
        "nanatype-settings-bak-test-{}",
        nanatype_model::unix_millis()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("settings.json");

    let mut s = Settings::default();
    s.skin.id = "nanatype.forest".into();
    save_json(&path, &s).unwrap();
    // Second save creates settings.json.bak from the first valid file.
    s.general.onboarding_done = true;
    save_json(&path, &s).unwrap();

    // Corrupt primary file.
    std::fs::write(&path, "{ invalid json").unwrap();

    let loaded = load_settings(&path);
    assert!(matches!(loaded.note, LoadNote::Quarantined { .. }));
    assert_eq!(loaded.value.skin.id, "nanatype.forest");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn partial_nanalive_json_preserves_nanalive_defaults() {
    let s: Settings =
        serde_json::from_str(r#"{"integrations":{"nanalive":{"enabled":true}}}"#).unwrap();
    assert!(s.integrations.nanalive.enabled);
    assert_eq!(s.integrations.nanalive.port, NANALIVE_PORT);
    assert_eq!(s.integrations.nanalive.mouth_param, "ParamMouthOpenY");
}

#[test]
fn v13_without_lyrics_loads_defaults_and_sanitizes_lyrics_settings() {
    let mut s: Settings = serde_json::from_str(r#"{}"#).unwrap();
    assert!(!s.lyrics.enabled);
    assert_eq!(s.lyrics.pause_hide_secs, 3);
    assert_eq!(s.lyrics.providers, LyricsProvider::ALL);
    assert_eq!(s.output.lyrics.name, "NanaType Lyrics");
    assert!(!s.overlays.lyrics.visible);

    s.lyrics.pause_hide_secs = 999;
    s.lyrics.interlude_gap_ms = 500;
    s.lyrics.providers = vec![
        LyricsProvider::Netease,
        LyricsProvider::Netease,
        LyricsProvider::Lrclib,
    ];
    s.lyrics.blocked_apps = vec![
        "  chrome.exe ".into(),
        "CHROME.EXE".into(),
        "".into(),
        "msedge.exe".into(),
    ];
    s.output.lyrics.name = "   ".into();
    assert!(s.sanitize());
    assert_eq!(s.lyrics.pause_hide_secs, 60);
    assert_eq!(s.lyrics.interlude_gap_ms, 2_000);
    assert_eq!(
        s.lyrics.providers,
        vec![LyricsProvider::Netease, LyricsProvider::Lrclib]
    );
    assert_eq!(
        s.lyrics.blocked_apps,
        vec!["chrome.exe".to_string(), "msedge.exe".to_string()]
    );
    assert_eq!(s.output.lyrics.name, "NanaType Lyrics");

    s.overlays.toggle_lock();
    assert_eq!(s.overlays.lyrics.lock, Lock::Locked);
    assert!(s.overlays.any_locked());
    s.overlays.toggle_lock();
    assert_eq!(s.overlays.lyrics.lock, Lock::Interactive);
}

#[test]
fn force_universal_template_defaults_false_and_round_trips() {
    let legacy_json = serde_json::json!({
        "schema": SETTINGS_SCHEMA,
        "overlays": {
            "lyrics": { "visible": true, "template": "nanatype.now_playing" },
            "custom": [
                { "id": "scene-1", "label": "NP", "template": "nanatype.now_playing", "visible": true }
            ]
        }
    });
    let mut loaded: Settings = serde_json::from_value(legacy_json).unwrap();
    assert!(!loaded.overlays.display.force_universal_template);
    assert!(!loaded.overlays.lyrics.force_universal_template);
    assert!(!loaded.overlays.custom[0].overlay.force_universal_template);

    // Default false is omitted on serialization to keep older JSON compact.
    let serialized = serde_json::to_value(&loaded).unwrap();
    assert!(
        serialized["overlays"]["lyrics"]
            .get("force_universal_template")
            .is_none()
    );

    loaded.overlays.lyrics.force_universal_template = true;
    loaded.overlays.custom[0].overlay.force_universal_template = true;
    assert!(!loaded.sanitize());

    let json = serde_json::to_string(&loaded).unwrap();
    let round_trip: Settings = serde_json::from_str(&json).unwrap();
    assert!(round_trip.overlays.lyrics.force_universal_template);
    assert!(
        round_trip.overlays.custom[0]
            .overlay
            .force_universal_template
    );
    assert!(!round_trip.overlays.display.force_universal_template);
}

#[test]
fn custom_overlay_template_serializes_once_and_round_trips_with_output() {
    let mut s = Settings::default();
    let id = s.overlays.add_custom("nanatype.now_playing").unwrap();
    let custom = s.overlays.custom.iter_mut().find(|c| c.id == id).unwrap();
    custom.label = "  My Scene  ".into();
    custom.overlay.size = Some([10.0, 99999.0]);
    custom.overlay.background = CaptureBackground::Chroma {
        color: nanatype_model::Rgba8::rgb(0, 177, 64),
    };
    let custom_out = SpoutOutput {
        enabled: true,
        name: "  Custom Spout  ".into(),
        obs_source: "OBS Custom".into(),
        size: Some([3840, 2160]),
        ..Default::default()
    };
    s.output.custom.insert(id.clone(), custom_out);
    assert!(s.sanitize());

    let custom = &s.overlays.custom[0];
    assert_eq!(custom.template.as_deref(), Some("nanatype.now_playing"));
    assert_eq!(custom.label, "My Scene");
    assert_eq!(custom.overlay.size, Some([160.0, 8192.0]));
    let sanitized_out = &s.output.custom[&id];
    assert_eq!(sanitized_out.name, "Custom Spout");
    assert_eq!(sanitized_out.size, Some([1920, 1080]));

    let raw = serde_json::to_string(&s).unwrap();
    assert_eq!(
        raw.matches("\"template\"").count(),
        1,
        "SceneOverlayConfig must emit template key once: {raw}"
    );
    let back: Settings = serde_json::from_str(&raw).unwrap();
    assert_eq!(back, s);
}

#[test]
fn removing_custom_overlay_preserves_shared_skin_text() {
    let mut s = Settings::default();
    let id = s.overlays.add_custom("nanatype.now_playing").unwrap();
    s.output.custom.insert(
        id.clone(),
        SpoutOutput {
            enabled: true,
            ..SpoutOutput::default()
        },
    );
    for skin in ["test.one", "test.two"] {
        let mut profile = SkinPersonalization::default();
        profile.surface_mut(SURFACE_DISPLAY).text_size = Some(20.0);
        s.skin.personalizations.insert(skin.into(), profile);
    }

    assert!(s.remove_custom_overlay(&id));
    assert!(!s.output.custom.contains_key(&id));
    for profile in s.skin.personalizations.values() {
        assert_eq!(profile.display().text_size, Some(20.0));
    }

    let reused = s.overlays.add_custom("nanatype.vote").unwrap();
    assert_eq!(reused, id);
}

#[test]
fn legacy_surface_style_moves_to_skin_and_layout_stays_per_component() {
    let loaded: Settings = serde_json::from_str(
        r##"{"skin":{"personalizations":{"a":{"surfaces":{"display":{"font_family":"Consolas","text_size":24,"text_color":"#0a141e"},"custom.scene":{"text_size":30,"line_height":2.0}},"accent":"#040506"}}}}"##,
    )
    .unwrap();
    let profile = &loaded.skin.personalizations["a"];
    assert_eq!(profile.font_family.as_deref(), Some("Consolas"));
    assert_eq!(
        profile.palette.text,
        Some(nanatype_model::Rgba8::rgb(10, 20, 30))
    );
    assert_eq!(
        profile.palette.accent,
        Some(nanatype_model::Rgba8::rgb(4, 5, 6))
    );
    assert_eq!(profile.display().text_size, Some(24.0));
    assert_eq!(profile.surface("custom.scene").text_size, Some(30.0));
    assert_eq!(profile.surface("custom.scene").line_height, Some(2.0));
    let json = serde_json::to_value(profile).unwrap();
    assert!(json["surfaces"]["display"].get("font_family").is_none());
    assert!(json["surfaces"]["display"].get("text_color").is_none());
    assert!(json.get("text_color").is_none());
    assert_eq!(json["palette"]["text"], "#0a141e");
    assert_eq!(json["palette"]["accent"], "#040506");
    assert_eq!(json["surfaces"]["display"]["text_size"], 24.0);
    assert_eq!(json["font_family"], "Consolas");
}

#[test]
fn flat_and_palette_colours_share_the_base_palette() {
    let flat: Settings = serde_json::from_str(
        r##"{"skin":{"personalizations":{"a":{
            "text_color":"#010203","accent":"#040506","box_color":"#070809","name_color":"#0a0b0c"
        }}}}"##,
    )
    .unwrap();
    let p = &flat.skin.personalizations["a"];
    assert_eq!(p.palette.text, Some(nanatype_model::Rgba8::rgb(1, 2, 3)));
    assert_eq!(p.palette.accent, Some(nanatype_model::Rgba8::rgb(4, 5, 6)));
    assert_eq!(p.palette.surface, Some(nanatype_model::Rgba8::rgb(7, 8, 9)));
    assert_eq!(
        p.palette.secondary,
        Some(nanatype_model::Rgba8::rgb(10, 11, 12))
    );

    let current: Settings = serde_json::from_str(
        r##"{"skin":{"personalizations":{"a":{"palette":{
            "text":"#010203","accent":"#040506","surface":"#070809","secondary":"#0a0b0c"
        }}}}}"##,
    )
    .unwrap();
    assert_eq!(
        current.skin.personalizations["a"],
        flat.skin.personalizations["a"]
    );

    // A palette slot wins over a leftover flat field for the same colour.
    let mixed: Settings = serde_json::from_str(
        r##"{"skin":{"personalizations":{"a":{
            "palette":{"text":"#111213"},"text_color":"#010203"
        }}}}"##,
    )
    .unwrap();
    assert_eq!(
        mixed.skin.personalizations["a"].palette.text,
        Some(nanatype_model::Rgba8::rgb(17, 18, 19))
    );
}

#[test]
fn custom_outputs_stay_while_a_look_has_their_overlay_and_malformed_transfer_fails() {
    let mut here = Settings::default();
    let id = here.overlays.add_custom("nanatype.now_playing").unwrap();
    here.output.custom.insert(
        id.clone(),
        SpoutOutput {
            enabled: true,
            name: "Local Custom".into(),
            ..Default::default()
        },
    );
    here.general.characters.push(Character {
        name: "Stage".into(),
        ..Character::default()
    });
    here.sanitize();
    here.set_character_own(1, true);
    here.select_character(1);
    here.overlays.custom.clear();
    here.sanitize();
    assert!(
        here.output.custom.contains_key(&id),
        "another character's look still has the overlay"
    );
    here.select_character(0);
    assert_eq!(
        here.overlays.custom[0].template.as_deref(),
        Some("nanatype.now_playing")
    );
    assert_eq!(
        here.output.custom.get(&id).map(|o| o.name.as_str()),
        Some("Local Custom")
    );
    here.overlays.custom.clear();
    here.sanitize();
    assert!(
        !here.output.custom.contains_key(&id),
        "an output no look has an overlay for is pruned"
    );

    let bad_import = Incoming {
        exported_at: None,
        version: String::new(),
        includes: ExportOptions::default(),
        settings: serde_json::json!({ "sound": 123 }),
        geometry: None,
        avatars: Default::default(),
    };
    assert!(matches!(
        bad_import.apply(&here, ImportMode::Replace),
        Err(ImportError::Unreadable(_))
    ));
}

#[test]
fn changed_sections_covers_lyrics_interaction_text_match_diagnostics_and_performance() {
    let base = Settings::default();

    let mut s = base.clone();
    s.lyrics.enabled = !base.lyrics.enabled;
    assert_eq!(changed_sections(&base, &s), vec!["lyrics"]);

    let mut s = base.clone();
    s.interaction.counter_value += 1;
    assert_eq!(changed_sections(&base, &s), vec!["interaction"]);

    let mut s = base.clone();
    s.text_match.enabled = !base.text_match.enabled;
    assert_eq!(changed_sections(&base, &s), vec!["text_match"]);

    let mut s = base.clone();
    s.diagnostics.verbose = !base.diagnostics.verbose;
    assert_eq!(changed_sections(&base, &s), vec!["diagnostics"]);

    let mut s = base.clone();
    s.performance.gpu_high = !base.performance.gpu_high;
    assert_eq!(changed_sections(&base, &s), vec!["performance"]);

    let mut s = base.clone();
    s.plugin_approvals.insert(
        "acme.plugin".into(),
        PluginApproval {
            digest: "a".repeat(64),
            trusted_source: true,
            policy: PLUGIN_CONSENT_POLICY,
        },
    );
    assert_eq!(changed_sections(&base, &s), vec!["plugin_approvals"]);
}

#[test]
fn parse_import_rejects_mismatched_envelope_schema_even_when_inner_settings_omits_schema() {
    let older = serde_json::json!({
        "app": EXPORT_APP,
        "format": EXPORT_FORMAT,
        "schema": SETTINGS_SCHEMA - 1,
        "settings": { "general": {} }
    })
    .to_string();
    assert_eq!(
        parse_import(&older).unwrap_err(),
        ImportError::TooOld(SETTINGS_SCHEMA - 1)
    );

    let newer = serde_json::json!({
        "app": EXPORT_APP,
        "format": EXPORT_FORMAT,
        "schema": SETTINGS_SCHEMA + 1,
        "settings": { "general": {} }
    })
    .to_string();
    assert_eq!(
        parse_import(&newer).unwrap_err(),
        ImportError::TooNew(SETTINGS_SCHEMA + 1)
    );
}

#[test]
fn valid_template_id_checks_builtin_dotted_and_external_package_ids() {
    use crate::schema::valid_template_id;

    for ok in [
        "nanatype.clock",
        "nanatype.now_playing",
        "custom_card",
        "com.example.pack/clock",
        "author-1_skin/custom.card",
        "a1/b2-c_3",
    ] {
        assert!(valid_template_id(ok), "expected valid template id: {ok}");
    }

    for bad in [
        "",
        ".leading",
        "trailing.",
        "a..b",
        "Upper.Case",
        "/clock",
        "pkg/",
        "pkg/a/b",
        "-bad/clock",
        "_bad/clock",
        "pkg./clock",
        "pkg..id/clock",
        "com.example.pack/Upper",
        "com.example.pack/a..b",
    ] {
        assert!(
            !valid_template_id(bad),
            "expected invalid template id: {bad}"
        );
    }

    let mut s = Settings::default();
    s.overlays.display.template = Some("-bad/clock".into());
    s.overlays.lyrics.template = Some("com.example.pack/lyrics.v2".into());
    s.overlays.custom.push(SceneOverlayConfig {
        id: "scene-1".into(),
        label: "Valid".into(),
        overlay: OverlaySettings {
            window: OverlayWindowConfig::default(),
            template: Some("com.example.pack/clock".into()),
        },
    });
    s.overlays.custom.push(SceneOverlayConfig {
        id: "scene-2".into(),
        label: "Bad".into(),
        overlay: OverlaySettings {
            window: OverlayWindowConfig::default(),
            template: Some("-bad/clock".into()),
        },
    });
    assert!(s.sanitize_overlays());
    assert_eq!(s.overlays.display.template, None);
    assert_eq!(
        s.overlays.lyrics.template.as_deref(),
        Some("com.example.pack/lyrics.v2")
    );
    assert_eq!(s.overlays.custom.len(), 1);
    assert_eq!(s.overlays.custom[0].id, "scene-1");
}

#[test]
fn output_sanitize_fills_display_and_history_names_and_prunes_orphan_custom() {
    let mut s = Settings::default();
    s.output.display.name = "   ".into();
    s.output.history.name = "".into();
    s.output.danmaku.name = "  ".into();
    s.output.lyrics.name = "".into();

    let kept_id = s.overlays.add_custom("nanatype.clock").unwrap();
    s.output.custom.insert(
        kept_id.clone(),
        SpoutOutput {
            enabled: true,
            name: "  Kept Scene  ".into(),
            ..Default::default()
        },
    );
    s.output.custom.insert(
        "orphan-scene".into(),
        SpoutOutput {
            enabled: true,
            name: "Orphan".into(),
            ..Default::default()
        },
    );

    assert!(s.sanitize_output());
    assert_eq!(s.output.display.name, "NanaType Display");
    assert_eq!(s.output.history.name, "NanaType History");
    assert_eq!(s.output.danmaku.name, "NanaType Danmaku");
    assert_eq!(s.output.lyrics.name, "NanaType Lyrics");
    assert_eq!(s.output.custom.len(), 1);
    assert_eq!(s.output.custom[&kept_id].name, "Kept Scene");
    assert!(!s.sanitize_output(), "already sanitized");
}

#[test]
fn section_scoped_sanitize_methods_validate_independently() {
    let mut s = Settings::default();
    s.general.quick_opacity = 5.0;
    assert!(s.sanitize_general());
    assert_eq!(s.general.quick_opacity, INPUT_OPACITY.1);

    s.playback.speed_scale = 99.0;
    assert!(s.sanitize_playback());

    s.sound.master = -1.0;
    assert!(s.sanitize_sound());

    s.speech.silence_seconds = 999;
    assert!(s.sanitize_speech());

    s.tts.rate = 99.0;
    assert!(s.sanitize_tts());

    s.skin.frame_rate = 144;
    assert!(s.sanitize_skin());
    assert_eq!(s.skin.frame_rate, SKIN_FRAME_RATES[0]);

    assert!(!s.sanitize_input());
    assert!(!s.sanitize_diagnostics());
    assert!(!s.sanitize_performance());

    s.history.max_items = 0;
    assert!(s.sanitize_history());

    s.hotkeys.summon = Some(Hotkey::bare("Enter"));
    assert!(s.sanitize_hotkeys());
    assert_eq!(s.hotkeys.summon, None);

    s.integrations.comet.port = 0;
    assert!(s.sanitize_integrations());
    assert_eq!(s.integrations.comet.port, COMET_PORT);

    s.accessibility.ui_scale = 999;
    assert!(s.sanitize_accessibility());
    assert_eq!(s.accessibility.ui_scale, UI_SCALE.1);

    s.assets.sticker_scale = 99.0;
    assert!(s.sanitize_assets());

    s.general.proxy = "  http://proxy  ".into();
    assert!(s.sanitize_general());
    assert_eq!(s.general.proxy, "http://proxy");

    s.text_match.rules = vec![
        crate::MatchRule {
            look: "x".repeat(crate::MAX_MATCH_LOOK_CHARS + 1),
            ..Default::default()
        };
        crate::MAX_MATCH_RULES + 1
    ];
    assert!(s.sanitize_text_match());
    assert_eq!(s.text_match.rules.len(), crate::MAX_MATCH_RULES);
    assert_eq!(
        s.text_match.rules[0].look.chars().count(),
        crate::MAX_MATCH_LOOK_CHARS
    );

    s.lyrics.pause_hide_secs = 999;
    assert!(s.sanitize_lyrics());

    s.interaction.countdown_secs = 999_999;
    assert!(s.sanitize_interaction());

    s.enabled_plugins = vec!["bad id!".into()];
    assert!(s.sanitize_packages());
    assert!(s.enabled_plugins.is_empty());

    let mut changed = Settings::default();
    changed.input.chat_open = false;
    assert_eq!(
        changed_sections(&Settings::default(), &changed),
        vec!["input"]
    );
}

#[test]
fn old_sensitive_word_lists_become_an_alert_rule() {
    let mut s: Settings = serde_json::from_value(serde_json::json!({
        "text_match": {
            "alert": false,
            "alert_words": [" bad ", "敏感", "a.b", ""],
            "skip_symbols": true
        }
    }))
    .unwrap();
    assert!(s.sanitize_text_match());
    let rules = &s.text_match.rules;
    assert_eq!(rules.len(), 1);
    assert!(
        rules[0]
            .pattern
            .starts_with(r"\b[bBｂＢ][^\p{L}\p{N}]*[aAａＡ][^\p{L}\p{N}]*[dDｄＤ]\b|")
    );
    assert!(rules[0].pattern.contains(r"敏[^\p{L}\p{N}]*感"));
    assert!(
        rules[0]
            .pattern
            .contains(r"[aAａＡ][^\p{L}\p{N}]*\.[^\p{L}\p{N}]*[bBｂＢ]")
    );
    assert!(rules[0].alert && rules[0].ignore_case && !rules[0].enabled);
    assert!(rules[0].look.is_empty());
    // Read once: saved without the old fields, and not migrated again.
    let saved = serde_json::to_value(&s.text_match).unwrap();
    assert!(saved.get("alert_words").is_none());
    assert!(saved.get("skip_symbols").is_none());
    assert!(!s.sanitize_text_match());
    assert_eq!(s.text_match.rules.len(), 1);
}
