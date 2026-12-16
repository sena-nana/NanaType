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
mod fs;
mod line;
mod lyrics;
pub mod outgoing;
mod pacing;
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
pub use fs::{rename_atomic_part, write_atomic_to, write_atomic_with};
pub use line::{AfterLine, Line, LineId, LineMeta, Speaker, unix_millis};
pub use lyrics::LyricsProvider;
pub use pacing::{PacingParams, PunctPauses, TypingSoundRule};
pub use skin_param::{ParamValue, valid_package_id, valid_param_id};
pub use source::{
    ChatRef, ChatRun, ChatUser, EventInfo, EventKind, HistoryItem, SourceId, SourceKind,
};
pub use style::{
    Continuous, ContinuousKind, Effects, Emphasis, Entrance, EntranceKind, FontSlot, Overflow,
    Pace, Shadow, Size, Stroke, Style,
};

/// Why a connection to another program (VTube Studio, an OSC receiver, a
/// WebSocket client) dropped or could not open.
///
/// The clients report a [`LinkFault`] rather than a sentence, so the
/// interface can say it in the viewer's language. [`LinkFault::Other`] and
/// [`LinkFault::Remote`] keep words the program did not choose: the
/// system's message, or what the other program said.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkFault {
    /// Nothing listens at the address (the other program is not running).
    Refused,
    /// No answer in time.
    TimedOut,
    /// The other side closed or reset the connection.
    Closed,
    /// The port to listen on is taken by another program.
    PortInUse(u16),
    /// The host name does not resolve.
    Unresolved(String),
    /// The connection stayed open but nothing arrived for too long.
    Silent,
    /// The other program turned the connection down for a wrong or missing
    /// token (HTTP 401 on the handshake).
    Unauthorized,
    /// The other program refused a request, in its own words.
    Remote(String),
    /// Anything else, as the system put it.
    Other(String),
}

impl LinkFault {
    /// The fault behind an I/O error.
    pub fn from_io(e: &std::io::Error) -> Self {
        use std::io::ErrorKind as K;
        match e.kind() {
            K::ConnectionRefused => Self::Refused,
            K::TimedOut | K::WouldBlock => Self::TimedOut,
            K::ConnectionReset
            | K::ConnectionAborted
            | K::BrokenPipe
            | K::UnexpectedEof
            | K::NotConnected => Self::Closed,
            _ => Self::Other(e.to_string()),
        }
    }
}

/// English, for logs and tests; the interface translates the fault.
impl std::fmt::Display for LinkFault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Refused => f.write_str("connection refused"),
            Self::TimedOut => f.write_str("timed out"),
            Self::Closed => f.write_str("connection closed"),
            Self::PortInUse(port) => write!(f, "port {port} is in use"),
            Self::Unresolved(host) => write!(f, "cannot resolve {host}"),
            Self::Silent => f.write_str("no data for too long"),
            Self::Unauthorized => f.write_str("token rejected"),
            Self::Remote(message) | Self::Other(message) => f.write_str(message),
        }
    }
}

#[cfg(test)]
mod link_fault_tests {
    use super::LinkFault;
    use std::io;

    #[test]
    fn io_errors_map_to_faults_the_interface_can_name() {
        let e = |k| io::Error::new(k, "x");
        assert_eq!(
            LinkFault::from_io(&e(io::ErrorKind::ConnectionRefused)),
            LinkFault::Refused
        );
        assert_eq!(
            LinkFault::from_io(&e(io::ErrorKind::TimedOut)),
            LinkFault::TimedOut
        );
        assert_eq!(
            LinkFault::from_io(&e(io::ErrorKind::ConnectionReset)),
            LinkFault::Closed
        );
        assert_eq!(
            LinkFault::from_io(&e(io::ErrorKind::PermissionDenied)),
            LinkFault::Other("x".into())
        );
    }
}
