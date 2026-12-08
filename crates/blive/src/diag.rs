//! Live chat transport diagnostics (`blive.*`).

use nanatype_diag::domains::BLIVE;
use nanatype_diag::{EventDescriptor, FieldDescriptor, Severity};

/// The live-chat socket dropped or failed to connect; retried automatically.
pub static LINK_DROPPED: EventDescriptor = EventDescriptor::new(
    BLIVE,
    1,
    "blive.link_dropped",
    Severity::Warn,
    // 0 = blivechat, 1 = laplace, 2 = comet.
    &[FieldDescriptor::u64("feed")],
);

/// A fatal room or auth-code error from the live-chat backend.
pub static LINK_FATAL: EventDescriptor = EventDescriptor::new(
    BLIVE,
    2,
    "blive.link_fatal",
    Severity::Error,
    // feed: 0 = blivechat, 1 = laplace, 2 = comet.
    // kind: 1 = auth code, 2 = too many retries, 3 = too many connections, 4 = other.
    &[FieldDescriptor::u64("feed"), FieldDescriptor::u64("kind")],
);

pub(crate) fn feed_code(join: &crate::Join) -> u64 {
    match join {
        crate::Join::Blivechat { .. } => 0,
        crate::Join::Laplace { .. } => 1,
        crate::Join::Comet(_) => 2,
    }
}

pub static EVENTS: &[&EventDescriptor] = &[&LINK_DROPPED, &LINK_FATAL];
