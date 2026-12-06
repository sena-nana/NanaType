//! Version steps. A file without `schema` is v0: the flat settings written by
//! the first NanaType build (`%APPDATA%/NanaType/settings.json`).

use serde_json::{Map, Value, json};

use crate::schema::{BUILTIN_SOUND_PACK_BUBBLE, COMET_PORT, DEFAULT_SKIN, SETTINGS_SCHEMA};

const LEGACY_COMET_RELAY_PORT: u64 = 12451;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MigrateError {
    NotAnObject,
    /// Written by a newer build; loading it would drop its fields' meaning.
    TooNew(u32),
}

/// Bring a parsed settings value up to [`SETTINGS_SCHEMA`]. Returns the
/// version it started from.
pub fn migrate(value: &mut Value) -> Result<u32, MigrateError> {
    let obj = value.as_object_mut().ok_or(MigrateError::NotAnObject)?;
    let from = obj
        .get("schema")
        .and_then(Value::as_u64)
        .map(|v| v as u32)
        .unwrap_or(0);
    if from > SETTINGS_SCHEMA {
        return Err(MigrateError::TooNew(from));
    }
    if from == 0 {
        *obj = v0_to_v1(obj);
    }
    if from < 2 {
        if let Some(integrations) = obj.get_mut("integrations").and_then(Value::as_object_mut)
            && let Some(Value::Object(mut legacy)) = integrations.remove("blivechat")
        {
            let room_kind = legacy
                .remove("room_kind")
                .and_then(|v| v.as_str().map(str::to_owned))
                .unwrap_or_else(|| "auth_code".into());
            let room = legacy
                .remove("room")
                .and_then(|v| v.as_str().map(str::to_owned))
                .unwrap_or_default();
            let mut chat = Map::new();
            for key in ["panel", "panel_style", "quote_on_display", "panel_open"] {
                if let Some(value) = legacy.remove(key) {
                    chat.insert(key.into(), value);
                }
            }
            integrations
                .entry("chat")
                .or_insert_with(|| Value::Object(chat));
            let mut blive = Map::new();
            blive.insert(
                "enabled".into(),
                legacy.remove("enabled").unwrap_or(json!(false)),
            );
            blive.insert("source".into(), json!("server"));
            blive.insert(
                "room_kind".into(),
                json!(if room_kind == "room_id" {
                    "room_id"
                } else {
                    "auth_code"
                }),
            );
            if room_kind == "room_id" {
                blive.insert("room_id".into(), room.into());
            }
            if let Some(host) = legacy.remove("host") {
                blive.insert("host".into(), host);
            }
            if let Some(port) = legacy.remove("port") {
                blive.insert("port".into(), port);
            }
            integrations
                .entry("blivechat")
                .or_insert(Value::Object(blive));
        }
        obj.insert("schema".into(), json!(2));
    }
    if from < 3 {
        // The Enter / Ctrl+Enter choice became the input window's own keys.
        let send_key = obj
            .get_mut("general")
            .and_then(Value::as_object_mut)
            .and_then(|g| g.remove("send_key"));
        if send_key.as_ref().and_then(Value::as_str) == Some("ctrl_enter") {
            let hotkeys = obj
                .entry("hotkeys")
                .or_insert_with(|| json!({}))
                .as_object_mut();
            if let Some(hotkeys) = hotkeys {
                let input = hotkeys.entry("input").or_insert_with(|| json!({}));
                if let Some(input) = input.as_object_mut() {
                    // Plain Enter breaks the line in the editor: the newline
                    // key keeps its Shift+Enter, Enter being the send key's.
                    input.insert("send".into(), json!({ "ctrl": true, "key": "Enter" }));
                }
            }
        }
        obj.insert("schema".into(), json!(3));
    }
    if from < 4 {
        if let Some(integrations) = obj.get_mut("integrations").and_then(Value::as_object_mut) {
            let mut chat = integrations
                .remove("chat")
                .and_then(|v| v.as_object().cloned())
                .unwrap_or_default();
            if let Some(Value::Object(mut old)) = integrations.remove("bilibili") {
                for key in ["panel", "panel_style", "quote_on_display", "panel_open"] {
                    if let Some(value) = old.remove(key) {
                        chat.entry(key).or_insert(value);
                    }
                }
            }
            integrations.insert("chat".into(), Value::Object(chat));
        }
        obj.insert("schema".into(), json!(4));
    }
    if from < 5 {
        // The one speaker name and avatar became the first character.
        if let Some(general) = obj.get_mut("general").and_then(Value::as_object_mut) {
            let name = general.remove("speaker_name");
            let avatar = general.remove("avatar");
            if (name.is_some() || avatar.is_some()) && !general.contains_key("characters") {
                let mut first = Map::new();
                first.insert("name".into(), name.unwrap_or_else(|| json!("")));
                if let Some(avatar) = avatar.filter(|a| !a.is_null()) {
                    first.insert("avatar".into(), avatar);
                }
                general.insert("characters".into(), json!([first]));
                general.insert("character".into(), json!(0));
            }
        }
        obj.insert("schema".into(), json!(5));
    }
    if from < 6 {
        // The quick input summon shortcut was split from the input shortcut.
        obj.insert("schema".into(), json!(6));
    }
    if from < 7 {
        // LAPLACE left blivechat's source switch for a source of its own.
        if let Some(integrations) = obj.get_mut("integrations").and_then(Value::as_object_mut)
            && let Some(blive) = integrations
                .get_mut("blivechat")
                .and_then(Value::as_object_mut)
        {
            let url = blive.remove("laplace_url");
            let was_laplace = blive.get("source").and_then(Value::as_str) == Some("laplace");
            let enabled = was_laplace
                && blive
                    .get("enabled")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
            if was_laplace {
                blive.insert("source".into(), json!("server"));
                blive.insert("enabled".into(), json!(false));
            }
            if url.is_some() || was_laplace {
                let mut laplace = Map::new();
                laplace.insert("enabled".into(), json!(enabled));
                if let Some(url) = url {
                    laplace.insert("url".into(), url);
                }
                integrations
                    .entry("laplace")
                    .or_insert(Value::Object(laplace));
            }
        }
        obj.insert("schema".into(), json!(7));
    }
    if from < 8 {
        bilibili_from_sources(obj);
        obj.insert("schema".into(), json!(8));
    }
    if from < 9 {
        // Translated subtitles were removed; drop the section so `unknown`
        // neither keeps it nor exports a proxy credential inside it.
        obj.remove("translate");
        obj.insert("schema".into(), json!(9));
    }
    if from < 10 {
        v9_to_v10(obj);
        obj.insert("schema".into(), json!(10));
    }
    if from < 11 {
        v10_to_v11(obj);
        obj.insert("schema".into(), json!(11));
    }
    if from < 12 {
        v11_to_v12(obj);
        obj.insert("schema".into(), json!(12));
    }
    if from < 13 {
        v12_to_v13(obj);
        obj.insert("schema".into(), json!(13));
    }
    Ok(from)
}

/// Keystroke schemes became unified sound packs (`sound.pack`). A user who
/// explicitly selected `"bubble"` without an active sound pack moves to the
/// built-in bubble pack; `"mechanical"` keeps `sound.pack = None` so skin
/// typing sounds still play with mechanical keystrokes as fallback.
fn v12_to_v13(obj: &mut Map<String, Value>) {
    let Some(sound) = obj.get_mut("sound").and_then(Value::as_object_mut) else {
        return;
    };
    let scheme = sound.remove("keystroke_scheme");
    if scheme.as_ref().and_then(Value::as_str) == Some("bubble") {
        let pack_unset = match sound.get("pack") {
            None | Some(Value::Null) => true,
            Some(Value::String(s)) => s.is_empty(),
            _ => false,
        };
        if pack_unset {
            sound.insert("pack".into(), json!(BUILTIN_SOUND_PACK_BUBBLE));
        }
    }
}

/// Single-line subtitle mode became an explicit setting (`skin.single_line`),
/// and the retired `nanatype.ticker` skin folds back into the default skin.
fn v11_to_v12(obj: &mut Map<String, Value>) {
    let Some(skin) = obj.get_mut("skin").and_then(Value::as_object_mut) else {
        return;
    };
    if let Some(overrides) = skin.get_mut("overrides").and_then(Value::as_object_mut)
        && overrides.get("overflow").and_then(Value::as_str) == Some("ticker")
    {
        overrides.remove("overflow");
        skin.insert("single_line".into(), json!(true));
    }
    if skin.get("id").and_then(Value::as_str) == Some("nanatype.ticker") {
        let kept_scroll = skin
            .get("personalizations")
            .and_then(|p| p.get("nanatype.ticker"))
            .and_then(|p| p.get("params"))
            .and_then(|p| p.get("scroll"))
            .and_then(Value::as_str)
            == Some("scroll");
        skin.insert("id".into(), json!(DEFAULT_SKIN));
        if !kept_scroll {
            skin.insert("single_line".into(), json!(true));
        }
    }
    if let Some(profiles) = skin
        .get_mut("personalizations")
        .and_then(Value::as_object_mut)
    {
        profiles.remove("nanatype.ticker");
    }
}

/// The name plate's visibility and scale and the ornaments' scale moved from
/// the overrides, which held for every skin, into each skin's profile. Every
/// profile saved so far takes the values it was drawn with; skins without a
/// profile keep reading the overrides until one is saved.
fn v10_to_v11(obj: &mut Map<String, Value>) {
    let Some(skin) = obj.get_mut("skin").and_then(Value::as_object_mut) else {
        return;
    };
    let parts: Vec<(&str, Value)> = ["name_visible", "name_scale", "decor_scale"]
        .into_iter()
        .filter_map(|key| {
            let v = skin.get("overrides")?.get(key)?;
            (!v.is_null()).then(|| (key, v.clone()))
        })
        .collect();
    if parts.is_empty() {
        return;
    }
    let Some(profiles) = skin
        .get_mut("personalizations")
        .and_then(Value::as_object_mut)
    else {
        return;
    };
    for profile in profiles.values_mut().filter_map(Value::as_object_mut) {
        for (key, v) in &parts {
            profile.entry(*key).or_insert_with(|| v.clone());
        }
    }
}

fn v9_to_v10(obj: &mut Map<String, Value>) {
    if let Some(integrations) = obj.get_mut("integrations").and_then(Value::as_object_mut) {
        if let Some(chat) = integrations.get_mut("chat").and_then(Value::as_object_mut) {
            chat.remove("panel_open");
        }
        if let Some(comet) = integrations.get_mut("comet").and_then(Value::as_object_mut)
            && comet.get("port").and_then(Value::as_u64) == Some(LEGACY_COMET_RELAY_PORT)
        {
            comet.insert("port".into(), json!(COMET_PORT));
        }
    }
    if let Some(output) = obj.get_mut("output").and_then(Value::as_object_mut)
        && let Some(legacy) = output.remove("peer_display")
    {
        match output.get_mut("partners").and_then(Value::as_array_mut) {
            Some(partners) if partners.is_empty() => partners.push(legacy),
            Some(partners) => partners[0] = legacy,
            None => {
                output.insert("partners".into(), Value::Array(vec![legacy]));
            }
        }
    }
    if let Some(skin) = obj.get_mut("skin").and_then(Value::as_object_mut)
        && let Some(chrome) = skin.remove("chrome")
    {
        let acc = obj
            .entry("accessibility")
            .or_insert_with(|| Value::Object(Map::new()));
        if !acc.is_object() {
            *acc = Value::Object(Map::new());
        }
        if let Some(acc) = acc.as_object_mut() {
            acc.entry("chrome").or_insert(chrome);
        }
    }
}

/// v8: one Bilibili switch with its source (the pasted link or 彗星号) in
/// place of blivechat's and LAPLACE's own switches, and 彗星号 settings of
/// their own. Only one source connects now: when blivechat and LAPLACE were
/// both on, blivechat stays, and a 彗星号 that was on reads Bilibili.
fn bilibili_from_sources(obj: &mut Map<String, Value>) {
    let Some(integrations) = obj.get_mut("integrations").and_then(Value::as_object_mut) else {
        return;
    };
    let mut on = |section: &str| {
        integrations
            .get_mut(section)
            .and_then(Value::as_object_mut)
            .and_then(|o| o.remove("enabled"))
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
    };
    let blive_on = on("blivechat");
    let laplace_on = on("laplace");
    let (source, comet_port) = integrations
        .get_mut("blivechat")
        .and_then(Value::as_object_mut)
        .map(|b| {
            (
                b.remove("source")
                    .and_then(|v| v.as_str().map(str::to_owned)),
                b.remove("comet_port"),
            )
        })
        .unwrap_or_default();
    let was_comet = source.as_deref() == Some("comet");
    let mut bilibili = Map::new();
    let (enabled, source, link) = match (blive_on, was_comet, laplace_on) {
        (true, true, _) => (true, "comet", "blivechat"),
        (true, false, _) => (true, "link", "blivechat"),
        (false, _, true) => (true, "link", "laplace"),
        _ => (false, "link", "blivechat"),
    };
    bilibili.insert("enabled".into(), json!(enabled));
    bilibili.insert("source".into(), json!(source));
    bilibili.insert("link".into(), json!(link));
    integrations
        .entry("bilibili")
        .or_insert(Value::Object(bilibili));
    let mut comet = Map::new();
    if let Some(port) = comet_port {
        comet.insert("port".into(), port);
    }
    comet.insert("other_platforms".into(), json!(false));
    integrations.entry("comet").or_insert(Value::Object(comet));
}

fn take(obj: &mut Map<String, Value>, key: &str) -> Option<Value> {
    obj.remove(key)
}

fn v0_to_v1(old: &mut Map<String, Value>) -> Map<String, Value> {
    let mut general = Map::new();
    let mut playback = Map::new();
    let mut sound = Map::new();
    let mut skin = Map::new();
    let mut hotkeys = Map::new();
    let mut output = json!({ "display": {}, "history": {} });
    let mut overlays = json!({ "input": { "visible": true }, "display": {}, "history": {} });
    let mut assets = Map::new();

    if let Some(Value::String(theme)) = take(old, "theme") {
        let id = match theme.to_ascii_lowercase().as_str() {
            "night" => "nanatype.night",
            "parchment" => "nanatype.parchment",
            _ => "nanatype.halo",
        };
        skin.insert("id".into(), id.into());
    }
    if let Some(v) = take(old, "speaker_name") {
        general.insert("speaker_name".into(), v);
    }
    let fade_base = take(old, "fade_base_ms")
        .and_then(|v| v.as_u64())
        .unwrap_or(1200);
    let fade_per = take(old, "fade_per_char_ms")
        .and_then(|v| v.as_u64())
        .unwrap_or(40);
    if let Some(Value::String(after)) = take(old, "after_line") {
        let after = if after.eq_ignore_ascii_case("fade") {
            json!({ "kind": "fade", "delay_ms": fade_base, "per_unit_ms": fade_per })
        } else {
            json!({ "kind": "hold" })
        };
        playback.insert("after".into(), after);
    }
    if let Some(ms) = take(old, "speed_ms").and_then(|v| v.as_f64()) {
        playback.insert("speed_scale".into(), json!((ms / 50.0).clamp(0.1, 5.0)));
    }
    if let Some(v) = take(old, "simulate_typing") {
        playback.insert("typing".into(), v);
    }
    if let Some(Value::Bool(false)) = take(old, "simulate_pop") {
        playback.insert("entrance".into(), "none".into());
    }
    if let Some(Value::Bool(true)) = take(old, "per_character") {
        general.insert("input_mode".into(), "mirror".into());
    }
    if let Some(v) = take(old, "typewriter_sound") {
        sound.insert("typing".into(), v);
    }
    if let Some(Value::String(p)) = take(old, "input_presence") {
        let p = if p == "Hotkey" { "summon" } else { "resident" };
        general.insert("input_presence".into(), p.into());
    }
    let hotkey = |v: Value| -> Value {
        // v0 used `win`; the alias on `meta` accepts it.
        v
    };
    if let Some(v) = take(old, "summon_hotkey") {
        hotkeys.insert("summon".into(), hotkey(v));
    }
    if let Some(v) = take(old, "continue_hotkey") {
        // F10 globally blocks menu activation in other apps; keep it only when
        // the user chose something else.
        let is_f10 = v.get("key").and_then(Value::as_str) == Some("F10")
            && !["ctrl", "shift", "alt", "win"]
                .iter()
                .any(|m| v.get(m).and_then(Value::as_bool) == Some(true));
        if !is_f10 {
            hotkeys.insert("continue".into(), hotkey(v));
        }
    }
    take(old, "layout_adjust");
    for (from, to) in [
        ("show_input", "input"),
        ("show_typewriter", "display"),
        ("show_history", "history"),
    ] {
        if let Some(v) = take(old, from) {
            overlays[to]["visible"] = v;
        }
    }
    for (from, to, key) in [
        ("spout_typewriter", "display", "enabled"),
        ("spout_history", "history", "enabled"),
        ("spout_name_typewriter", "display", "name"),
        ("spout_name_history", "history", "name"),
    ] {
        if let Some(v) = take(old, from) {
            output[to][key] = v;
        }
    }
    let size = |old: &mut Map<String, Value>, w: &str, h: &str| -> Option<Value> {
        let w = take(old, w)?.as_f64()?;
        let h = take(old, h)?.as_f64()?;
        Some(json!([w, h]))
    };
    if let Some(s) = size(old, "history_width", "history_height") {
        overlays["history"]["size"] = s;
    }
    // Input and typewriter sizes followed the theme; the skin owns them now.
    for key in [
        "input_width",
        "input_height",
        "typewriter_width",
        "typewriter_height",
        "geometry",
    ] {
        old.remove(key);
    }
    if let Some(Value::String(dir)) = take(old, "sticker_dir")
        && !dir.is_empty()
    {
        assets.insert("sticker_dirs".into(), json!([dir]));
    }

    let mut out = Map::new();
    out.insert("schema".into(), 1.into());
    out.insert("general".into(), general.into());
    out.insert("playback".into(), playback.into());
    out.insert("sound".into(), sound.into());
    out.insert("skin".into(), skin.into());
    out.insert("hotkeys".into(), hotkeys.into());
    out.insert("output".into(), output);
    out.insert("overlays".into(), overlays);
    out.insert("assets".into(), assets.into());
    // Anything left was unknown to v0 as well; keep it.
    for (k, v) in std::mem::take(old) {
        out.entry(k).or_insert(v);
    }
    out
}
