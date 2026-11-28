//! Speech capture and recognition diagnostics (docs/logging.md).
//! Device names and dictation text are never recorded.

use nanatype_diag::domains::SPEECH;
use nanatype_diag::{EventDescriptor, FieldDescriptor, Severity};

pub static INVENTORY: EventDescriptor = EventDescriptor::new(
    SPEECH,
    1,
    "speech.inventory",
    Severity::Info,
    &[
        FieldDescriptor::u64("devices"),
        FieldDescriptor::u64("languages"),
        FieldDescriptor::u64("skipped"),
    ],
);
pub static INVENTORY_FAILED: EventDescriptor =
    EventDescriptor::new(SPEECH, 2, "speech.inventory_failed", Severity::Warn, &[]);
pub static CAPTURE_OPENED: EventDescriptor = EventDescriptor::new(
    SPEECH,
    3,
    "speech.capture_opened",
    Severity::Info,
    &[
        FieldDescriptor::u64("rate"),
        FieldDescriptor::u64("channels"),
        FieldDescriptor::bool("default_device"),
    ],
);
pub static ERROR: EventDescriptor = EventDescriptor::new(
    SPEECH,
    4,
    "speech.error",
    Severity::Warn,
    &[FieldDescriptor::bool("has_detail")],
);

pub static EVENTS: &[&EventDescriptor] = &[&INVENTORY, &INVENTORY_FAILED, &CAPTURE_OPENED, &ERROR];
