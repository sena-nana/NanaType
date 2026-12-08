//! The dialogue document every NanaType surface agrees on.
//!
//! A [`Document`] is pure data: styled text runs, ruby groups, inline atoms
//! (stickers, emotes, images) and zero-width performance markers. It holds no
//! pixels and no window, GPU or audio types, so it serializes, diffs and tests
//! without a host. The editor, the typewriter and the history list all render
//! the same document; only the reveal state differs.

#![forbid(unsafe_code)]

mod chars;
pub mod codec;
mod color;
mod document;
mod envelope;
mod events;
mod line;
mod link;
pub mod outgoing;
mod skin_param;
mod source;
mod style;
pub mod textmatch;

#[cfg(test)]
mod tests;

pub use chars::{CharClass, PunctKind, classify, is_cjk_grapheme};
pub use color::{ParseColorError, Rgba8};
pub use document::{
    AssetRef, Atom, AtomKind, Document, Inline, Item, MAX_UNITS, Marker, Mention, Paragraph,
    ParagraphAlign, RubyGroup, TextRun, Unit, UnitKind, UnitSlice, VtsAction, VtsReset,
};
pub use envelope::{DOCUMENT_FORMAT, DOCUMENT_VERSION, DocumentEnvelope, EnvelopeError};
pub use events::BridgeEvent;
pub use line::{AfterLine, Line, LineId, LineMeta, Speaker, unix_millis};
pub use link::{LinkFault, tcp_connect_timeout};
#[cfg(feature = "ws")]
pub use link::{OwnedSocketGuard, SocketGuard, StopSignal, maybe_tls_tcp, ws_connect, ws_idle};
pub use skin_param::{ParamValue, valid_package_id, valid_param_id};
pub use source::{
    ChatRef, ChatRun, ChatUser, EventInfo, EventKind, HistoryItem, SourceId, SourceKind,
};
pub use style::{
    Continuous, ContinuousKind, Effects, Emphasis, Entrance, EntranceKind, FontSlot, Overflow,
    Pace, Shadow, Size, Stroke, Style,
};
