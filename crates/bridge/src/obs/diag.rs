//! obs-websocket 5.x diagnostics (`obs.*`).

use nanatype_diag::domains::OBS;
use nanatype_diag::{EventDescriptor, FieldDescriptor, Severity};

/// The obs-websocket connection dropped or failed to connect.
pub static LINK_DROPPED: EventDescriptor =
    EventDescriptor::new(OBS, 1, "obs.link_dropped", Severity::Warn, &[]);

/// Authentication failure or missing password; waiting for settings update.
pub static LINK_FATAL: EventDescriptor = EventDescriptor::new(
    OBS,
    2,
    "obs.link_fatal",
    Severity::Error,
    // 0 = needs password, 1 = auth failed.
    &[FieldDescriptor::u64("kind")],
);

/// OBS refused a non-caption request.
pub static REQUEST_REFUSED: EventDescriptor =
    EventDescriptor::new(OBS, 3, "obs.request_refused", Severity::Warn, &[]);

pub static EVENTS: &[&EventDescriptor] = &[&LINK_DROPPED, &LINK_FATAL, &REQUEST_REFUSED];
