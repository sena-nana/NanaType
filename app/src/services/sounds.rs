//! Thin adapter mapping skin/sound-pack manifests and UI localization onto
//! [`nanatype_audio::bank`].

use std::sync::Arc;

use crate::i18n::Locale;
use nanatype_audio::Voice;
use nanatype_audio::bank::{
    self, BuiltinSoundPack, KeysSpec, SoundFileSource, SoundSet, SoundSource, TypingSpec,
};
use nanatype_core::DEFAULT_TYPING_VARIANTS;
use nanatype_pkg::{KeystrokeSounds, LoadedSoundPack, MemoryFiles, SkinFiles, Sounds, TypingSound};
use nanatype_playback::CueKind;
use nanatype_skin::LoadedSkin;

pub use bank::{
    ADVANCE, Bank, KEY_BACKSPACE, KEY_ENTER, Keys, Keystroke, KeystrokeProfile, OPEN,
    default_key_bank, default_key_profile, install, key_normal_id, se_id, typing_id,
};

struct SkinFilesAdapter<'a>(&'a dyn SkinFiles);

impl SoundFileSource for SkinFilesAdapter<'_> {
    fn read_sound(&self, path: &str) -> Result<Vec<u8>, String> {
        self.0.read(path).map_err(|e| e.to_string())
    }
}

fn typing_to_spec(t: &TypingSound) -> TypingSpec {
    TypingSpec {
        files: t.files.clone(),
        volume: t.volume,
        pitch_jitter: t.pitch_jitter,
        every_n: t.every_n,
        min_interval_ms: t.min_interval_ms,
        skip_punct: t.skip_punct,
        max_voices: t.max_voices,
        fade_out_ms: t.fade_out_ms,
    }
}

fn typing_from_spec(t: TypingSpec) -> TypingSound {
    TypingSound {
        files: t.files,
        volume: t.volume,
        pitch_jitter: t.pitch_jitter,
        every_n: t.every_n,
        min_interval_ms: t.min_interval_ms,
        skip_punct: t.skip_punct,
        max_voices: t.max_voices,
        fade_out_ms: t.fade_out_ms,
    }
}

fn keys_to_spec(k: &KeystrokeSounds) -> KeysSpec {
    KeysSpec {
        files: k.files.clone(),
        enter: k.enter.clone(),
        backspace: k.backspace.clone(),
        volume: k.volume,
        pitch_jitter: k.pitch_jitter,
        backspace_pitch: k.backspace_pitch,
        max_voices: k.max_voices,
        fade_out_ms: k.fade_out_ms,
    }
}

fn keys_from_spec(k: KeysSpec) -> KeystrokeSounds {
    KeystrokeSounds {
        files: k.files,
        enter: k.enter,
        backspace: k.backspace,
        volume: k.volume,
        pitch_jitter: k.pitch_jitter,
        backspace_pitch: k.backspace_pitch,
        max_voices: k.max_voices,
        fade_out_ms: k.fade_out_ms,
    }
}

fn sounds_to_set(s: &Sounds) -> SoundSet {
    SoundSet {
        typing: typing_to_spec(&s.typing),
        keys: keys_to_spec(&s.keys),
        open: s.open.clone(),
        advance: s.advance.clone(),
        se: s.se.clone(),
    }
}

fn pack_from_builtin(p: BuiltinSoundPack) -> LoadedSoundPack {
    LoadedSoundPack {
        id: p.id.to_owned(),
        sounds: Sounds {
            typing: typing_from_spec(p.typing),
            keys: keys_from_spec(p.keys),
            open: None,
            advance: None,
            se: Default::default(),
        },
        files: Arc::new(MemoryFiles::new(p.assets)),
    }
}

/// Built-in sound packs backed by the embedded keystroke recordings.
pub fn builtin_sound_pack(id: &str) -> Option<LoadedSoundPack> {
    bank::builtin_sound_pack(id).map(pack_from_builtin)
}

/// Picker rows for the shipped sound packs, localized for `locale`.
pub fn builtin_sound_pack_rows(locale: Locale) -> Vec<crate::ui::SoundPackRow> {
    bank::BUILTIN_PACK_ROWS
        .iter()
        .map(|&(id, name_key)| crate::ui::SoundPackRow {
            id: id.to_owned(),
            name: crate::ui::I18N.t_in(locale, name_key),
            author: "NanaType".to_owned(),
            error: None,
            folder: None,
        })
        .collect()
}

/// Decode every sound of `skin`, with `pack` layered over it (runs on a
/// worker thread). Each sound comes from whichever of the two supplies it.
pub fn load(
    skin: &LoadedSkin,
    pack: Option<&LoadedSoundPack>,
) -> (Bank, KeystrokeProfile, Vec<String>) {
    let skin_set = sounds_to_set(&skin.skin.sounds);
    let skin_files = SkinFilesAdapter(&*skin.files);
    let skin_source = SoundSource {
        sounds: &skin_set,
        files: &skin_files,
    };
    let pack_pair = pack.map(|p| (sounds_to_set(&p.sounds), SkinFilesAdapter(&*p.files)));
    let pack_source = pack_pair
        .as_ref()
        .map(|(sounds, files)| SoundSource { sounds, files });
    let outcome = bank::load(&skin_source, pack_source.as_ref(), DEFAULT_TYPING_VARIANTS);
    (
        outcome.bank,
        outcome.keystroke_profile,
        outcome.errors.into_iter().map(|e| e.to_string()).collect(),
    )
}

/// The voice a cue plays, if it plays one, with the sounds in play (the
/// skin's, with any sound pack layered over them).
pub fn voice(cue: &CueKind, sounds: &Sounds) -> Option<Voice> {
    match cue {
        CueKind::TypeSound { variant, seed, .. } => Some(bank::typing_voice(
            &typing_to_spec(&sounds.typing),
            *variant,
            *seed,
        )),
        CueKind::Sound { sound, gain } => Some(bank::effect_voice(sound, *gain)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nanatype_settings::{BUILTIN_SOUND_PACK_BUBBLE, BUILTIN_SOUND_PACK_MECHANICAL};
    use nanatype_skin::{DEFAULT_SKIN, SkinRegistry};

    #[test]
    fn builtin_rows_localize_and_match_manifest_adapter() {
        let skin = SkinRegistry::new(None, "1.0.0").load(DEFAULT_SKIN).unwrap();
        let rows = builtin_sound_pack_rows(Locale::EnUs);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].id, BUILTIN_SOUND_PACK_MECHANICAL);
        assert_eq!(rows[1].id, BUILTIN_SOUND_PACK_BUBBLE);

        for id in [BUILTIN_SOUND_PACK_MECHANICAL, BUILTIN_SOUND_PACK_BUBBLE] {
            let pack = builtin_sound_pack(id).expect("builtin pack");
            let (bank, profile, errors) = load(&skin, Some(&pack));
            assert!(errors.is_empty(), "{id}: {errors:?}");
            assert!(profile.count > 0);
            assert!(bank.iter().any(|(sid, _)| sid.as_ref() == KEY_ENTER));
        }
    }
}
