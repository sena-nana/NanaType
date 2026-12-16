use nanatype_model::{CharClass, Pace, PacingParams, PunctKind, TypingSoundRule};

use crate::timeline::{Cue, CueKind};

/// Reveal delay after a unit of `class` inside a span paced by `pace`.
pub fn delay_ms(pacing: &PacingParams, class: CharClass, pace: Pace) -> u32 {
    if !pacing.typing {
        return 0;
    }
    let base = f32::from(pacing.base_ms.max(1));
    let beat = match class {
        CharClass::Cjk => base * pacing.cjk_factor.max(0.0),
        CharClass::Latin | CharClass::Atom => base,
        CharClass::Space => f32::from(pacing.space_ms),
        CharClass::Punct(kind) => {
            let extra = if pacing.punctuation_pauses {
                match kind {
                    PunctKind::Comma => pacing.punct.comma_ms,
                    PunctKind::Stop => pacing.punct.stop_ms,
                    PunctKind::Ellipsis => pacing.punct.ellipsis_ms,
                    PunctKind::Other => 0,
                }
            } else {
                0
            };
            base + f32::from(extra)
        }
    };
    let ms = match pace {
        Pace::Inherit => beat * pacing.speed_scale.max(0.0),
        Pace::Scale(scale) => beat * scale.max(0.0) * pacing.speed_scale.max(0.0),
        Pace::FixedMs(ms) => f32::from(ms),
        Pace::Instant => 0.0,
    };
    ms.round().clamp(0.0, 60_000.0) as u32
}

/// Shared typing-click emitter for both compiled timelines and live mirror mode.
#[derive(Debug, Clone)]
pub struct TypingClickFilter {
    rule: TypingSoundRule,
    eligible: u32,
    last_click: Option<u32>,
    variant: u8,
}

impl TypingClickFilter {
    pub fn new(rule: TypingSoundRule) -> Self {
        Self {
            rule,
            eligible: 0,
            last_click: None,
            variant: 0,
        }
    }

    /// Reset the minimum-interval gate (e.g. at a pause or page boundary).
    pub fn reset_interval(&mut self) {
        self.last_click = None;
    }

    /// Advance the filter for `unit` of `class` revealed at `at_ms`.
    pub fn next(&mut self, unit: u32, class: CharClass, at_ms: u32) -> Option<Cue> {
        if !self.rule.enabled
            || (self.rule.skip_space && class == CharClass::Space)
            || (self.rule.skip_punct && matches!(class, CharClass::Punct(_)))
        {
            return None;
        }
        let due = self
            .eligible
            .is_multiple_of(u32::from(self.rule.every_n.max(1)));
        self.eligible += 1;
        let spaced = self
            .last_click
            .is_none_or(|t| at_ms.saturating_sub(t) >= u32::from(self.rule.min_interval_ms));
        if !due || !spaced {
            return None;
        }
        let variant = self.variant;
        self.variant = (self.variant + 1) % self.rule.variants.max(1);
        self.last_click = Some(at_ms);
        Some(Cue {
            at_ms,
            kind: CueKind::TypeSound {
                unit,
                variant,
                seed: unit.wrapping_mul(0x9E37_79B9),
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delay_ms_handles_typing_toggle_scripts_punctuation_and_paces() {
        let params = PacingParams::default();
        assert_eq!(delay_ms(&params, CharClass::Latin, Pace::Inherit), 50);
        assert_eq!(delay_ms(&params, CharClass::Cjk, Pace::Inherit), 100);
        assert_eq!(
            delay_ms(&params, CharClass::Punct(PunctKind::Comma), Pace::Inherit),
            170
        );
        assert_eq!(delay_ms(&params, CharClass::Latin, Pace::FixedMs(12)), 12);
        assert_eq!(delay_ms(&params, CharClass::Cjk, Pace::Instant), 0);

        let instant = PacingParams {
            typing: false,
            ..params
        };
        assert_eq!(delay_ms(&instant, CharClass::Cjk, Pace::Inherit), 0);
    }
}
