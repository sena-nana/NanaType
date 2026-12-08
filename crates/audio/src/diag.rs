//! Audio engine diagnostics (`audio.*`).

use nanatype_diag::domains::AUDIO;
use nanatype_diag::{EventDescriptor, FieldDescriptor, Severity};

/// The audio output device opened; its name is not recorded.
pub static RUNNING: EventDescriptor = EventDescriptor::new(
    AUDIO,
    1,
    "audio.running",
    Severity::Info,
    &[FieldDescriptor::u64("rate")],
);

/// Opening an audio output stream failed.
pub static OPEN_FAILED: EventDescriptor =
    EventDescriptor::new(AUDIO, 2, "audio.open_failed", Severity::Warn, &[]);

/// An active audio output stream was lost or invalidated.
pub static STREAM_LOST: EventDescriptor =
    EventDescriptor::new(AUDIO, 3, "audio.stream_lost", Severity::Warn, &[]);

pub static EVENTS: &[&EventDescriptor] = &[&RUNNING, &OPEN_FAILED, &STREAM_LOST];
