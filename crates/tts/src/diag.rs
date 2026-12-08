//! Operating-system TTS diagnostics (`tts.*`).

use nanatype_diag::domains::TTS;
use nanatype_diag::{EventDescriptor, FieldDescriptor, Severity};

/// No platform TTS engine could be created when a line was requested.
pub static ENGINE_UNAVAILABLE: EventDescriptor =
    EventDescriptor::new(TTS, 1, "tts.engine_unavailable", Severity::Warn, &[]);

/// The TTS engine reported an error while speaking an utterance.
pub static UTTERANCE_ERROR: EventDescriptor = EventDescriptor::new(
    TTS,
    2,
    "tts.utterance_error",
    Severity::Warn,
    &[FieldDescriptor::u64("utterance_id")],
);

pub static EVENTS: &[&EventDescriptor] = &[&ENGINE_UNAVAILABLE, &UTTERANCE_ERROR];
