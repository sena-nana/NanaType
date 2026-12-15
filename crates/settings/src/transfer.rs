//! Moving settings between installs, resetting them, and named snapshots of
//! them (profiles).
//!
//! An export is a JSON envelope (see [`Envelope`]) around the settings
//! document, so an import goes through the same migrations as
//! `settings.json`. Secrets live in the system's secret store and never
//! reach settings.json; the few credentials that do (VTube Studio's plugin
//! token, the 彗星号 page token, a proxy's `user:password@`) are left out of
//! exports as well, and an import keeps this install's. So is what only
//! fits this computer: devices, folders on its disks, window positions.
//!
//! An import either merges into the settings here or replaces them
//! ([`ImportMode`]).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::gate::{SchemaError, check_schema};
use crate::geometry::GeometryStore;
use crate::schema::{MAX_CHARACTERS, SETTINGS_SCHEMA, Settings};

/// The `app` of every export.
pub const EXPORT_APP: &str = "NanaType";
/// The envelope's own version, apart from the settings schema inside it.
pub const EXPORT_FORMAT: u32 = 1;
/// Avatars larger than this stay behind (and are counted as missing).
pub const MAX_AVATAR_BYTES: u64 = 4 * 1024 * 1024;
/// The folder beside settings.json that holds the profiles.
pub const PROFILE_DIR: &str = "profiles";
/// Where the settings before the last import, reset or restore are kept.
pub const PREVIOUS_FILE: &str = "settings.previous.json";

/// Never exported, and kept from this install on import: credentials that
/// sit in settings.json, and what belongs to this computer (plugin consent,
/// devices, GPU and log choices, update reminders, sticker folders on its
/// disks, the profiles here: the active one and their hotkeys).
const LOCAL: &[&str] = &[
    "/enabled_plugins",
    "/disabled_packages",
    "/plugin_approvals",
    "/integrations/vts/token",
    "/integrations/nanalive/token",
    "/update/skipped_version",
    "/update/last_check",
    "/diagnostics",
    "/performance",
    "/sound/device",
    "/speech/device",
    "/general/profile",
    "/hotkeys/profiles",
    "/assets/sticker_dirs",
    "/lyrics/local_dir",
];

/// Integration services, their hosts, ports and channels: kept from this
/// install when a file from an earlier version left them out.
const INTEGRATIONS: &[&str] = &["/integrations", "/output/obs", "/assets/telegram"];

/// Proxies whose `user:password@` is dropped from exports.
const PROXIES: &[&str] = &[
    "/update/proxy",
    "/assets/telegram/proxy",
    "/speech/download_proxy",
];

/// What a profile holds: how a stream looks, sounds and reads — the
/// characters, playback, sounds, the skin and its adjustments, the overlay
/// windows (visibility, lock, size; not their positions on screen), the
/// history overlay and the quick phrases. Everything else is global: the
/// language, hotkeys, input behaviour, integrations and their endpoints,
/// outputs, speech input and text to speech (each character's voice
/// travels with the characters), updates, plugins and devices.
pub const PROFILE_SCOPE: &[&str] = &[
    "/general/characters",
    "/general/character",
    "/playback",
    "/sound",
    "/skin",
    "/overlays",
    "/history",
    "/assets/phrases",
];

/// Inside [`PROFILE_SCOPE`] but global all the same: the output device, the
/// saved history and skin hot reload.
const PROFILE_EXCEPT: &[&str] = &["/sound/device", "/history/archive", "/skin/hot_reload"];

/// What an export carries besides the settings themselves. Every export
/// carries integrations and avatars and no window positions
/// ([`ExportOptions::default`]); files from earlier versions, where these
/// were choices, may differ.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ExportOptions {
    /// Window positions per monitor layout (geometry.json).
    pub window_positions: bool,
    /// Integration hosts, ports and channels.
    pub integrations: bool,
    /// The characters' avatar images, embedded in the file.
    pub avatars: bool,
}

impl Default for ExportOptions {
    fn default() -> Self {
        Self {
            window_positions: false,
            integrations: true,
            avatars: true,
        }
    }
}

/// A file carried inside an export.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EmbeddedFile {
    /// The original file name; only its extension is used on import.
    pub name: String,
    /// Standard padded base64.
    pub data: String,
}

/// An exported settings file.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Envelope {
    /// Always [`EXPORT_APP`].
    pub app: String,
    /// [`EXPORT_FORMAT`] when written.
    pub format: u32,
    /// The settings schema of `settings`.
    pub schema: u32,
    /// The NanaType version that wrote it.
    #[serde(default)]
    pub version: String,
    /// Unix milliseconds.
    #[serde(default)]
    pub exported_at: u64,
    #[serde(default)]
    pub includes: ExportOptions,
    /// The settings document, as in settings.json.
    pub settings: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub geometry: Option<GeometryStore>,
    /// Character index → its avatar.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub avatars: BTreeMap<usize, EmbeddedFile>,
}

/// An export ready to write.
#[derive(Debug)]
pub struct Exported {
    pub envelope: Envelope,
    /// Avatars asked for that could not be read or were too large.
    pub missing_avatars: usize,
}

/// `settings` as an export file: everything but credentials and what only
/// fits this computer, with the characters' avatars read into it.
pub fn export(settings: &Settings, version: &str, now: u64) -> Exported {
    let mut doc = to_value(settings);
    for path in LOCAL {
        remove(&mut doc, path);
    }
    for path in PROXIES {
        if let Some(Value::String(url)) = doc.pointer_mut(path) {
            *url = without_userinfo(url);
        }
    }
    let mut avatars = BTreeMap::new();
    let mut missing_avatars = 0;
    for (i, c) in settings.general.characters.iter().enumerate() {
        let Some(path) = c.avatar.as_deref().map(Path::new) else {
            continue;
        };
        let read = std::fs::metadata(path)
            .ok()
            .filter(|m| m.is_file() && m.len() <= MAX_AVATAR_BYTES)
            .and_then(|_| std::fs::read(path).ok());
        match read {
            Some(bytes) => {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let data = base64::engine::general_purpose::STANDARD.encode(bytes);
                avatars.insert(i, EmbeddedFile { name, data });
            }
            None => missing_avatars += 1,
        }
    }
    Exported {
        envelope: Envelope {
            app: EXPORT_APP.into(),
            format: EXPORT_FORMAT,
            schema: SETTINGS_SCHEMA,
            version: version.into(),
            exported_at: now,
            includes: ExportOptions::default(),
            settings: doc,
            geometry: None,
            avatars,
        },
        missing_avatars,
    }
}

/// `scheme://user:password@host` without `user:password@`.
fn without_userinfo(url: &str) -> String {
    let Some((scheme, rest)) = url.split_once("://") else {
        return url.to_owned();
    };
    let authority_end = rest.find('/').unwrap_or(rest.len());
    match rest[..authority_end].rfind('@') {
        Some(at) => format!("{scheme}://{}", &rest[at + 1..]),
        None => url.to_owned(),
    }
}

/// Why a file cannot be imported.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportError {
    /// Not JSON, or settings that do not read.
    Unreadable(String),
    /// JSON, but not NanaType settings.
    NotSettings,
    /// Settings from an older NanaType, in a shape no longer read (their schema).
    TooOld(u32),
    /// Settings from a newer NanaType (their schema).
    TooNew(u32),
    /// An envelope from a newer NanaType (its format).
    FormatTooNew(u32),
}

/// How an import meets the settings already here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportMode {
    /// What the file carries goes over the settings here and what it does
    /// not carry stays. Its characters and quick phrases join the ones
    /// here: one with the name (label) of one here takes its place, the
    /// rest are added.
    Merge,
    /// The file's settings in place of these: what it does not carry goes
    /// back to its default.
    Replace,
}

/// The settings an import leaves.
#[derive(Debug, Clone, PartialEq)]
pub struct Applied {
    pub settings: Settings,
    /// The file's character index → its index in `settings`.
    slots: BTreeMap<usize, usize>,
}

/// A checked import waiting for confirmation.
#[derive(Debug, Clone)]
pub struct Incoming {
    /// The settings document, in [`SETTINGS_SCHEMA`].
    pub settings: Value,
    pub includes: ExportOptions,
    /// Unix milliseconds; `None` for a bare settings.json.
    pub exported_at: Option<u64>,
    pub version: String,
    pub geometry: Option<GeometryStore>,
    pub avatars: BTreeMap<usize, EmbeddedFile>,
}

/// Check an export, or a bare settings.json.
pub fn parse_import(text: &str) -> Result<Incoming, ImportError> {
    let value: Value =
        serde_json::from_str(text).map_err(|e| ImportError::Unreadable(e.to_string()))?;
    let obj = value.as_object().ok_or(ImportError::NotSettings)?;
    let incoming = if obj.contains_key("app") {
        if obj.get("app").and_then(Value::as_str) != Some(EXPORT_APP) {
            return Err(ImportError::NotSettings);
        }
        let format = obj.get("format").and_then(Value::as_u64).unwrap_or(0) as u32;
        if format > EXPORT_FORMAT {
            return Err(ImportError::FormatTooNew(format));
        }
        let envelope: Envelope =
            serde_json::from_value(value).map_err(|e| ImportError::Unreadable(e.to_string()))?;
        if !envelope.settings.is_object() {
            return Err(ImportError::NotSettings);
        }
        Incoming {
            settings: envelope.settings,
            includes: envelope.includes,
            exported_at: Some(envelope.exported_at),
            version: envelope.version,
            geometry: envelope.geometry,
            avatars: envelope.avatars,
        }
    } else if obj.contains_key("schema") || obj.contains_key("general") {
        // A settings.json copied by hand carries everything it has.
        Incoming {
            settings: value,
            includes: ExportOptions {
                window_positions: false,
                integrations: true,
                avatars: false,
            },
            exported_at: None,
            version: String::new(),
            geometry: None,
            avatars: BTreeMap::new(),
        }
    } else {
        return Err(ImportError::NotSettings);
    };
    check_import(&incoming.settings)?;
    serde_json::from_value::<Settings>(incoming.settings.clone())
        .map_err(|e| ImportError::Unreadable(e.to_string()))?;
    Ok(incoming)
}

impl Incoming {
    /// The settings after the import, by `mode`, keeping this install's
    /// credentials and computer-bound state, and its integrations when the
    /// file has none.
    pub fn apply(&self, current: &Settings, mode: ImportMode) -> Applied {
        let here = to_value(current);
        let (mut next, slots) = match mode {
            ImportMode::Replace => {
                let n = self
                    .settings
                    .pointer("/general/characters")
                    .and_then(Value::as_array)
                    .map_or(0, Vec::len);
                (self.settings.clone(), (0..n).map(|i| (i, i)).collect())
            }
            ImportMode::Merge => self.merged(&here),
        };
        for path in LOCAL {
            graft(&mut next, &here, path);
        }
        if !self.includes.integrations {
            for path in INTEGRATIONS {
                graft(&mut next, &here, path);
            }
        }
        Applied {
            settings: from_value(next),
            slots,
        }
    }

    /// The file over `here`, its lists joined to the ones here.
    fn merged(&self, here: &Value) -> (Value, BTreeMap<usize, usize>) {
        let mut file = self.settings.clone();
        let characters = take(&mut file, "/general/characters");
        let phrases = take(&mut file, "/assets/phrases");
        // The active character stays the one here: the file's index is
        // into its own list.
        remove(&mut file, "/general/character");
        let mut next = here.clone();
        overlay(&mut next, file.clone());
        if serde_json::from_value::<Settings>(next.clone()).is_err() {
            // A value whose shape differs between the two (an enum's
            // fields, say) does not merge: each section the file has comes
            // whole from it instead.
            next = here.clone();
            if let (Value::Object(next), Value::Object(file)) = (&mut next, file) {
                next.extend(file);
            }
        }
        let slots = characters
            .map(|c| join_list(&mut next, "/general/characters", c, "name", MAX_CHARACTERS))
            .unwrap_or_default();
        if let Some(p) = phrases {
            join_list(&mut next, "/assets/phrases", p, "label", usize::MAX);
        }
        (next, slots)
    }

    /// Write the embedded avatars into `dir` and point their characters in
    /// `applied` at them. Returns how many were written.
    pub fn unpack_avatars(
        &self,
        dir: &Path,
        applied: &mut Applied,
        now: u64,
    ) -> std::io::Result<usize> {
        let mut written = 0;
        for (i, file) in &self.avatars {
            let Some(character) = applied
                .slots
                .get(i)
                .and_then(|slot| applied.settings.general.characters.get_mut(*slot))
            else {
                continue;
            };
            let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(&file.data) else {
                continue;
            };
            if bytes.len() as u64 > MAX_AVATAR_BYTES {
                continue;
            }
            let ext = Path::new(&file.name)
                .extension()
                .and_then(|e| e.to_str())
                .map(str::to_ascii_lowercase)
                .filter(|e| ["png", "jpg", "jpeg", "gif", "webp", "bmp"].contains(&e.as_str()))
                .unwrap_or_else(|| "png".into());
            std::fs::create_dir_all(dir)?;
            let path = dir.join(format!("imported-{now}-{i}.{ext}"));
            std::fs::write(&path, bytes)?;
            character.avatar = Some(path.display().to_string());
            written += 1;
        }
        Ok(written)
    }
}

/// The settings sections that differ, by their key in settings.json.
pub fn changed_sections(before: &Settings, after: &Settings) -> Vec<&'static str> {
    let mut sections = Vec::new();
    if before.general != after.general {
        sections.push("general");
    }
    if before.playback != after.playback {
        sections.push("playback");
    }
    if before.sound != after.sound {
        sections.push("sound");
    }
    if before.speech != after.speech {
        sections.push("speech");
    }
    if before.tts != after.tts {
        sections.push("tts");
    }
    if before.skin != after.skin {
        sections.push("skin");
    }
    if before.overlays != after.overlays {
        sections.push("overlays");
    }
    if before.history != after.history {
        sections.push("history");
    }
    if before.hotkeys != after.hotkeys {
        sections.push("hotkeys");
    }
    if before.output != after.output {
        sections.push("output");
    }
    if before.integrations != after.integrations {
        sections.push("integrations");
    }
    if before.assets != after.assets {
        sections.push("assets");
    }
    if before.update != after.update {
        sections.push("update");
    }
    if before.accessibility != after.accessibility {
        sections.push("accessibility");
    }
    if before.text_match != after.text_match {
        sections.push("text_match");
    }
    if before.lyrics != after.lyrics {
        sections.push("lyrics");
    }
    if before.interaction != after.interaction {
        sections.push("interaction");
    }
    if before.diagnostics != after.diagnostics {
        sections.push("diagnostics");
    }
    if before.performance != after.performance {
        sections.push("performance");
    }
    if before.enabled_plugins != after.enabled_plugins {
        sections.push("enabled_plugins");
    }
    if before.disabled_packages != after.disabled_packages {
        sections.push("disabled_packages");
    }
    sections
}

impl Settings {
    /// Everything back to defaults, but for credentials, the language
    /// and the finished first-run guide.
    pub fn reset_from(&self) -> Self {
        let mut next = Self::default();
        next.integrations.vts.token = self.integrations.vts.token.clone();
        next.integrations.nanalive.token = self.integrations.nanalive.token.clone();
        next.general.locale = self.general.locale.clone();
        next.general.onboarding_done = self.general.onboarding_done;
        next.diagnostics.crash_seen = self.diagnostics.crash_seen;
        next
    }
}

/// A named snapshot of the profile-scoped settings ([`PROFILE_SCOPE`]).
#[derive(Debug, Clone, PartialEq)]
pub struct Profile {
    /// Its file stem in [`PROFILE_DIR`].
    pub id: String,
    pub name: String,
    /// The scoped sections, settings-shaped and at [`SETTINGS_SCHEMA`].
    pub settings: Value,
}

/// A profile on disk.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProfileFile {
    pub name: String,
    /// Unix milliseconds.
    #[serde(default)]
    pub saved_at: u64,
    /// The scoped sections, with their `schema`.
    pub settings: Value,
}

impl Profile {
    /// A profile of `settings` as they are now.
    pub fn capture(id: String, name: String, settings: &Settings) -> Self {
        Self {
            id,
            name,
            settings: profile_sections(settings),
        }
    }

    /// `current` with this profile's sections.
    pub fn apply(&self, current: &Settings) -> Settings {
        let here = to_value(current);
        let mut next = here.clone();
        for path in PROFILE_SCOPE {
            graft(&mut next, &self.settings, path);
        }
        for path in PROFILE_EXCEPT {
            graft(&mut next, &here, path);
        }
        from_value(next)
    }

    pub fn file(&self, now: u64) -> ProfileFile {
        ProfileFile {
            name: self.name.clone(),
            saved_at: now,
            settings: self.settings.clone(),
        }
    }

    pub fn path(dir: &Path, id: &str) -> PathBuf {
        dir.join(format!("{id}.json"))
    }
}

/// The profile-scoped part of `settings`, with its schema.
pub fn profile_sections(settings: &Settings) -> Value {
    let here = to_value(settings);
    let mut out = Value::Object(Map::new());
    out["schema"] = SETTINGS_SCHEMA.into();
    for path in PROFILE_SCOPE {
        graft(&mut out, &here, path);
    }
    for path in PROFILE_EXCEPT {
        remove(&mut out, path);
    }
    out
}

/// The profiles in `dir`, by name. A damaged file, or one from a newer
/// NanaType, is left alone and named in the second list.
pub fn load_profiles(dir: &Path) -> (Vec<Profile>, Vec<String>) {
    let mut profiles = Vec::new();
    let mut skipped = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return (profiles, skipped);
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let Some(id) = path
            .file_stem()
            .and_then(|s| s.to_str())
            .filter(|s| valid_profile_id(s))
        else {
            continue;
        };
        match read_profile(&path) {
            Ok((name, settings)) => profiles.push(Profile {
                id: id.to_owned(),
                name,
                settings,
            }),
            Err(e) => skipped.push(format!("{}: {e:?}", path.display())),
        }
    }
    profiles.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
    (profiles, skipped)
}

fn read_profile(path: &Path) -> Result<(String, Value), ImportError> {
    let text = std::fs::read_to_string(path).map_err(|e| ImportError::Unreadable(e.to_string()))?;
    let file: ProfileFile =
        serde_json::from_str(&text).map_err(|e| ImportError::Unreadable(e.to_string()))?;
    let settings = file.settings;
    check_import(&settings)?;
    serde_json::from_value::<Settings>(settings.clone())
        .map_err(|e| ImportError::Unreadable(e.to_string()))?;
    Ok((file.name, settings))
}

/// Profile ids are file stems: short, lowercase and safe on every system.
pub fn valid_profile_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 32
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// A fresh profile id, not in `taken`.
pub fn new_profile_id(now: u64, taken: impl Fn(&str) -> bool) -> String {
    (0u64..)
        .map(|n| format!("p{:x}", now.wrapping_add(n)))
        .find(|id| !taken(id))
        .expect("an unused id")
}

fn to_value(s: &Settings) -> Value {
    serde_json::to_value(s).unwrap_or_else(|_| Value::Object(Map::new()))
}

/// Settings from a document known to deserialize, sanitized.
fn from_value(v: Value) -> Settings {
    let mut s: Settings = serde_json::from_value(v).unwrap_or_default();
    s.sanitize();
    s.schema = SETTINGS_SCHEMA;
    s
}

/// Make `dst` at `pointer` what `src` has there: copied when present,
/// removed when not.
fn graft(dst: &mut Value, src: &Value, pointer: &str) {
    match src.pointer(pointer) {
        Some(v) => set(dst, pointer, v.clone()),
        None => remove(dst, pointer),
    }
}

fn set(dst: &mut Value, pointer: &str, value: Value) {
    let mut at = dst;
    let mut keys = pointer.split('/').skip(1).peekable();
    while let Some(key) = keys.next() {
        if !at.is_object() {
            *at = Value::Object(Map::new());
        }
        let obj = at.as_object_mut().expect("an object");
        if keys.peek().is_none() {
            obj.insert(key.to_owned(), value);
            return;
        }
        at = obj.entry(key).or_insert_with(|| Value::Object(Map::new()));
    }
}

fn remove(dst: &mut Value, pointer: &str) {
    let _ = take(dst, pointer);
}

/// The value at `pointer`, taken out of `dst`.
fn take(dst: &mut Value, pointer: &str) -> Option<Value> {
    let (parent, key) = pointer.rsplit_once('/')?;
    match dst.pointer_mut(parent)? {
        Value::Object(obj) => obj.remove(key),
        _ => None,
    }
}

/// `src` over `dst`: objects key by key, anything else replaced.
fn overlay(dst: &mut Value, src: Value) {
    match (dst, src) {
        (Value::Object(dst), Value::Object(src)) => {
            for (key, value) in src {
                match dst.get_mut(&key) {
                    Some(slot) => overlay(slot, value),
                    None => {
                        dst.insert(key, value);
                    }
                }
            }
        }
        (dst, src) => *dst = src,
    }
}

/// Join `incoming`'s items to the list at `pointer`: one whose `key` (a
/// string, trimmed) matches an item there takes its place, the rest go at
/// the end while the list is shorter than `cap`. Returns where each
/// incoming item went, by its index.
fn join_list(
    doc: &mut Value,
    pointer: &str,
    incoming: Value,
    key: &str,
    cap: usize,
) -> BTreeMap<usize, usize> {
    let Value::Array(incoming) = incoming else {
        return BTreeMap::new();
    };
    if !doc.pointer(pointer).is_some_and(Value::is_array) {
        set(doc, pointer, Value::Array(Vec::new()));
    }
    let Some(Value::Array(list)) = doc.pointer_mut(pointer) else {
        return BTreeMap::new();
    };
    let name = |v: &Value| {
        v.get(key)
            .and_then(Value::as_str)
            .map(|s| s.trim().to_owned())
    };
    // Each item here is matched at most once, so two of one name in the
    // file both arrive.
    let mut claimed = vec![false; list.len()];
    let mut slots = BTreeMap::new();
    for (i, item) in incoming.into_iter().enumerate() {
        let wanted = name(&item);
        let found = (0..list.len()).find(|&j| !claimed[j] && name(&list[j]) == wanted);
        let slot = match found {
            Some(j) => {
                list[j] = item;
                j
            }
            None if list.len() < cap => {
                list.push(item);
                claimed.push(false);
                list.len() - 1
            }
            None => continue,
        };
        claimed[slot] = true;
        slots.insert(i, slot);
    }
    slots
}

fn check_import(settings: &Value) -> Result<(), ImportError> {
    check_schema(settings).map_err(|e| match e {
        SchemaError::TooOld(schema) => ImportError::TooOld(schema),
        SchemaError::TooNew(schema) => ImportError::TooNew(schema),
        SchemaError::NotAnObject => ImportError::NotSettings,
    })
}
