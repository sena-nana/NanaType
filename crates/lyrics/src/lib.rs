//! Media session monitoring (Windows SMTC / macOS players), lyrics
//! parsing, multi-source online/local fetching and disk caching.

mod cache;
pub mod diag;
mod media;
mod model;
mod parser;
mod providers;
mod service;

pub use cache::{LyricsStore, TrackOverride, now_unix_ms};
pub use media::{friendly_app_name, is_browser_app};
pub use model::{
    FetchStatus, LyricCandidate, LyricLine, LyricSource, LyricWord, LyricsSnapshot, MAX_ARTWORK_BYTES,
    MediaArtwork, MediaSessionInfo, ParsedLyrics, PlaybackState, TimelineAnchor, TimelinePosition,
    TrackKey, TrackMeta, normalize_query_text, resolve_timeline,
};
pub use parser::{merge_tracks, parse_lyrics};
pub use service::{LyricsEvent, LyricsService, ServiceConfig};
