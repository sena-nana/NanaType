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

pub static EVENTS: &[&EventDescriptor] = &[&SESSION_POLL_FAILED, &FETCH_FAILED, &CACHE_FAILED];
