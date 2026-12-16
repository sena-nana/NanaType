//! Sound bank assembly, synthesized soft clicks, built-in keystroke sets,
//! and keystroke voice picking.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::{Arc, LazyLock};

use crate::{AudioHandle, Bus, Pcm, SoundId, Voice, decode};

pub type Bank = Vec<(SoundId, Arc<Pcm>)>;

pub const BUILTIN_MECHANICAL_ID: &str = "nanatype.sound.mechanical";
pub const BUILTIN_BUBBLE_ID: &str = "nanatype.sound.bubble";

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
                include_bytes!(concat!("../../../app/assets/sounds/keys/", $dir, "/key-", $n, ".wav"))
                    .as_slice(),
            )
        ),+]
    };
}

const MECHANICAL_KEY_FILES: &[(&str, &[u8])] = key_assets!("mechanical": 1, 2, 3, 4);
const MECHANICAL_ENTER_BYTES: &[u8] =
    include_bytes!("../../../app/assets/sounds/keys/mechanical/enter.wav");

const BUBBLE_KEY_FILES: &[(&str, &[u8])] = key_assets!("bubble": 1, 2, 3, 4, 5, 6, 7, 8);
const BUBBLE_ENTER_BYTES: &[u8] =
    include_bytes!("../../../app/assets/sounds/keys/bubble/enter.wav");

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

/// Pure metadata + embedded WAV bytes for a built-in sound pack.
#[derive(Debug, Clone)]
pub struct BuiltinSoundPack {
    pub id: &'static str,
    pub typing: TypingSpec,
    pub keys: KeysSpec,
    pub assets: &'static [(&'static str, &'static [u8])],
}

#[derive(Debug, Clone)]
pub struct TypingSpec {
    pub files: Vec<String>,
    pub volume: f32,
    pub pitch_jitter: f32,
    pub every_n: u8,
    pub min_interval_ms: u16,
    pub skip_punct: bool,
    pub max_voices: u8,
    pub fade_out_ms: u16,
}

#[derive(Debug, Clone)]
pub struct KeysSpec {
    pub files: Vec<String>,
    pub enter: Option<String>,
    pub backspace: Option<String>,
    pub volume: f32,
    pub pitch_jitter: f32,
    pub backspace_pitch: Option<f32>,
    pub max_voices: u8,
    pub fade_out_ms: u16,
}

#[derive(Debug, Clone, Default)]
pub struct SoundSet {
    pub typing: TypingSpec,
    pub keys: KeysSpec,
    pub open: Option<String>,
    pub advance: Option<String>,
    pub se: BTreeMap<String, String>,
}

impl Default for TypingSpec {
    fn default() -> Self {
        Self {
            files: Vec::new(),
            volume: 0.6,
            pitch_jitter: 0.05,
            every_n: 1,
            min_interval_ms: 30,
            skip_punct: true,
            max_voices: 1,
            fade_out_ms: 15,
        }
    }
}

impl Default for KeysSpec {
    fn default() -> Self {
        Self {
            files: Vec::new(),
            enter: None,
            backspace: None,
            volume: 1.0,
            pitch_jitter: 0.03,
            backspace_pitch: None,
            max_voices: 2,
            fade_out_ms: 20,
        }
    }
}

impl SoundSet {
    pub fn supplies_typing(&self) -> bool {
        !self.typing.files.is_empty()
    }

    pub fn supplies_keys(&self) -> bool {
        !self.keys.files.is_empty()
    }
}

pub const BUILTIN_PACK_ROWS: &[(&str, &str)] = &[
    (
        BUILTIN_MECHANICAL_ID,
        "playback-keystroke-scheme-mechanical",
    ),
    (BUILTIN_BUBBLE_ID, "playback-keystroke-scheme-bubble"),
];

pub fn builtin_sound_pack(id: &str) -> Option<BuiltinSoundPack> {
    match id {
        BUILTIN_MECHANICAL_ID => {
            let key_names: Vec<String> = MECHANICAL_KEY_FILES
                .iter()
                .map(|(name, _)| (*name).to_owned())
                .collect();
            Some(BuiltinSoundPack {
                id: BUILTIN_MECHANICAL_ID,
                typing: TypingSpec {
                    files: key_names.clone(),
                    volume: 0.7,
                    pitch_jitter: 0.03,
                    every_n: 1,
                    min_interval_ms: 30,
                    skip_punct: true,
                    max_voices: 2,
                    fade_out_ms: 20,
                },
                keys: KeysSpec {
                    files: key_names,
                    enter: Some("enter.wav".into()),
                    backspace: Some("enter.wav".into()),
                    volume: 1.0,
                    pitch_jitter: 0.03,
                    backspace_pitch: Some(0.88),
                    max_voices: 2,
                    fade_out_ms: 20,
                },
                assets: &MECHANICAL_PACK_ASSETS,
            })
        }
        BUILTIN_BUBBLE_ID => {
            let key_names: Vec<String> = BUBBLE_KEY_FILES
                .iter()
                .map(|(name, _)| (*name).to_owned())
                .collect();
            Some(BuiltinSoundPack {
                id: BUILTIN_BUBBLE_ID,
                typing: TypingSpec {
                    files: key_names.clone(),
                    volume: 0.7,
                    pitch_jitter: 0.03,
                    every_n: 1,
                    min_interval_ms: 30,
                    skip_punct: true,
                    max_voices: 1,
                    fade_out_ms: 15,
                },
                keys: KeysSpec {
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
                assets: &BUBBLE_PACK_ASSETS,
            })
        }
        _ => None,
    }
}

const MECHANICAL_PACK_ASSETS: [(&str, &[u8]); 5] = [
    MECHANICAL_KEY_FILES[0],
    MECHANICAL_KEY_FILES[1],
    MECHANICAL_KEY_FILES[2],
    MECHANICAL_KEY_FILES[3],
    ("enter.wav", MECHANICAL_ENTER_BYTES),
];

const BUBBLE_PACK_ASSETS: [(&str, &[u8]); 9] = [
    BUBBLE_KEY_FILES[0],
    BUBBLE_KEY_FILES[1],
    BUBBLE_KEY_FILES[2],
    BUBBLE_KEY_FILES[3],
    BUBBLE_KEY_FILES[4],
    BUBBLE_KEY_FILES[5],
    BUBBLE_KEY_FILES[6],
    BUBBLE_KEY_FILES[7],
    ("enter.wav", BUBBLE_ENTER_BYTES),
];

/// Abstract file byte reader for skin and sound-pack bundles.
pub trait SoundFileSource {
    fn read_sound(&self, path: &str) -> Result<Vec<u8>, String>;
}

pub struct SoundSource<'a> {
    pub sounds: &'a SoundSet,
    pub files: &'a dyn SoundFileSource,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SoundLoadError {
    Read { path: String, detail: String },
    Decode { path: String, detail: String },
}

impl fmt::Display for SoundLoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Read { path, detail } | Self::Decode { path, detail } => {
                write!(f, "{path}: {detail}")
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct LoadOutcome {
    pub bank: Bank,
    pub keystroke_profile: KeystrokeProfile,
    pub errors: Vec<SoundLoadError>,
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
pub fn synth_click(variant: u8) -> Pcm {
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
    files: &dyn SoundFileSource,
    keys: &KeysSpec,
    bank: &mut Bank,
    read: &mut impl FnMut(&dyn SoundFileSource, &str) -> Option<Arc<Pcm>>,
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
    skin: &SoundSource<'_>,
    pack: Option<&SoundSource<'_>>,
    default_typing_variants: u8,
) -> LoadOutcome {
    let mut bank: Bank = Vec::new();
    let mut errors = Vec::new();
    let mut read = |files: &dyn SoundFileSource, path: &str| -> Option<Arc<Pcm>> {
        let ext = path.rsplit('.').next().map(str::to_owned);
        match files.read_sound(path) {
            Ok(bytes) => match decode(bytes, ext.as_deref()) {
                Ok(pcm) => Some(Arc::new(pcm)),
                Err(e) => {
                    errors.push(SoundLoadError::Decode {
                        path: path.to_owned(),
                        detail: e.to_string(),
                    });
                    None
                }
            },
            Err(detail) => {
                errors.push(SoundLoadError::Read {
                    path: path.to_owned(),
                    detail,
                });
                None
            }
        }
    };
    let own = (skin.files, skin.sounds);
    let from_pack = |defined: fn(&SoundSet) -> bool| {
        pack.filter(|p| defined(p.sounds))
            .map_or(own, |p| (p.files, p.sounds))
    };
    let pack_supplies_typing = pack.is_some_and(|p| p.sounds.supplies_typing());
    let mut pack_typing_pcms: Vec<Arc<Pcm>> = Vec::new();
    let (files, sounds) = from_pack(SoundSet::supplies_typing);
    if sounds.typing.files.is_empty() {
        for v in 0..default_typing_variants {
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
    let mut effects: Vec<(&dyn SoundFileSource, &String, &String)> = own
        .1
        .se
        .iter()
        .filter(|(name, _)| pack.is_none_or(|p| !p.sounds.se.contains_key(*name)))
        .map(|(name, file)| (own.0, name, file))
        .collect();
    if let Some(p) = pack {
        effects.extend(p.sounds.se.iter().map(|(name, file)| (p.files, name, file)));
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
        .filter(|p| p.sounds.supplies_keys())
        .and_then(|p| decode_key_set(p.files, &p.sounds.keys, &mut bank, &mut read))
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
            skin.sounds
                .supplies_keys()
                .then(|| decode_key_set(skin.files, &skin.sounds.keys, &mut bank, &mut read))
                .flatten()
        })
        .unwrap_or_else(|| {
            bank.extend(default_key_bank());
            default_key_profile()
        });

    LoadOutcome {
        bank,
        keystroke_profile: key_profile,
        errors,
    }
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

pub fn typing_voice(typing: &TypingSpec, variant: u8, seed: u32) -> Voice {
    let r = (seed.wrapping_mul(0x2545_F491) >> 8) as f32 / (1u32 << 24) as f32;
    Voice {
        sound: typing_id(variant),
        bus: Bus::Typing,
        gain: if typing.files.is_empty() {
            0.8
        } else {
            typing.volume
        },
        pitch: 1.0 + typing.pitch_jitter * (r * 2.0 - 1.0),
    }
}

pub fn effect_voice(sound: &str, gain: f32) -> Voice {
    Voice {
        sound: se_id(sound),
        bus: Bus::Effects,
        gain,
        pitch: 1.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct MemorySource<'a>(&'a [(&'static str, &'static [u8])]);

    impl SoundFileSource for MemorySource<'_> {
        fn read_sound(&self, path: &str) -> Result<Vec<u8>, String> {
            self.0
                .iter()
                .find(|(name, _)| *name == path)
                .map(|(_, bytes)| bytes.to_vec())
                .ok_or_else(|| format!("missing {path}"))
        }
    }

    fn builtin_source(id: &str) -> (SoundSet, MemorySource<'static>) {
        let p = builtin_sound_pack(id).expect("builtin pack exists");
        (
            SoundSet {
                typing: p.typing,
                keys: p.keys,
                ..SoundSet::default()
            },
            MemorySource(p.assets),
        )
    }

    #[test]
    fn key_sounds_decode() {
        assert_eq!(DEFAULT_MECHANICAL_KEYS.len(), 4 + 2);
        for (id, pcm) in DEFAULT_MECHANICAL_KEYS.iter() {
            assert!(pcm.frames() > 2_000, "{id}");
        }
    }

    #[test]
    fn builtin_sound_packs_decode_typing_and_keys() {
        let empty = SoundSet::default();
        let empty_files = MemorySource(&[]);
        let skin = SoundSource {
            sounds: &empty,
            files: &empty_files,
        };
        for (id, expected_count, expected_bs_pitch, expected_max_voices, expected_fade) in [
            (BUILTIN_MECHANICAL_ID, 4u8, 0.88, 2u8, 20u16),
            (BUILTIN_BUBBLE_ID, 8u8, 0.80, 1u8, 15u16),
        ] {
            let (pack_sounds, pack_files) = builtin_source(id);
            assert_eq!(pack_sounds.typing.max_voices, expected_max_voices);
            assert_eq!(pack_sounds.typing.fade_out_ms, expected_fade);
            let outcome = load(
                &skin,
                Some(&SoundSource {
                    sounds: &pack_sounds,
                    files: &pack_files,
                }),
                3,
            );
            assert!(outcome.errors.is_empty(), "{id}: {:?}", outcome.errors);
            let p = outcome.keystroke_profile;
            assert_eq!(p.count, expected_count);
            assert!(p.has_enter);
            assert!(p.has_backspace);
            assert_eq!(p.backspace_pitch, expected_bs_pitch);
            assert_eq!(p.max_voices, expected_max_voices);
            assert_eq!(p.fade_out_ms, expected_fade);
            for v in 0..expected_count {
                assert!(outcome.bank.iter().any(|(sid, _)| *sid == typing_id(v)));
                assert!(outcome.bank.iter().any(|(sid, _)| *sid == key_normal_id(v)));
            }
            assert!(
                outcome
                    .bank
                    .iter()
                    .any(|(sid, _)| sid.as_ref() == KEY_ENTER)
            );
            assert!(
                outcome
                    .bank
                    .iter()
                    .any(|(sid, _)| sid.as_ref() == KEY_BACKSPACE)
            );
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
        let empty = SoundSet::default();
        let empty_files = MemorySource(&[]);
        let skin = SoundSource {
            sounds: &empty,
            files: &empty_files,
        };
        let mut keys = Keys::default();
        for id in [BUILTIN_MECHANICAL_ID, BUILTIN_BUBBLE_ID] {
            let (pack_sounds, pack_files) = builtin_source(id);
            let outcome = load(
                &skin,
                Some(&SoundSource {
                    sounds: &pack_sounds,
                    files: &pack_files,
                }),
                3,
            );
            assert!(outcome.errors.is_empty());
            let mut last = keys
                .voice(&outcome.keystroke_profile, Keystroke::Normal)
                .unwrap()
                .sound;
            for _ in 0..200 {
                let v = keys
                    .voice(&outcome.keystroke_profile, Keystroke::Normal)
                    .unwrap();
                assert_ne!(v.sound, last, "never the same recording twice");
                assert!(outcome.bank.iter().any(|(sid, _)| *sid == v.sound));
                assert!((0.97..=1.03).contains(&v.pitch));
                last = v.sound;
            }
            for key in [Keystroke::Enter, Keystroke::Backspace] {
                let v = keys.voice(&outcome.keystroke_profile, key).unwrap();
                assert!(
                    outcome.bank.iter().any(|(sid, _)| *sid == v.sound),
                    "{}",
                    v.sound
                );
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
        let default_sounds = SoundSet::default();
        let empty_files = MemorySource(&[]);
        // Default skin has no [sounds.keys]: falls back to built-in mechanical.
        let outcome = load(
            &SoundSource {
                sounds: &default_sounds,
                files: &empty_files,
            },
            None,
            3,
        );
        assert!(outcome.errors.is_empty());
        assert_eq!(outcome.keystroke_profile, default_key_profile());
        assert!(
            outcome
                .bank
                .iter()
                .any(|(sid, _)| sid.as_ref() == KEY_ENTER)
        );

        // Typing-only pack drives input keystrokes too.
        let typing_only = SoundSet {
            typing: TypingSpec {
                files: vec!["key-1.wav".into()],
                pitch_jitter: 0.04,
                ..TypingSpec::default()
            },
            ..SoundSet::default()
        };
        let typing_files = MemorySource(&[("key-1.wav", MECHANICAL_KEY_FILES[0].1)]);
        let outcome = load(
            &SoundSource {
                sounds: &default_sounds,
                files: &empty_files,
            },
            Some(&SoundSource {
                sounds: &typing_only,
                files: &typing_files,
            }),
            3,
        );
        assert!(outcome.errors.is_empty());
        assert_eq!(outcome.keystroke_profile.count, 1);
        assert!(!outcome.keystroke_profile.has_enter);
        assert!(!outcome.keystroke_profile.has_backspace);
        assert!(outcome.bank.iter().any(|(sid, _)| *sid == key_normal_id(0)));

        // Skin [sounds.keys] is used when following skin.
        let skin_sounds = SoundSet {
            keys: KeysSpec {
                files: vec!["skin-k1.wav".into(), "skin-k2.wav".into()],
                enter: Some("skin-enter.wav".into()),
                backspace: None,
                volume: 0.8,
                pitch_jitter: 0.02,
                backspace_pitch: None,
                max_voices: 1,
                fade_out_ms: 12,
            },
            ..SoundSet::default()
        };
        let skin_files = MemorySource(&[
            ("skin-k1.wav", BUBBLE_KEY_FILES[0].1),
            ("skin-k2.wav", BUBBLE_KEY_FILES[1].1),
            ("skin-enter.wav", BUBBLE_ENTER_BYTES),
        ]);
        let outcome = load(
            &SoundSource {
                sounds: &skin_sounds,
                files: &skin_files,
            },
            None,
            3,
        );
        assert!(outcome.errors.is_empty());
        let p = outcome.keystroke_profile;
        assert_eq!(p.count, 2);
        assert!(p.has_enter);
        assert!(!p.has_backspace);
        assert_eq!(p.volume, 0.8);
        assert_eq!(p.backspace_pitch, 0.88);
        assert_eq!(p.max_voices, 1);
        assert_eq!(p.fade_out_ms, 12);
        assert!(
            outcome
                .bank
                .iter()
                .any(|(sid, _)| sid.as_ref() == KEY_ENTER)
        );
    }
}
