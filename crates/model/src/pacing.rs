use serde::{Deserialize, Serialize};

/// Extra pause after punctuation, on top of the base delay.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PunctPauses {
    pub comma_ms: u16,
    pub stop_ms: u16,
    pub ellipsis_ms: u16,
}

impl Default for PunctPauses {
    fn default() -> Self {
        Self {
            comma_ms: 120,
            stop_ms: 260,
            ellipsis_ms: 300,
        }
    }
}

/// How fast characters reveal. The skin provides defaults; settings scale them.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PacingParams {
    /// Delay after a Latin character.
    pub base_ms: u16,
    /// CJK characters wait this many base delays (two beats by default).
    pub cjk_factor: f32,
    pub space_ms: u16,
    pub punct: PunctPauses,
    pub punctuation_pauses: bool,
    /// Global multiplier from settings; `0.5` is twice as fast.
    pub speed_scale: f32,
    /// `false` shows each segment at once (typing simulation off).
    pub typing: bool,
}

impl Default for PacingParams {
    fn default() -> Self {
        Self {
            base_ms: 50,
            cjk_factor: 2.0,
            space_ms: 50,
            punct: PunctPauses::default(),
            punctuation_pauses: true,
            speed_scale: 1.0,
            typing: true,
        }
    }
}

/// Which revealed units click.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TypingSoundRule {
    pub enabled: bool,
    /// Click on every n-th eligible unit.
    pub every_n: u8,
    pub skip_space: bool,
    pub skip_punct: bool,
    /// Two clicks closer than this collapse into one (instant spans).
    pub min_interval_ms: u16,
    /// Number of sample variants to rotate through.
    pub variants: u8,
}

impl Default for TypingSoundRule {
    fn default() -> Self {
        Self {
            enabled: true,
            every_n: 1,
            skip_space: true,
            skip_punct: true,
            min_interval_ms: 30,
            variants: 1,
        }
    }
}
