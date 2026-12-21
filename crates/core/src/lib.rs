//! The session: what the editor holds, what the typewriter shows, what the
//! history lists, and how sending, continuing and recalling move between them.
//!
//! [`Core`] is a reducer. The host feeds it [`Cmd`]s with a monotonic clock
//! (`now_ms`) and carries out the returned [`Effects`]: scheduling wakes and
//! cues, replacing the draft, hiding the input window, repainting. Nothing
//! here touches windows, audio devices or sockets, so every rule is tested
//! without a UI.

#![forbid(unsafe_code)]

pub mod archive;
pub mod completion;
mod config;
mod core;
mod draft;
mod feed;
pub mod script;
mod view;

#[cfg(test)]
mod scramble_tests;
#[cfg(test)]
mod tests;

pub use crate::core::{Cmd, Core, CueBatch, Effects, Event, UiSound, Wake};
pub use config::{CoreConfig, DEFAULT_TYPING_VARIANTS, SkinCapabilities, text_rules};
pub use draft::Draft;
pub use feed::{ExternalDelete, ExternalDeleteScope, ExternalItem};
pub use nanatype_model::{ExternalMessageKind, ExternalMessageMeta};
pub use view::{
    DisplayExit, DisplayView, HistoryRow, PlaybackStatus, Reveal, SegmentReveal, ShakeView,
};

/// Milliseconds on the host's monotonic clock.
pub type Millis = u64;
