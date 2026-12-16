//! Audio & effect manifest specs (`Sounds`, `TypingSound`, `KeystrokeSounds`, `EffectDefaults`).

use nanatype_model::TypingSoundRule;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TypingSound {
    pub files: Vec<String>,
    pub volume: f32,
    pub pitch_jitter: f32,
    pub every_n: u8,
    pub min_interval_ms: u16,
    pub skip_punct: bool,
    /// Maximum concurrently active typing voices before older ones fade out; `0` = unlimited.
    pub max_voices: u8,
    /// Rapid fade-out duration in milliseconds when an older voice is choked.
    pub fade_out_ms: u16,
}

impl Default for TypingSound {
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

impl TypingSound {
    pub fn rule(&self, enabled: bool) -> TypingSoundRule {
        TypingSoundRule {
            enabled,
            every_n: self.every_n.max(1),
            skip_space: true,
            skip_punct: self.skip_punct,
            min_interval_ms: self.min_interval_ms,
            variants: self.files.len().clamp(1, 255) as u8,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct KeystrokeSounds {
    pub files: Vec<String>,
    pub enter: Option<String>,
    pub backspace: Option<String>,
    pub volume: f32,
    pub pitch_jitter: f32,
    /// Pitch multiplier for Backspace; defaults to `1.0` when `backspace` is
    /// provided and `0.88` when Backspace falls back to another recording.
    pub backspace_pitch: Option<f32>,
    /// Maximum concurrently active keystroke voices before older ones fade out; `0` = unlimited.
    pub max_voices: u8,
    /// Rapid fade-out duration in milliseconds when an older voice is choked.
    pub fade_out_ms: u16,
}

impl Default for KeystrokeSounds {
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

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Sounds {
    pub typing: TypingSound,
    pub keys: KeystrokeSounds,
    /// Played when a line starts.
    pub open: Option<String>,
    /// Played on continue.
    pub advance: Option<String>,
    /// Named effects for `[se=name]`.
    pub se: BTreeMap<String, String>,
}

/// Skin defaults for per-character effects. Markup `amp`/`speed` multiply these.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EffectDefaults {
    pub shake_px: f32,
    pub shake_hz: f32,
    pub wave_px: f32,
    pub wave_period_s: f32,
    pub jump_px: f32,
    pub jump_period_s: f32,
    pub pulse_amount: f32,
    pub pulse_period_s: f32,
    pub flicker_amount: f32,
    pub flicker_hz: f32,
    pub rainbow_period_s: f32,
    pub screen_shake_px: f32,
    /// Smallest contrast ratio a coloured run may have against the box
    /// colour before it gets a 1.5px outline in the skin's darkest (or
    /// lightest) ink. `0` turns the guard off.
    pub contrast_guard: f32,
}

impl Default for EffectDefaults {
    fn default() -> Self {
        Self {
            shake_px: 1.6,
            shake_hz: 14.0,
            wave_px: 3.0,
            wave_period_s: 1.2,
            jump_px: 6.0,
            jump_period_s: 0.9,
            pulse_amount: 0.12,
            pulse_period_s: 1.0,
            flicker_amount: 1.0,
            flicker_hz: 8.0,
            rainbow_period_s: 2.4,
            screen_shake_px: 6.0,
            contrast_guard: 0.0,
        }
    }
}
