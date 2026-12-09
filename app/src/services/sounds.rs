//! The active skin's sounds, decoded off the UI thread and handed to the
//! mixer. Skins without typing sounds get a synthesized set of soft clicks.
//! Keystroke sounds come from the active sound pack (or skin `[sounds.keys]`),
//! falling back to the built-in mechanical keyboard set.

use std::sync::{Arc, LazyLock};

use crate::i18n::Locale;
use nanatype_audio::{AudioHandle, Bus, Pcm, SoundId, Voice, decode};
use nanatype_core::DEFAULT_TYPING_VARIANTS;
use nanatype_playback::CueKind;
use nanatype_settings::{BUILTIN_SOUND_PACK_BUBBLE, BUILTIN_SOUND_PACK_MECHANICAL};
use nanatype_theme::{
    KeystrokeSounds, LoadedSkin, LoadedSoundPack, MemoryFiles, SkinFiles, Sounds, TypingSound,
    supplies_keys, supplies_typing,
};

pub type Bank = Vec<(SoundId, Arc<Pcm>)>;

pub fn typing_id(variant: u8) -> SoundId {
    format!("typing:{variant}").into()
}

pub fn se_id(name: &str) -> SoundId {
    format!("se:{name}").into()
}

pub fn key_normal_id(variant: u8) -> SoundId {
    format!("key:normal:{variant}").into()
}

pub const OPEN: &str = "ui:open";
pub const ADVANCE: &str = "ui:advance";
pub const KEY_ENTER: &str = "key:enter";
pub const KEY_BACKSPACE: &str = "key:backspace";

macro_rules! key_assets {
    ($dir:literal: $($n:literal),+) => {
        &[$(
            (
                concat!("key-", $n, ".wav"),
                include_bytes!(concat!("../../assets/sounds/keys/", $dir, "/key-", $n, ".wav"))
                    .as_slice(),
            )
        ),+]
    };
}

const MECHANICAL_KEY_FILES: &[(&str, &[u8])] = key_assets!("mechanical": 1, 2, 3, 4);
const MECHANICAL_ENTER_BYTES: &[u8] =
    include_bytes!("../../assets/sounds/keys/mechanical/enter.wav");

const BUBBLE_KEY_FILES: &[(&str, &[u8])] = key_assets!("bubble": 1, 2, 3, 4, 5, 6, 7, 8);
const BUBBLE_ENTER_BYTES: &[u8] = include_bytes!("../../assets/sounds/keys/bubble/enter.wav");

/// Active keystroke voice parameters matching the key recordings loaded into the mixer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct KeystrokeProfile {
    pub count: u8,
    pub has_enter: bool,
    pub has_backspace: bool,
    pub volume: f32,
    pub pitch_jitter: f32,
    pub backspace_pitch: f32,
    pub max_voices: u8,
    pub fade_out_ms: u16,
}

impl Default for KeystrokeProfile {
    fn default() -> Self {
        default_key_profile()
    }
}

pub fn default_key_profile() -> KeystrokeProfile {
    KeystrokeProfile {
        count: MECHANICAL_KEY_FILES.len() as u8,
        has_enter: true,
        has_backspace: true,
        volume: 1.0,
        pitch_jitter: 0.03,
        backspace_pitch: 0.88,
        max_voices: 2,
        fade_out_ms: 20,
    }
}

static DEFAULT_MECHANICAL_KEYS: LazyLock<Bank> = LazyLock::new(|| {
    let decoded = |bytes: &[u8]| Arc::new(decode(bytes.to_vec(), Some("wav")).expect("key sound"));
    let mut bank = Bank::with_capacity(MECHANICAL_KEY_FILES.len() + 2);
    for (i, (_, bytes)) in MECHANICAL_KEY_FILES.iter().enumerate() {
        bank.push((key_normal_id(i as u8), decoded(bytes)));
    }
    let enter = decoded(MECHANICAL_ENTER_BYTES);
    bank.push((KEY_ENTER.into(), enter.clone()));
    bank.push((KEY_BACKSPACE.into(), enter));
    bank
});

pub fn default_key_bank() -> Bank {
    DEFAULT_MECHANICAL_KEYS.clone()
}

/// Built-in sound packs backed by the embedded keystroke recordings.
pub fn builtin_sound_pack(id: &str) -> Option<LoadedSoundPack> {
    match id {
        BUILTIN_SOUND_PACK_MECHANICAL => {
            let key_names: Vec<String> = MECHANICAL_KEY_FILES
                .iter()
                .map(|(name, _)| (*name).to_owned())
                .collect();
            let mut entries: Vec<(&'static str, &'static [u8])> = MECHANICAL_KEY_FILES.to_vec();
            entries.push(("enter.wav", MECHANICAL_ENTER_BYTES));
            Some(LoadedSoundPack {
                id: BUILTIN_SOUND_PACK_MECHANICAL.to_owned(),
                sounds: Sounds {
                    typing: TypingSound {
                        files: key_names.clone(),
                        volume: 0.7,
                        pitch_jitter: 0.03,
                        every_n: 1,
                        min_interval_ms: 30,
                        skip_punct: true,
                        max_voices: 2,
                        fade_out_ms: 20,
                    },
                    keys: KeystrokeSounds {
                        files: key_names,
                        enter: Some("enter.wav".into()),
                        backspace: Some("enter.wav".into()),
                        volume: 1.0,
                        pitch_jitter: 0.03,
                        backspace_pitch: Some(0.88),
                        max_voices: 2,
                        fade_out_ms: 20,
                    },
                    open: None,
                    advance: None,
                    se: Default::default(),
                },
                files: Arc::new(MemoryFiles::new(&entries)),
            })
        }
        BUILTIN_SOUND_PACK_BUBBLE => {
            let key_names: Vec<String> = BUBBLE_KEY_FILES
                .iter()
                .map(|(name, _)| (*name).to_owned())
                .collect();
            let mut entries: Vec<(&'static str, &'static [u8])> = BUBBLE_KEY_FILES.to_vec();
            entries.push(("enter.wav", BUBBLE_ENTER_BYTES));
            Some(LoadedSoundPack {
                id: BUILTIN_SOUND_PACK_BUBBLE.to_owned(),
                sounds: Sounds {
                    typing: TypingSound {
                        files: key_names.clone(),
                        volume: 0.7,
                        pitch_jitter: 0.03,
                        every_n: 1,
                        min_interval_ms: 30,
                        skip_punct: true,
                        max_voices: 1,
                        fade_out_ms: 15,
                    },
                    keys: KeystrokeSounds {
                        files: key_names,
                        enter: Some("enter.wav".into()),
                        // Enter is a long stream of bubbles; Backspace lowers the shortest pop.
                        backspace: Some("key-7.wav".into()),
                        volume: 1.0,
                        pitch_jitter: 0.03,
                        backspace_pitch: Some(0.80),
                        max_voices: 1,
                        fade_out_ms: 15,
                    },
                    open: None,
                    advance: None,
                    se: Default::default(),
                },
                files: Arc::new(MemoryFiles::new(&entries)),
            })
        }
        _ => None,
    }
}

/// Picker rows for the shipped sound packs, localized for `locale`.
pub fn builtin_sound_pack_rows(locale: Locale) -> Vec<crate::ui::SoundPackRow> {
    [
        (
            BUILTIN_SOUND_PACK_MECHANICAL,
            "playback-keystroke-scheme-mechanical",
        ),
        (
            BUILTIN_SOUND_PACK_BUBBLE,
            "playback-keystroke-scheme-bubble",
        ),
    ]
    .into_iter()
    .map(|(id, name_key)| crate::ui::SoundPackRow {
        id: id.to_owned(),
        name: crate::ui::I18N.t_in(locale, name_key),
        author: "NanaType".to_owned(),
        error: None,
        folder: None,
    })
    .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Keystroke {
    Normal,
    Enter,
    Backspace,
}

impl Keystroke {
    /// Classify a key by its logical name.
    pub fn of(logical: &str) -> Self {
        match logical {
            "Enter" => Self::Enter,
            "Backspace" | "Delete" => Self::Backspace,
            _ => Self::Normal,
        }
    }
}

/// Picks keystroke voices: normal keys draw a random recording, never the
/// same one twice in a row when multiple recordings exist, with pitch jitter.
pub struct Keys {
    seed: u32,
    last: u8,
}

impl Default for Keys {
    fn default() -> Self {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.subsec_nanos());
        Self {
            seed: nanos | 1,
            last: u8::MAX,
        }
    }
}

impl Keys {
    fn roll(&mut self) -> u32 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        self.seed
    }

    pub fn voice(&mut self, profile: &KeystrokeProfile, key: Keystroke) -> Option<Voice> {
        if profile.count == 0 {
            return None;
        }
        let (sound, pitch) = match key {
            Keystroke::Enter => {
                let sound = if profile.has_enter {
                    KEY_ENTER.into()
                } else {
                    key_normal_id(0)
                };
                (sound, 1.0)
            }
            Keystroke::Backspace => {
                let sound = if profile.has_backspace {
                    KEY_BACKSPACE.into()
                } else if profile.has_enter {
                    KEY_ENTER.into()
                } else {
                    key_normal_id(0)
                };
                (sound, profile.backspace_pitch)
            }
            Keystroke::Normal => {
                let variant = if profile.count == 1 {
                    0
                } else {
                    let count = u32::from(profile.count);
                    let mut v = (self.roll() % count) as u8;
                    if v == self.last {
                        v = ((u32::from(v) + 1 + self.roll() % (count - 1)) % count) as u8;
                    }
                    v
                };
                self.last = variant;
                let r = (self.roll() >> 8) as f32 / (1u32 << 24) as f32;
                let jitter = profile.pitch_jitter.clamp(0.0, 0.5);
                (key_normal_id(variant), 1.0 + jitter * (r * 2.0 - 1.0))
            }
        };
        Some(Voice {
            sound,
            bus: Bus::Keys,
            gain: profile.volume,
            pitch,
        })
    }
}

/// A short, soft key click: a decaying noise burst through a resonant tone.
fn synth_click(variant: u8) -> Pcm {
    let rate = 48_000u32;
    let len = (rate as f32 * 0.045) as usize;
    let tone = [1_650.0f32, 1_900.0, 1_420.0][usize::from(variant) % 3];
    let mut seed = 0x1234_5678u32 ^ u32::from(variant).wrapping_mul(0x9E37_79B9);
    let mut samples = Vec::with_capacity(len);
    let mut lp = 0.0f32;
    for i in 0..len {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        let noise = (seed as f32 / u32::MAX as f32) * 2.0 - 1.0;
        let t = i as f32 / rate as f32;
        let env = (-t * 140.0).exp();
        lp += 0.35 * (noise - lp);
        let body = (t * tone * std::f32::consts::TAU).sin() * (-t * 90.0).exp();
        samples.push((lp * 0.55 + body * 0.45) * env * 0.5);
    }
    Pcm {
        rate,
        channels: 1,
        samples,
    }
}

fn decode_key_set(
    files: &dyn SkinFiles,
    keys: &KeystrokeSounds,
    bank: &mut Bank,
    read: &mut impl FnMut(&dyn SkinFiles, &str) -> Option<Arc<Pcm>>,
) -> Option<KeystrokeProfile> {
    let mut normal = Vec::new();
    for file in keys.files.iter().take(255) {
        if let Some(pcm) = read(files, file) {
            normal.push(pcm);
        }
    }
    if normal.is_empty() {
        return None;
    }
    let count = normal.len() as u8;
    for (i, pcm) in normal.into_iter().enumerate() {
        bank.push((key_normal_id(i as u8), pcm));
    }
    let has_enter = keys
        .enter
        .as_deref()
        .and_then(|file| read(files, file))
        .map(|pcm| bank.push((KEY_ENTER.into(), pcm)))
        .is_some();
    let has_backspace = keys
        .backspace
        .as_deref()
        .and_then(|file| read(files, file))
        .map(|pcm| bank.push((KEY_BACKSPACE.into(), pcm)))
        .is_some();
    let backspace_pitch = keys
        .backspace_pitch
        .unwrap_or(if has_backspace { 1.0 } else { 0.88 })
        .clamp(0.25, 4.0);
    Some(KeystrokeProfile {
        count,
        has_enter,
        has_backspace,
        volume: keys.volume.max(0.0),
        pitch_jitter: keys.pitch_jitter.clamp(0.0, 0.5),
        backspace_pitch,
        max_voices: keys.max_voices,
        fade_out_ms: keys.fade_out_ms.min(500),
    })
}

/// Decode every sound of `skin`, with `pack` layered over it (runs on a
/// worker thread). Each sound comes from whichever of the two supplies it.
pub fn load(
    skin: &LoadedSkin,
    pack: Option<&LoadedSoundPack>,
) -> (Bank, KeystrokeProfile, Vec<String>) {
    let mut bank: Bank = Vec::new();
    let mut errors = Vec::new();
    let mut read = |files: &dyn SkinFiles, path: &str| -> Option<Arc<Pcm>> {
        let ext = path.rsplit('.').next().map(str::to_owned);
        match files.read(path) {
            Ok(bytes) => match decode(bytes, ext.as_deref()) {
                Ok(pcm) => Some(Arc::new(pcm)),
                Err(e) => {
                    errors.push(format!("{path}: {e}"));
                    None
                }
            },
            Err(e) => {
                errors.push(format!("{path}: {e}"));
                None
            }
        }
    };
    let own = (&*skin.files, &skin.skin.sounds);
    let from_pack = |defined: fn(&Sounds) -> bool| {
        pack.filter(|p| defined(&p.sounds))
            .map_or(own, |p| (&*p.files, &p.sounds))
    };
    let pack_supplies_typing = pack.is_some_and(|p| supplies_typing(&p.sounds));
    let mut pack_typing_pcms: Vec<Arc<Pcm>> = Vec::new();
    let (files, sounds) = from_pack(supplies_typing);
    if sounds.typing.files.is_empty() {
        for v in 0..DEFAULT_TYPING_VARIANTS {
            bank.push((typing_id(v), Arc::new(synth_click(v))));
        }
    } else {
        for (i, file) in sounds.typing.files.iter().take(255).enumerate() {
            if let Some(pcm) = read(files, file) {
                if pack_supplies_typing {
                    pack_typing_pcms.push(pcm.clone());
                }
                bank.push((typing_id(i as u8), pcm));
            }
        }
    }
    let mut effects: Vec<(&dyn SkinFiles, &String, &String)> = own
        .1
        .se
        .iter()
        .filter(|(name, _)| pack.is_none_or(|p| !p.sounds.se.contains_key(*name)))
        .map(|(name, file)| (own.0, name, file))
        .collect();
    if let Some(p) = pack {
        effects.extend(
            p.sounds
                .se
                .iter()
                .map(|(name, file)| (&*p.files, name, file)),
        );
    }
    for (files, name, file) in effects {
        if let Some(pcm) = read(files, file) {
            bank.push((se_id(name), pcm));
        }
    }
    let (files, sounds) = from_pack(|s| s.open.is_some());
    if let Some(file) = &sounds.open
        && let Some(pcm) = read(files, file)
    {
        bank.push((OPEN.into(), pcm));
    }
    let (files, sounds) = from_pack(|s| s.advance.is_some());
    if let Some(file) = &sounds.advance
        && let Some(pcm) = read(files, file)
    {
        bank.push((ADVANCE.into(), pcm));
    }

    let key_profile = pack
        .filter(|p| supplies_keys(&p.sounds))
        .and_then(|p| decode_key_set(&*p.files, &p.sounds.keys, &mut bank, &mut read))
        .or_else(|| {
            let p = pack?;
            if pack_typing_pcms.is_empty() {
                return None;
            }
            let count = pack_typing_pcms.len().min(255) as u8;
            for (i, pcm) in pack_typing_pcms.into_iter().take(255).enumerate() {
                bank.push((key_normal_id(i as u8), pcm));
            }
            Some(KeystrokeProfile {
                count,
                has_enter: false,
                has_backspace: false,
                volume: 1.0,
                pitch_jitter: p.sounds.typing.pitch_jitter.clamp(0.0, 0.2),
                backspace_pitch: 0.88,
                max_voices: p.sounds.typing.max_voices,
                fade_out_ms: p.sounds.typing.fade_out_ms.min(500),
            })
        })
        .or_else(|| {
            supplies_keys(&skin.skin.sounds)
                .then(|| decode_key_set(&*skin.files, &skin.skin.sounds.keys, &mut bank, &mut read))
                .flatten()
        })
        .unwrap_or_else(|| {
            bank.extend(default_key_bank());
            default_key_profile()
        });

    (bank, key_profile, errors)
}

pub fn install(audio: &AudioHandle, previous: &Bank, next: &Bank) {
    for (id, _) in previous {
        if !next.iter().any(|(n, _)| n == id) {
            audio.unload(id.clone());
        }
    }
    for (id, pcm) in next {
        audio.load(id.clone(), pcm.clone());
    }
}

/// The voice a cue plays, if it plays one, with the sounds in play (the
/// skin's, with any sound pack layered over them).
pub fn voice(cue: &CueKind, sounds: &Sounds) -> Option<Voice> {
    match cue {
        CueKind::TypeSound { variant, seed, .. } => {
            let t = &sounds.typing;
            let r = (seed.wrapping_mul(0x2545_F491) >> 8) as f32 / (1u32 << 24) as f32;
            Some(Voice {
                sound: typing_id(*variant),
                bus: Bus::Typing,
                gain: if t.files.is_empty() { 0.8 } else { t.volume },
                pitch: 1.0 + t.pitch_jitter * (r * 2.0 - 1.0),
            })
        }
        CueKind::Sound { sound, gain } => Some(Voice {
            sound: se_id(sound),
            bus: Bus::Effects,
            gain: *gain,
            pitch: 1.0,
        }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nanatype_theme::{DEFAULT_SKIN, SkinRegistry};

    #[test]
    fn key_sounds_decode() {
        assert_eq!(DEFAULT_MECHANICAL_KEYS.len(), 4 + 2);
        for (id, pcm) in DEFAULT_MECHANICAL_KEYS.iter() {
            assert!(pcm.frames() > 2_000, "{id}");
        }
    }

    #[test]
    fn builtin_sound_packs_decode_typing_and_keys() {
        let skin = SkinRegistry::new(None, "1.0.0").load(DEFAULT_SKIN).unwrap();
        for (id, expected_count, expected_bs_pitch, expected_max_voices, expected_fade) in [
            (BUILTIN_SOUND_PACK_MECHANICAL, 4u8, 0.88, 2u8, 20u16),
            (BUILTIN_SOUND_PACK_BUBBLE, 8u8, 0.80, 1u8, 15u16),
        ] {
            let pack = builtin_sound_pack(id).expect("builtin pack exists");
            assert_eq!(pack.sounds.typing.max_voices, expected_max_voices);
            assert_eq!(pack.sounds.typing.fade_out_ms, expected_fade);
            let (bank, profile, errors) = load(&skin, Some(&pack));
            assert!(errors.is_empty(), "{id}: {errors:?}");
            assert_eq!(profile.count, expected_count);
            assert!(profile.has_enter);
            assert!(profile.has_backspace);
            assert_eq!(profile.backspace_pitch, expected_bs_pitch);
            assert_eq!(profile.max_voices, expected_max_voices);
            assert_eq!(profile.fade_out_ms, expected_fade);
            for v in 0..expected_count {
                assert!(bank.iter().any(|(sid, _)| *sid == typing_id(v)));
                assert!(bank.iter().any(|(sid, _)| *sid == key_normal_id(v)));
            }
            assert!(bank.iter().any(|(sid, _)| sid.as_ref() == KEY_ENTER));
            assert!(bank.iter().any(|(sid, _)| sid.as_ref() == KEY_BACKSPACE));
        }
    }

    #[test]
    fn keys_are_classified_by_logical_name() {
        assert_eq!(Keystroke::of("Enter"), Keystroke::Enter);
        assert_eq!(Keystroke::of("Backspace"), Keystroke::Backspace);
        assert_eq!(Keystroke::of("Delete"), Keystroke::Backspace);
        assert_eq!(Keystroke::of("a"), Keystroke::Normal);
        assert_eq!(Keystroke::of(" "), Keystroke::Normal);
    }

    #[test]
    fn every_voice_names_a_loaded_sound() {
        let skin = SkinRegistry::new(None, "1.0.0").load(DEFAULT_SKIN).unwrap();
        let mut keys = Keys::default();
        for id in [BUILTIN_SOUND_PACK_MECHANICAL, BUILTIN_SOUND_PACK_BUBBLE] {
            let pack = builtin_sound_pack(id).unwrap();
            let (bank, profile, errors) = load(&skin, Some(&pack));
            assert!(errors.is_empty());
            let mut last = keys.voice(&profile, Keystroke::Normal).unwrap().sound;
            for _ in 0..200 {
                let v = keys.voice(&profile, Keystroke::Normal).unwrap();
                assert_ne!(v.sound, last, "never the same recording twice");
                assert!(bank.iter().any(|(sid, _)| *sid == v.sound));
                assert!((0.97..=1.03).contains(&v.pitch));
                last = v.sound;
            }
            for key in [Keystroke::Enter, Keystroke::Backspace] {
                let v = keys.voice(&profile, key).unwrap();
                assert!(bank.iter().any(|(sid, _)| *sid == v.sound), "{}", v.sound);
            }
        }
    }

    #[test]
    fn single_key_and_typing_only_pack_play_safely() {
        let mut keys = Keys::default();
        let single = KeystrokeProfile {
            count: 1,
            has_enter: false,
            has_backspace: false,
            volume: 0.9,
            pitch_jitter: 0.05,
            backspace_pitch: 0.88,
            max_voices: 2,
            fade_out_ms: 20,
        };
        assert_eq!(
            keys.voice(&single, Keystroke::Normal).unwrap().sound,
            key_normal_id(0)
        );
        assert_eq!(
            keys.voice(&single, Keystroke::Enter).unwrap().sound,
            key_normal_id(0)
        );
        let bs = keys.voice(&single, Keystroke::Backspace).unwrap();
        assert_eq!(bs.sound, key_normal_id(0));
        assert_eq!(bs.pitch, 0.88);
    }

    #[test]
    fn load_resolves_keystroke_precedence_and_fallback() {
        let mut skin = SkinRegistry::new(None, "1.0.0").load(DEFAULT_SKIN).unwrap();
        // Default skin has no [sounds.keys]: falls back to built-in mechanical.
        let (bank, profile, errors) = load(&skin, None);
        assert!(errors.is_empty());
        assert_eq!(profile, default_key_profile());
        assert!(bank.iter().any(|(sid, _)| sid.as_ref() == KEY_ENTER));

        // Typing-only pack drives input keystrokes too.
        let typing_only = LoadedSoundPack {
            id: "test.typing".into(),
            sounds: Sounds {
                typing: TypingSound {
                    files: vec!["key-1.wav".into()],
                    pitch_jitter: 0.04,
                    ..TypingSound::default()
                },
                ..Sounds::default()
            },
            files: Arc::new(MemoryFiles::new(&[(
                "key-1.wav",
                MECHANICAL_KEY_FILES[0].1,
            )])),
        };
        let (bank, profile, errors) = load(&skin, Some(&typing_only));
        assert!(errors.is_empty());
        assert_eq!(profile.count, 1);
        assert!(!profile.has_enter);
        assert!(!profile.has_backspace);
        assert!(bank.iter().any(|(sid, _)| *sid == key_normal_id(0)));

        // Skin [sounds.keys] is used when following skin.
        Arc::make_mut(&mut skin.skin).sounds.keys = KeystrokeSounds {
            files: vec!["skin-k1.wav".into(), "skin-k2.wav".into()],
            enter: Some("skin-enter.wav".into()),
            backspace: None,
            volume: 0.8,
            pitch_jitter: 0.02,
            backspace_pitch: None,
            max_voices: 1,
            fade_out_ms: 12,
        };
        skin.files = Arc::new(MemoryFiles::new(&[
            ("skin-k1.wav", BUBBLE_KEY_FILES[0].1),
            ("skin-k2.wav", BUBBLE_KEY_FILES[1].1),
            ("skin-enter.wav", BUBBLE_ENTER_BYTES),
        ]));
        let (bank, profile, errors) = load(&skin, None);
        assert!(errors.is_empty());
        assert_eq!(profile.count, 2);
        assert!(profile.has_enter);
        assert!(!profile.has_backspace);
        assert_eq!(profile.volume, 0.8);
        assert_eq!(profile.backspace_pitch, 0.88);
        assert_eq!(profile.max_voices, 1);
        assert_eq!(profile.fade_out_ms, 12);
        assert!(bank.iter().any(|(sid, _)| sid.as_ref() == KEY_ENTER));
    }
}
