//! Reveal timing for dialogue lines.
//!
//! A line is compiled once into a [`Timeline`]: per-unit reveal offsets and
//! timed cues (typing sounds, sound effects, expressions, shakes), split into
//! segments at pause and page markers. The [`Player`] then walks segments with
//! an injected millisecond clock and emits [`PlayerEffect`]s; it never sleeps
//! and never polls. The renderer animates a whole segment from one schedule,
//! so nothing ticks per character on the UI thread.

#![forbid(unsafe_code)]

mod mirror;
mod pacing;
mod player;
mod queue;
mod timeline;

#[cfg(test)]
mod tests;

pub use mirror::{
    MirrorDelta, mirror_delta, mirror_delta_slices, mirror_matches, mirror_matches_slices,
    mirror_offsets,
};
pub use nanatype_model::{PacingParams, PunctPauses, TypingSoundRule};
pub use pacing::{TypingClickFilter, delay_ms};
pub use player::{
    ExitAction, ExitStyle, Phase, PlaybackProfile, Player, PlayerEffect, RevealSnapshot,
    SPEECH_WAIT_MS, WakeReason,
};
pub use queue::{LineQueue, QueueDecision, QueuePolicy};
pub use timeline::{Cue, CueKind, Segment, SegmentEnd, Timeline, compile};
