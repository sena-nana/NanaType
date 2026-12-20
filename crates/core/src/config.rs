use std::collections::BTreeSet;

use nanatype_model::{Document, Entrance, EntranceKind, LineMeta, Overflow, Speaker};
use nanatype_playback::{ExitStyle, PacingParams, PlaybackProfile, TypingSoundRule};
use nanatype_settings::{
    Character, HistorySync, InputMode, InputPresence, PlaybackSettings, Settings,
};

/// Click variants the host provides when a skin has no typing sounds.
pub const DEFAULT_TYPING_VARIANTS: u8 = 3;

/// Narrow projection of [`Settings`] containing only the fields [`crate::Core`] observes.
#[derive(Debug, Clone, PartialEq)]
pub struct CoreConfig {
    pub input_mode: InputMode,
    pub input_presence: InputPresence,
    pub characters: Vec<Character>,
    pub active_character: usize,
    pub playback: PlaybackSettings,
    pub typing_sound: bool,
    pub advanced_effects: bool,
    pub history_cap: usize,
    pub history_sync: HistorySync,
    pub separate_danmaku: bool,
    /// Auto-match rules dressing what is sent (`nanatype_markup::rules`).
    pub text_rules: std::sync::Arc<nanatype_markup::rules::Rules>,
}

impl From<&Settings> for CoreConfig {
    fn from(s: &Settings) -> Self {
        Self {
            input_mode: s.general.input_mode,
            input_presence: s.general.input_presence,
            characters: s.general.characters.clone(),
            active_character: s.general.character,
            playback: s.playback.clone(),
            typing_sound: s.sound.typing,
            advanced_effects: s.skin.advanced_effects,
            history_cap: s.history.max_items.max(1) as usize,
            history_sync: s.history.sync,
            separate_danmaku: s.history.chat.separate,
            text_rules: std::sync::Arc::new(text_rules(s)),
        }
    }
}

/// The auto-match rules in effect, compiled.
pub fn text_rules(s: &Settings) -> nanatype_markup::rules::Rules {
    nanatype_markup::rules::Rules::new(s.text_match.active_rules().map(|r| {
        nanatype_markup::rules::RuleSpec {
            pattern: &r.pattern,
            ignore_case: r.ignore_case,
            look: &r.look,
            alert: r.alert,
        }
    }))
}

impl CoreConfig {
    pub fn active_character(&self) -> Character {
        nanatype_settings::active_character(&self.characters, self.active_character)
    }

    pub fn character_named(&self, key: &str) -> Option<&Character> {
        nanatype_settings::character_named(&self.characters, key)
    }

    pub(crate) fn active_speaker(&self, portrait: Option<String>) -> Speaker {
        Speaker {
            portrait,
            ..self.active_character().speaker()
        }
    }

    pub(crate) fn speaker_for(
        &self,
        meta: &LineMeta,
        override_speaker: Option<&Speaker>,
        portrait: Option<String>,
    ) -> Speaker {
        if let Some(character) = meta
            .speaker
            .as_deref()
            .and_then(|k| self.character_named(k))
        {
            return Speaker {
                portrait,
                ..character.speaker()
            };
        }
        if let Some(speaker) = override_speaker {
            let mut speaker = speaker.clone();
            speaker.portrait = portrait;
            return speaker;
        }
        self.active_speaker(portrait)
    }

    pub(crate) fn pacing(&self, skin: &SkinCapabilities) -> PacingParams {
        PacingParams {
            punctuation_pauses: self.playback.punctuation_pauses,
            speed_scale: self.playback.speed_scale,
            typing: self.playback.typing,
            ..skin.pacing
        }
    }

    pub(crate) fn sound_rule(&self, skin: &SkinCapabilities) -> TypingSoundRule {
        TypingSoundRule {
            enabled: self.typing_sound,
            ..skin.typing_sound
        }
    }

    pub(crate) fn entrance_for(&self, doc: &Document, skin: &SkinCapabilities) -> Entrance {
        if let Some(entrance) = doc.entrance() {
            return entrance;
        }
        let kind = self.playback.entrance.unwrap_or(skin.default_entrance.kind);
        Entrance {
            kind,
            ms: if kind == EntranceKind::None {
                0
            } else {
                skin.default_entrance.ms.max(1)
            },
        }
    }

    pub(crate) fn transitions_enabled(&self, reduced_motion: bool) -> bool {
        self.advanced_effects && !self.playback.reduced_motion && !reduced_motion
    }

    pub(crate) fn intro_ms(
        &self,
        doc: &Document,
        entrance: Entrance,
        skin: &SkinCapabilities,
        reduced_motion: bool,
    ) -> u32 {
        if self.playback.reduced_motion || reduced_motion {
            return 0;
        }
        let mut ms = u32::from(entrance.ms);
        if self.transitions_enabled(reduced_motion)
            && self.playback.entrance.is_none()
            && doc.entrance().is_none()
            && let Some(scramble_ms) = skin.scramble_intro_ms
        {
            // Substitution, then the glyph's brief flash.
            ms = ms.max(u32::from(scramble_ms) + u32::from(skin.scramble_flash_ms));
        }
        ms
    }

    pub(crate) fn exit_style(&self, skin: &SkinCapabilities, reduced_motion: bool) -> ExitStyle {
        if self.transitions_enabled(reduced_motion)
            && let Some(ms) = skin.exit_ms
            && ms > 0
        {
            ExitStyle::Presentation { ms }
        } else {
            ExitStyle::Instant
        }
    }

    pub(crate) fn playback_profile(
        &self,
        meta: &LineMeta,
        doc: &Document,
        entrance: Entrance,
        skin: &SkinCapabilities,
        reduced_motion: bool,
    ) -> PlaybackProfile {
        PlaybackProfile {
            intro_ms: self.intro_ms(doc, entrance, skin, reduced_motion),
            exit: self.exit_style(skin, reduced_motion),
            after: meta.after.unwrap_or(self.playback.after),
            auto_advance_ms: meta.auto_advance_ms,
        }
    }
}

/// Capabilities of the active skin observed by [`crate::Core`].
#[derive(Debug, Clone, PartialEq)]
pub struct SkinCapabilities {
    pub pacing: PacingParams,
    pub typing_sound: TypingSoundRule,
    pub has_open_sound: bool,
    pub has_advance_sound: bool,
    pub portrait_variants: BTreeSet<String>,
    pub overflow: Overflow,
    pub overflow_auto_ms: Option<u32>,
    pub default_entrance: Entrance,
    pub exit_ms: Option<u16>,
    pub scramble_intro_ms: Option<u16>,
    pub scramble_flash_ms: u16,
}

impl Default for SkinCapabilities {
    fn default() -> Self {
        let typing_sound = TypingSoundRule {
            variants: DEFAULT_TYPING_VARIANTS,
            ..TypingSoundRule::default()
        };
        Self {
            pacing: PacingParams::default(),
            typing_sound,
            has_open_sound: false,
            has_advance_sound: false,
            portrait_variants: BTreeSet::new(),
            overflow: Overflow::default(),
            overflow_auto_ms: None,
            default_entrance: Entrance {
                kind: EntranceKind::None,
                ms: 0,
            },
            exit_ms: None,
            scramble_intro_ms: None,
            scramble_flash_ms: 0,
        }
    }
}
