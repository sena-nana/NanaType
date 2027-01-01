//! Moving settings between installs, resetting them, and moving the old
//! named snapshots of them (profiles) into the characters.
//!
//! An export is a JSON envelope (see [`Envelope`]) around the settings
//! document, so an import goes through the same schema check as
//! `settings.json`. Secrets live in the system's secret store and never
//! reach settings.json; a proxy's `user:password@` is left out of
//! exports as well, and an import keeps this install's local state: devices,
//! folders on its disks, window positions.
//!
//! An import either merges into the settings here or replaces them
//! ([`ImportMode`]).

use std::collections::BTreeMap;
use std::path::Path;

use base64::Engine;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::gate::{SchemaError, check_schema};
use crate::geometry::GeometryStore;
use crate::schema::{Character, MAX_CHARACTERS, QuickPhrase, SETTINGS_SCHEMA, Settings};

/// The `app` of every export.
pub const EXPORT_APP: &str = "NanaType";
/// The envelope's own version, apart from the settings schema inside it.
pub const EXPORT_FORMAT: u32 = 1;
/// Avatars larger than this stay behind (and are counted as missing).
pub const MAX_AVATAR_BYTES: u64 = 4 * 1024 * 1024;
/// The folder beside settings.json that held the profiles, before looks
/// moved to the characters ([`migrate_profiles`]).
pub const PROFILE_DIR: &str = "profiles";
/// Where the settings before the last import, reset or restore are kept.
pub const PREVIOUS_FILE: &str = "settings.previous.json";

/// Never exported, and kept from this install on import: what belongs to this
/// computer (plugin consent, devices, GPU and log choices, update reminders,
/// sticker folders on its disks, and what is left of the old profiles).
const LOCAL_PATHS: &[&[&str]] = &[
    &["enabled_plugins"],
    &["disabled_packages"],
    &["plugin_approvals"],
    &["update", "skipped_version"],
    &["update", "last_check"],
    &["diagnostics"],
    &["performance"],
    &["sound", "device"],
    &["speech", "device"],
    &["general", "profile"],
    &["hotkeys", "profiles"],
    &["assets", "sticker_dirs"],
    &["lyrics", "local_dir"],
];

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
    let mut scrubbed = settings.clone();
    scrubbed.general.proxy = without_userinfo(&scrubbed.general.proxy);

    let mut doc = to_object(&scrubbed);
    for path in LOCAL_PATHS {
        remove_path(&mut doc, path);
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
            settings: Value::Object(doc),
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
    let mut incoming = if obj.contains_key("app") {
        if obj.get("app").and_then(Value::as_str) != Some(EXPORT_APP) {
            return Err(ImportError::NotSettings);
        }
        let format = obj
            .get("format")
            .and_then(Value::as_u64)
            .and_then(|v| u32::try_from(v).ok())
            .unwrap_or(0);
        if format > EXPORT_FORMAT {
            return Err(ImportError::FormatTooNew(format));
        }
        let envelope: Envelope =
            serde_json::from_value(value).map_err(|e| ImportError::Unreadable(e.to_string()))?;
        if envelope.schema < SETTINGS_SCHEMA {
            return Err(ImportError::TooOld(envelope.schema));
        }
        if envelope.schema > SETTINGS_SCHEMA {
            return Err(ImportError::TooNew(envelope.schema));
        }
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
    crate::schema::migrate_legacy(&mut incoming.settings);
    check_import(&incoming.settings)?;
    serde_json::from_value::<Settings>(incoming.settings.clone())
        .map_err(|e| ImportError::Unreadable(e.to_string()))?;
    Ok(incoming)
}

impl Incoming {
    /// The settings after the import, by `mode`, keeping this install's
    /// credentials and computer-bound state, and its integrations when the
    /// file has none.
    pub fn apply(&self, current: &Settings, mode: ImportMode) -> Result<Applied, ImportError> {
        let (mut next, slots) = match mode {
            ImportMode::Replace => {
                let next: Settings = serde_json::from_value(self.settings.clone())
                    .map_err(|e| ImportError::Unreadable(e.to_string()))?;
                let slots = (0..next.general.characters.len()).map(|i| (i, i)).collect();
                (next, slots)
            }
            ImportMode::Merge => self.merged(current)?,
        };
        restore_local_fields(&mut next, current);
        if !self.includes.integrations {
            next.integrations = current.integrations.clone();
            next.output.obs = current.output.obs.clone();
        }
        next.sanitize();
        next.schema = SETTINGS_SCHEMA;
        Ok(Applied {
            settings: next,
            slots,
        })
    }

    /// The file over `current`, its lists joined to the ones here.
    fn merged(
        &self,
        current: &Settings,
    ) -> Result<(Settings, BTreeMap<usize, usize>), ImportError> {
        let mut file = self
            .settings
            .as_object()
            .cloned()
            .ok_or(ImportError::NotSettings)?;

        let current_owner_idx = current.general.look_owner();
        let current_look = current_owner_idx.map(|_| crate::CharacterSetup::capture(current));

        // Normalize incoming characters: if the incoming export had an active
        // look owner, store its live sections into that character's `setup` so
        // appending it into `current` never drops its own look (`setup: None`).
        let (characters, incoming_had_owner) =
            match serde_json::from_value::<Settings>(Value::Object(file.clone())) {
                Ok(mut incoming_settings) => {
                    let had_owner = incoming_settings.general.look_owner().is_some();
                    if had_owner {
                        incoming_settings.store_look();
                    }
                    if let Some(Value::Object(general)) = file.get_mut("general") {
                        general.remove("characters");
                    }
                    (Some(incoming_settings.general.characters), had_owner)
                }
                Err(_) => (
                    take_typed::<Vec<Character>>(&mut file, "general", "characters")?,
                    false,
                ),
            };
        // The active character, and whose look is in use, stay the ones
        // here: the file's are into its own list.
        if let Some(Value::Object(general)) = file.get_mut("general") {
            general.remove("character");
            general.remove("look");
        }
        let phrases = take_typed::<Vec<QuickPhrase>>(&mut file, "assets", "phrases")?;

        let here = to_object(current);
        let mut merged_map = here.clone();
        overlay_maps(&mut merged_map, file.clone());
        let mut next = match serde_json::from_value::<Settings>(Value::Object(merged_map)) {
            Ok(s) => s,
            Err(_) => {
                // A value whose shape differs between the two (an enum's
                // fields, say) does not merge: each section the file has comes
                // whole from it instead.
                let mut fallback = here;
                fallback.extend(file);
                serde_json::from_value::<Settings>(Value::Object(fallback))
                    .map_err(|e| ImportError::Unreadable(e.to_string()))?
            }
        };

        let slots = match characters {
            Some(incoming) => {
                let ids: Vec<String> = next
                    .general
                    .characters
                    .iter()
                    .map(|c| c.id.clone())
                    .collect();
                let slots = join_by_key(
                    &mut next.general.characters,
                    incoming,
                    |c| c.name.trim().to_owned(),
                    MAX_CHARACTERS,
                );
                // One that takes the place of one here keeps its id, so rules
                // and the look in use still find it; the others get new ones.
                for (slot, c) in next.general.characters.iter_mut().enumerate() {
                    c.id = ids.get(slot).cloned().unwrap_or_default();
                }
                slots
            }
            None => BTreeMap::new(),
        };

        if let Some(idx) = current_owner_idx {
            let replaced_owner = slots.values().any(|&slot| slot == idx);
            if replaced_owner {
                if let Some(c) = next.general.characters.get_mut(idx) {
                    if c.own {
                        let owner_id = c.id.clone();
                        if let Some(setup) = c.setup.take() {
                            setup.apply_to(&mut next);
                        }
                        next.general.look = Some(owner_id);
                    } else {
                        c.setup = None;
                        next.general.look = None;
                    }
                }
            } else if incoming_had_owner && let Some(saved_look) = current_look {
                saved_look.apply_to(&mut next);
                if let Some(c) = next.general.characters.get(idx) {
                    next.general.look = Some(c.id.clone());
                }
                return Ok((next, slots));
            }
        }

        if let Some(incoming) = phrases {
            join_by_key(
                &mut next.assets.phrases,
                incoming,
                |p| p.label.trim().to_owned(),
                usize::MAX,
            );
        }
        Ok((next, slots))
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

fn restore_local_fields(next: &mut Settings, current: &Settings) {
    next.enabled_plugins = current.enabled_plugins.clone();
    next.disabled_packages = current.disabled_packages.clone();
    next.plugin_approvals = current.plugin_approvals.clone();
    next.update.skipped_version = current.update.skipped_version.clone();
    next.update.last_check = current.update.last_check;
    next.diagnostics = current.diagnostics.clone();
    next.performance = current.performance.clone();
    next.sound.device = current.sound.device.clone();
    next.speech.device = current.speech.device.clone();
    next.general.profile = current.general.profile.clone();
    next.hotkeys.profiles = current.hotkeys.profiles.clone();
    next.assets.sticker_dirs = current.assets.sticker_dirs.clone();
    next.lyrics.local_dir = current.lyrics.local_dir.clone();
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
    if before.input != after.input {
        sections.push("input");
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
    if before.plugin_approvals != after.plugin_approvals {
        sections.push("plugin_approvals");
    }
    sections
}

impl Settings {
    /// Everything back to defaults, but for the language, the finished
    /// first-run guide and the crash marker.
    pub fn reset_from(&self) -> Self {
        let mut next = Self::default();
        next.general.locale = self.general.locale.clone();
        next.general.onboarding_done = self.general.onboarding_done;
        next.diagnostics.crash_seen = self.diagnostics.crash_seen;
        next
    }
}

/// A profile from before looks moved to the characters: a named snapshot
/// of the sections a look holds, with the characters of its day. Only read,
/// by [`migrate_profiles`].
#[derive(Debug, Clone, PartialEq)]
pub struct Profile {
    /// Its file stem in [`PROFILE_DIR`].
    pub id: String,
    pub name: String,
    /// Its sections, settings-shaped and at [`SETTINGS_SCHEMA`].
    pub settings: Value,
}

/// A profile on disk.
#[derive(Debug, Clone, Deserialize)]
struct ProfileFile {
    name: String,
    /// Its sections, with their `schema`.
    settings: Value,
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
    let mut settings = file.settings;
    crate::schema::migrate_legacy(&mut settings);
    check_import(&settings)?;
    serde_json::from_value::<Settings>(settings.clone())
        .map_err(|e| ImportError::Unreadable(e.to_string()))?;
    Ok((file.name, settings))
}

/// Profile ids are file stems: short, lowercase and safe on every system.
fn valid_profile_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 32
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// Whether `settings` still has something from the days of profiles.
pub fn has_legacy_profiles(settings: &Settings) -> bool {
    settings.general.profile.is_some()
        || settings.hotkeys.next_profile.is_some()
        || !settings.hotkeys.profiles.is_empty()
        || settings
            .output
            .obs
            .scene_characters
            .iter()
            .any(|r| !r.profile.is_empty())
}

/// Move the profiles into the characters, once: each profile's look goes to
/// its active character — the one with that name that has no look of its
/// own yet, else a new one named after both — and the other characters it
/// had join the list by name. The settings in use are the active profile's,
/// so its active character owns them. A profile's hotkey and scene rules go
/// to its character and "next profile" becomes "next character" where that
/// is free. Profiles past [`MAX_CHARACTERS`] are dropped.
pub fn migrate_profiles(settings: &mut Settings, profiles: &[Profile]) {
    settings.general.sanitize();
    let active_profile = settings.general.profile.take();
    let mut owner: BTreeMap<String, String> = BTreeMap::new();

    if active_profile.is_some() || !profiles.is_empty() {
        // The live settings are the active profile's, or nobody's: either
        // way they stay with the active character.
        settings.store_look();
        let active = settings.general.character;
        if let Some(c) = settings.general.characters.get_mut(active)
            && !c.own
        {
            c.own = true;
            c.setup = None;
        }
        if let Some(c) = settings.general.characters.get(active) {
            settings.general.look = Some(c.id.clone());
            if let Some(id) = &active_profile {
                owner.insert(id.clone(), c.id.clone());
            }
        }
    }

    for profile in profiles {
        if Some(&profile.id) == active_profile.as_ref() {
            continue;
        }
        let Ok(snapshot) = serde_json::from_value::<Settings>(profile.settings.clone()) else {
            continue;
        };
        let setup = crate::CharacterSetup::capture(&snapshot);
        let theirs = &snapshot.general.characters;
        let chosen = snapshot
            .general
            .character
            .min(theirs.len().saturating_sub(1));
        let characters = &mut settings.general.characters;
        for (i, c) in theirs.iter().enumerate() {
            if i == chosen || characters.len() >= MAX_CHARACTERS {
                continue;
            }
            let name = c.name.trim();
            if !characters.iter().any(|h| h.name.trim() == name) {
                characters.push(Character {
                    id: crate::schema::fresh_character_id(characters),
                    own: false,
                    setup: None,
                    hotkey: None,
                    ..c.clone()
                });
            }
        }
        let Some(theirs) = theirs.get(chosen) else {
            continue;
        };
        let name = theirs.name.trim();
        let slot = characters
            .iter()
            .position(|h| h.name.trim() == name && !h.own);
        let slot = match slot {
            Some(j) => j,
            None if characters.len() < MAX_CHARACTERS => {
                let name = if name.is_empty() {
                    profile.name.clone()
                } else {
                    format!("{name} · {}", profile.name)
                };
                characters.push(Character {
                    id: crate::schema::fresh_character_id(characters),
                    name,
                    hotkey: None,
                    setup: None,
                    ..theirs.clone()
                });
                characters.len() - 1
            }
            None => continue,
        };
        let c = &mut characters[slot];
        c.own = true;
        c.setup = Some(Box::new(setup));
        owner.insert(profile.id.clone(), c.id.clone());
    }

    for entry in std::mem::take(&mut settings.hotkeys.profiles) {
        let (Some(hotkey), Some(id)) = (entry.hotkey, owner.get(&entry.id)) else {
            continue;
        };
        if let Some(c) = settings.general.characters.iter_mut().find(|c| &c.id == id)
            && c.hotkey.is_none()
        {
            c.hotkey = Some(hotkey);
        }
    }
    if let Some(next) = settings.hotkeys.next_profile.take()
        && settings.hotkeys.next_character.is_none()
    {
        settings.hotkeys.next_character = Some(next);
    }
    for rule in &mut settings.output.obs.scene_characters {
        if !rule.profile.is_empty() {
            let profile = std::mem::take(&mut rule.profile);
            if rule.character.is_empty() {
                rule.character = owner.get(&profile).cloned().unwrap_or_default();
            }
        }
    }
    settings.sanitize();
}

fn to_value<T: Serialize>(value: &T) -> Value {
    serde_json::to_value(value).expect("settings types always serialize to JSON")
}

fn to_map<T: Serialize>(value: &T) -> Map<String, Value> {
    match to_value(value) {
        Value::Object(map) => map,
        _ => panic!("settings section must serialize as a JSON object"),
    }
}

fn to_object(s: &Settings) -> Map<String, Value> {
    to_map(s)
}

fn remove_path(map: &mut Map<String, Value>, path: &[&str]) {
    let Some((&first, rest)) = path.split_first() else {
        return;
    };
    if rest.is_empty() {
        map.remove(first);
    } else if let Some(Value::Object(child)) = map.get_mut(first) {
        remove_path(child, rest);
    }
}

fn take_typed<T: DeserializeOwned>(
    root: &mut Map<String, Value>,
    section: &str,
    field: &str,
) -> Result<Option<T>, ImportError> {
    let Some(Value::Object(sec)) = root.get_mut(section) else {
        return Ok(None);
    };
    let Some(raw) = sec.remove(field) else {
        return Ok(None);
    };
    serde_json::from_value(raw)
        .map(Some)
        .map_err(|e| ImportError::Unreadable(e.to_string()))
}

/// `src` over `dst`: objects key by key, anything else replaced.
fn overlay_maps(dst: &mut Map<String, Value>, src: Map<String, Value>) {
    for (key, value) in src {
        match (dst.get_mut(&key), value) {
            (Some(Value::Object(dst_child)), Value::Object(src_child)) => {
                overlay_maps(dst_child, src_child);
            }
            (_, value) => {
                dst.insert(key, value);
            }
        }
    }
}

/// Join `incoming`'s items to `list`: one whose key matches an item there
/// takes its place, the rest go at the end while the list is shorter than
/// `cap`. Returns where each incoming item went, by its index.
fn join_by_key<T>(
    list: &mut Vec<T>,
    incoming: Vec<T>,
    key_of: impl Fn(&T) -> String,
    cap: usize,
) -> BTreeMap<usize, usize> {
    // Each item here is matched at most once, so two of one name in the
    // file both arrive.
    let mut claimed = vec![false; list.len()];
    let mut slots = BTreeMap::new();
    for (i, item) in incoming.into_iter().enumerate() {
        let wanted = key_of(&item);
        let found = (0..list.len()).find(|&j| !claimed[j] && key_of(&list[j]) == wanted);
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
