use nanatype_diag::EventDescriptor;
use nanatype_diag::domains::STICKERS;

/// A previous sticker cache generation could not be deleted; retried next start.
pub static STICKER_CACHE_CLEANUP_FAILED: EventDescriptor = EventDescriptor::new(
    STICKERS,
    4,
    "stickers.cache_cleanup_failed",
    nanatype_diag::Severity::Warn,
    &[],
);

pub static EVENTS: &[&EventDescriptor] = &[&STICKER_CACHE_CLEANUP_FAILED];
