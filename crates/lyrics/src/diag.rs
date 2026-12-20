use nanatype_diag::domains::LYRICS;
use nanatype_diag::{EventDescriptor, FieldDescriptor, Severity};

pub static SESSION_POLL_FAILED: EventDescriptor =
    EventDescriptor::new(LYRICS, 1, "lyrics.session_poll_failed", Severity::Warn, &[]);

pub static FETCH_FAILED: EventDescriptor = EventDescriptor::new(
    LYRICS,
    2,
    "lyrics.fetch_failed",
    Severity::Warn,
    &[FieldDescriptor::u64("provider")],
);

pub static CACHE_FAILED: EventDescriptor =
    EventDescriptor::new(LYRICS, 3, "lyrics.cache_failed", Severity::Warn, &[]);

pub static SESSION_CHANGED: EventDescriptor = EventDescriptor::new(
    LYRICS,
    4,
    "lyrics.session_changed",
    Severity::Debug,
    &[
        FieldDescriptor::u64("status"),
        FieldDescriptor::bool("has_timeline_ts"),
        FieldDescriptor::u64("position_ms"),
        FieldDescriptor::u64("candidates"),
    ],
);

pub static TIMELINE_REANCHORED: EventDescriptor = EventDescriptor::new(
    LYRICS,
    5,
    "lyrics.timeline_reanchored",
    Severity::Debug,
    &[
        FieldDescriptor::u64("reason"),
        FieldDescriptor::u64("position_ms"),
        FieldDescriptor::u64("drift_ms"),
    ],
);

pub static CONTROL_FAILED: EventDescriptor =
    EventDescriptor::new(LYRICS, 6, "lyrics.control_failed", Severity::Warn, &[]);

pub static EVENTS: &[&EventDescriptor] = &[
    &SESSION_POLL_FAILED,
    &FETCH_FAILED,
    &CACHE_FAILED,
    &SESSION_CHANGED,
    &TIMELINE_REANCHORED,
    &CONTROL_FAILED,
];
