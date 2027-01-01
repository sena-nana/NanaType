//! Each character's own look: the skin and the settings that switch with it.
//!
//! The sections a character's look holds ([`CharacterSetup`]) are the live
//! sections of [`Settings`] while that character's look is in use
//! ([`General::look`]); every other character with a look of its own keeps
//! it in [`Character::setup`]. Switching to such a character puts the look
//! in use back into its owner and brings the new one in. A character without
//! a look of its own ([`Character::own`] off) keeps the look in use, so two
//! characters can talk in one scene without the windows changing per line.

use serde::{Deserialize, Serialize};

use super::{
    Character, General, MAX_CHARACTERS, Overlays, PlaybackSettings, QuickPhrase, Settings,
    SkinSettings, SoundSettings,
};

/// What a character's look holds: how the stream looks, sounds and reads —
/// playback, sounds, the skin and its adjustments, the overlay windows
/// (visibility, lock, size; not their positions on screen) and the quick
/// phrases. Everything else is global: the language, hotkeys, input
/// behaviour, history, integrations and their endpoints, outputs (including
/// custom overlay Spout outputs), speech input and text to speech, updates,
/// plugins and devices. The output device and skin hot reload stay global
/// even though they sit in these sections.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct CharacterSetup {
    pub playback: PlaybackSettings,
    pub sound: SoundSettings,
    pub skin: SkinSettings,
    pub overlays: Overlays,
    pub phrases: Vec<QuickPhrase>,
}

impl CharacterSetup {
    /// The look in use in `settings`.
    pub fn capture(settings: &Settings) -> Self {
        let mut sound = settings.sound.clone();
        sound.device = None;
        let mut skin = settings.skin.clone();
        skin.hot_reload = false;
        Self {
            playback: settings.playback.clone(),
            sound,
            skin,
            overlays: settings.overlays.clone(),
            phrases: settings.assets.phrases.clone(),
        }
    }

    /// Put this look in use in `settings`, keeping the device and hot reload.
    pub fn apply_to(self, settings: &mut Settings) {
        let device = settings.sound.device.take();
        let hot_reload = settings.skin.hot_reload;
        settings.playback = self.playback;
        settings.sound = self.sound;
        settings.sound.device = device;
        settings.skin = self.skin;
        settings.skin.hot_reload = hot_reload;
        settings.overlays = self.overlays;
        settings.assets.phrases = self.phrases;
    }

    pub(crate) fn sanitize(&mut self) -> bool {
        let mut dirty = false;
        dirty |= self.playback.sanitize();
        dirty |= self.sound.sanitize();
        dirty |= self.overlays.sanitize();
        dirty |= self.skin.sanitize_for_overlays(&self.overlays);
        if self.sound.device.is_some() {
            self.sound.device = None;
            dirty = true;
        }
        if self.skin.hot_reload {
            self.skin.hot_reload = false;
            dirty = true;
        }
        dirty
    }
}

/// Character ids are short, lowercase and unique in the list.
fn valid_character_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 32
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// The first `c<n>` not taken by `characters`.
pub(crate) fn fresh_character_id(characters: &[Character]) -> String {
    (1u32..)
        .map(|n| format!("c{n}"))
        .find(|id| characters.iter().all(|c| &c.id != id))
        .expect("an unused id")
}

impl General {
    /// Index of the character with `id`.
    pub fn character_index(&self, id: &str) -> Option<usize> {
        self.characters.iter().position(|c| c.id == id)
    }

    /// Index of the character whose look is in use, if one's is.
    pub fn look_owner(&self) -> Option<usize> {
        self.look.as_deref().and_then(|id| self.character_index(id))
    }

    /// Ids, the look in use and its owner made consistent.
    pub(crate) fn sanitize_characters(&mut self) -> bool {
        let mut dirty = false;
        // Every character gets an id, unique in the list.
        for i in 0..self.characters.len() {
            let id = &self.characters[i].id;
            let taken = self.characters[..i].iter().any(|c| &c.id == id);
            if !valid_character_id(id) || taken {
                self.characters[i].id = fresh_character_id(&self.characters);
                dirty = true;
            }
        }
        // The look in use belongs to a character with a look of its own.
        if let Some(id) = &self.look
            && !self.characters.iter().any(|c| &c.id == id && c.own)
        {
            self.look = None;
            dirty = true;
        }
        // Some character always has one: the active one when none does.
        if !self.characters.iter().any(|c| c.own)
            && let Some(active) = self.characters.get_mut(self.character)
        {
            active.own = true;
            dirty = true;
        }
        // The active character's own look is the one in use.
        if let Some(active) = self.characters.get(self.character)
            && active.own
            && self.look.as_deref() != Some(active.id.as_str())
        {
            self.look = Some(active.id.clone());
            dirty = true;
        }
        // Its owner keeps no copy of the look in use, and only characters
        // with a look of their own keep one.
        let look = self.look.clone();
        for c in &mut self.characters {
            let keeps = c.own && look.as_deref() != Some(c.id.as_str());
            if !keeps && c.setup.is_some() {
                c.setup = None;
                dirty = true;
            }
            if let Some(setup) = &mut c.setup {
                dirty |= setup.sanitize();
            }
        }
        dirty
    }
}

impl Settings {
    /// Make character `i` the active one, bringing its look when it has one
    /// of its own; out of range does nothing.
    pub fn select_character(&mut self, i: usize) {
        let Some(target) = self.general.characters.get(i) else {
            return;
        };
        if target.own && self.general.look.as_deref() != Some(target.id.as_str()) {
            let id = target.id.clone();
            self.store_look();
            if let Some(setup) = self.general.characters[i].setup.take() {
                setup.apply_to(self);
            }
            self.general.look = Some(id);
        }
        self.general.character = i;
    }

    /// Step the active character by `step`, wrapping around the list.
    pub fn cycle_character(&mut self, step: i32) {
        let n = self.general.characters.len() as i64;
        if n > 0 {
            let next = (self.general.character as i64 + i64::from(step)).rem_euclid(n) as usize;
            self.select_character(next);
        }
    }

    /// Switch to the character with `id`; whether it was found.
    pub fn select_character_id(&mut self, id: &str) -> bool {
        match self.general.character_index(id) {
            Some(i) => {
                self.select_character(i);
                true
            }
            None => false,
        }
    }

    /// Give character `i` a look of its own (a copy of the one in use) or
    /// take it away. The active character's own look is the one in use;
    /// without one it keeps the look in use, now owned by nobody. The last
    /// character with a look of its own keeps it.
    pub fn set_character_own(&mut self, i: usize, own: bool) {
        let Some(c) = self.general.characters.get(i) else {
            return;
        };
        if c.own == own {
            return;
        }
        if own {
            if i == self.general.character {
                self.store_look();
                let c = &mut self.general.characters[i];
                c.own = true;
                c.setup = None;
                self.general.look = Some(c.id.clone());
            } else {
                let setup = CharacterSetup::capture(self);
                let c = &mut self.general.characters[i];
                c.own = true;
                c.setup = Some(Box::new(setup));
            }
        } else {
            if self.general.characters.iter().filter(|c| c.own).count() <= 1 {
                return;
            }
            let c = &mut self.general.characters[i];
            c.own = false;
            c.setup = None;
            if self.general.look.as_deref() == Some(c.id.as_str()) {
                self.general.look = None;
            }
        }
    }

    /// Remove character `i`, keeping the last one. When it was the active
    /// one, the one that takes its place brings its look.
    pub fn remove_character(&mut self, i: usize) {
        let was_active = i == self.general.character;
        let before = self.general.characters.len();
        self.general.remove_character(i);
        if self.general.characters.len() == before {
            return;
        }
        if self.general.look_owner().is_none() {
            self.general.look = None;
        }
        if was_active {
            self.select_character(self.general.character);
        }
    }

    /// A copy of character `i`, named `name`, after it in the list; its
    /// index, or `None` when the list is full.
    pub fn duplicate_character(&mut self, i: usize, name: String) -> Option<usize> {
        let source = self.general.characters.get(i)?;
        if self.general.characters.len() >= MAX_CHARACTERS {
            return None;
        }
        let mut copy = Character {
            id: fresh_character_id(&self.general.characters),
            name,
            hotkey: None,
            ..source.clone()
        };
        if copy.own && self.general.look.as_deref() == Some(source.id.as_str()) {
            copy.setup = Some(Box::new(CharacterSetup::capture(self)));
        }
        self.general.characters.insert(i + 1, copy);
        if self.general.character > i {
            self.general.character += 1;
        }
        Some(i + 1)
    }

    /// Reset the main skin, per-overlay skin overrides, and inactive character
    /// setups referencing `skin_id`.
    pub fn clear_skin_references(&mut self, skin_id: &str) -> bool {
        let mut changed = false;
        if self.skin.id == skin_id {
            self.skin.id = super::DEFAULT_SKIN.into();
            changed = true;
        }
        changed |= self.overlays.clear_skin_override(skin_id);
        for c in &mut self.general.characters {
            if let Some(setup) = c.setup.as_mut() {
                if setup.skin.id == skin_id {
                    setup.skin.id = super::DEFAULT_SKIN.into();
                    changed = true;
                }
                changed |= setup.overlays.clear_skin_override(skin_id);
            }
        }
        changed
    }

    /// Put the look in use back into its owner's [`Character::setup`]. Only
    /// for an export or a switch: while it is in use the live sections are
    /// what counts, and sanitizing drops this copy again.
    pub(crate) fn store_look(&mut self) {
        if let Some(owner) = self.general.look_owner() {
            let setup = CharacterSetup::capture(self);
            self.general.characters[owner].setup = Some(Box::new(setup));
        }
    }

    /// The custom overlay ids any character's look has.
    pub(crate) fn custom_overlay_ids(&self) -> impl Iterator<Item = &str> {
        self.overlays
            .custom
            .iter()
            .chain(
                self.general
                    .characters
                    .iter()
                    .filter_map(|c| c.setup.as_ref())
                    .flat_map(|s| s.overlays.custom.iter()),
            )
            .map(|c| c.id.as_str())
    }
}
