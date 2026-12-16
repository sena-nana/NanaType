//! Live chat diagnostics (`blive.*`, `twitch.*`, `chat.*`).

use nanatype_diag::domains::CHAT;
use nanatype_diag::{EventDescriptor, FieldDescriptor, Severity};

pub static CHAT_PICTURE_FAILED: EventDescriptor =
    EventDescriptor::new(CHAT, 1, "chat.picture_failed", Severity::Debug, &[]);

/// A service's third-party Twitch emote list could not be fetched or read.
pub static TWITCH_EMOTES_FAILED: EventDescriptor = EventDescriptor::new(
    CHAT,
    2,
    "chat.twitch_emotes_failed",
    Severity::Warn,
    // 0 7TV, 1 BTTV, 2 FFZ.
    &[FieldDescriptor::u64("provider")],
);

pub static EVENTS: &[&EventDescriptor] = &[
    &crate::blive::diag::LINK_DROPPED,
    &crate::blive::diag::LINK_FATAL,
    &crate::twitch::diag::TOKEN_POLL_FAILED,
    &crate::twitch::diag::REVALIDATE_DEFERRED,
    &crate::twitch::diag::CREDENTIALS_CLEAR_FAILED,
    &CHAT_PICTURE_FAILED,
    &TWITCH_EMOTES_FAILED,
];
