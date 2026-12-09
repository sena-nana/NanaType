//! Version steps for recent `0.5.0-pre` settings schemas (v9 → v14).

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
    if from < 14 {
        v13_to_v14(obj);
        obj.insert("schema".into(), json!(14));
    }
    Ok(from)
}

/// Lyrics display modes `now_playing` / `lyrics` bind `overlays.lyrics.template`
/// so per-overlay template selection stays consistent across Settings v14+.
fn v13_to_v14(obj: &mut Map<String, Value>) {
    let mode = obj
        .get("lyrics")
        .and_then(|l| l.get("display_mode"))
        .and_then(Value::as_str);
    let target = match mode {
        Some("now_playing") => Some("nanatype.now_playing"),
        Some("lyrics") => Some("nanatype.lyrics"),
        _ => None,
    };
    let Some(template_id) = target else {
        return;
    };
    let overlays = obj
        .entry("overlays")
        .or_insert_with(|| Value::Object(Map::new()));
    if !overlays.is_object() {
        return;
    }
    let Some(overlays_map) = overlays.as_object_mut() else {
        return;
    };
    let lyrics_overlay = overlays_map
        .entry("lyrics")
        .or_insert_with(|| Value::Object(Map::new()));
    if let Some(lyrics_map) = lyrics_overlay.as_object_mut()
        && matches!(lyrics_map.get("template"), None | Some(Value::Null))
    {
        lyrics_map.insert("template".into(), json!(template_id));
    }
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
