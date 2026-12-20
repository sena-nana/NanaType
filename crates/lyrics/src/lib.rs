//! Media session monitoring (Windows SMTC / macOS players), lyrics
//! parsing, multi-source online/local fetching and disk caching.

mod cache;
pub mod diag;
mod media;
mod model;
mod parser;
mod providers;
mod service;
pub mod timeline;

pub use cache::{LyricsStore, TrackOverride, now_unix_ms};
pub use media::{MEDIA_CONTROL_SUPPORTED, friendly_app_name, is_browser_app};
pub use model::{
    COVER_SHADER_MAX_SIDE, DecodedCoverTexture, FetchStatus, LyricCandidate, LyricLine,
    LyricSource, LyricWord, LyricsSnapshot, MAX_ARTWORK_BYTES, MediaArtwork, MediaControl,
    MediaSessionInfo, ParsedLyrics, PlaybackState, TrackKey, TrackMeta, normalize_query_text,
};
pub use nanatype_model::LyricsProvider;
pub use parser::{merge_tracks, parse_lyrics};
pub use service::{LyricsEvent, LyricsService, MAX_USER_OFFSET_MS, ServiceConfig};
pub use timeline::{
    SEEK_TOLERANCE_MS, TimelineAnchor, TimelinePosition, resolve_timeline,
    typewriter_reveal_offsets, word_reveal_offsets,
};
