use std::sync::Arc;

use nanatype_model::LyricsProvider;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum PlaybackState {
    #[default]
    Stopped,
    Playing,
    Paused,
}

/// A transport command sent to the player whose track lyrics follow.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaControl {
    TogglePlayPause,
    Previous,
    Next,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TrackMeta {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_ms: Option<u64>,
}

impl TrackMeta {
    pub fn is_empty(&self) -> bool {
        self.title.trim().is_empty()
    }

    pub fn display_label(&self) -> String {
        let title = self.title.trim();
        let artist = self.artist.trim();
        if title.is_empty() {
            String::new()
        } else if artist.is_empty() {
            title.to_owned()
        } else {
            format!("{title} - {artist}")
        }
    }

    pub fn key(&self) -> TrackKey {
        TrackKey::from_track(self)
    }
}

/// Stable normalized track identifier used for caching and per-track overrides.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TrackKey {
    pub hash: String,
    pub normalized_title: String,
    pub normalized_artist: String,
}

impl TrackKey {
    pub fn from_track(track: &TrackMeta) -> Self {
        let normalized_title = normalize_query_text(&track.title);
        let normalized_artist = normalize_query_text(&track.artist);
        let mut hasher = blake3::Hasher::new();
        hasher.update(normalized_title.to_lowercase().as_bytes());
        hasher.update(b"\x1f");
        hasher.update(normalized_artist.to_lowercase().as_bytes());
        let hash = hasher.finalize().to_hex()[..32].to_owned();
        Self {
            hash,
            normalized_title,
            normalized_artist,
        }
    }
}

/// Strip common release/feature suffixes so online queries and cache keys match reliably.
pub fn normalize_query_text(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut round_depth = 0u32;
    let mut square_depth = 0u32;
    let chars: Vec<char> = raw.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let ch = chars[i];
        if ch == '(' || ch == '（' {
            if let Some(close) = find_closing(&chars, i, ch, if ch == '(' { ')' } else { '）' }) {
                let inner: String = chars[i + 1..close].iter().collect();
                if is_noise_tag(&inner) {
                    i = close + 1;
                    continue;
                }
            }
            round_depth += 1;
            out.push(ch);
        } else if ch == ')' || ch == '）' {
            round_depth = round_depth.saturating_sub(1);
            out.push(ch);
        } else if ch == '[' || ch == '【' {
            if let Some(close) = find_closing(&chars, i, ch, if ch == '[' { ']' } else { '】' }) {
                let inner: String = chars[i + 1..close].iter().collect();
                if is_noise_tag(&inner) {
                    i = close + 1;
                    continue;
                }
            }
            square_depth += 1;
            out.push(ch);
        } else if ch == ']' || ch == '】' {
            square_depth = square_depth.saturating_sub(1);
            out.push(ch);
        } else {
            out.push(ch);
        }
        i += 1;
    }

    // Drop trailing "- Remastered 2023" / "- Live" / "- Instrumental" tags.
    let mut trimmed = out.trim().to_owned();
    if let Some((head, tail)) = trimmed.rsplit_once(" - ")
        && is_noise_tag(tail)
        && !head.trim().is_empty()
    {
        trimmed = head.trim().to_owned();
    }

    trimmed.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn find_closing(chars: &[char], start: usize, open: char, close: char) -> Option<usize> {
    let mut depth = 0usize;
    for (idx, &ch) in chars.iter().enumerate().skip(start) {
        if ch == open {
            depth += 1;
        } else if ch == close {
            depth -= 1;
            if depth == 0 {
                return Some(idx);
            }
        }
    }
    None
}

fn is_noise_tag(tag: &str) -> bool {
    let lower = tag.trim().to_ascii_lowercase();
    [
        "feat.",
        "feat ",
        "ft.",
        "ft ",
        "live",
        "remaster",
        "remastered",
        "acoustic",
        "ver.",
        "version",
        "mix",
        "edit",
        "tv size",
        "short ver",
        "off vocal",
        "instrumental",
        "karaoke",
    ]
    .iter()
    .any(|kw| lower.contains(kw))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MediaSessionInfo {
    pub app_id: String,
    pub app_name: String,
    pub status: PlaybackState,
    pub track: TrackMeta,
    pub is_system_current: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum LyricSource {
    ManualFile,
    LocalFolder,
    Lrclib,
    Netease,
    QqMusic,
}

impl LyricSource {
    pub fn from_provider(provider: LyricsProvider) -> Self {
        match provider {
            LyricsProvider::Lrclib => Self::Lrclib,
            LyricsProvider::Netease => Self::Netease,
            LyricsProvider::QqMusic => Self::QqMusic,
        }
    }

    pub fn key(&self) -> &'static str {
        match self {
            Self::ManualFile => "manual",
            Self::LocalFolder => "local",
            Self::Lrclib => "lrclib",
            Self::Netease => "netease",
            Self::QqMusic => "qq_music",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LyricWord {
    pub start_ms: u64,
    pub duration_ms: u64,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LyricLine {
    pub start_ms: u64,
    pub duration_ms: Option<u64>,
    pub text: String,
    #[serde(default)]
    pub words: Vec<LyricWord>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub translation: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub romaji: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ParsedLyrics {
    pub lines: Vec<LyricLine>,
    /// File-level `[offset:ms]` tag inside LRC.
    pub offset_ms: i32,
    pub has_word_sync: bool,
    pub has_translation: bool,
    pub has_romaji: bool,
    /// True when the source text contained no timestamps at all.
    pub plain_only: bool,
}

pub const MAX_ARTWORK_BYTES: usize = 4 * 1024 * 1024;
pub const COVER_SHADER_MAX_SIDE: u32 = 512;

/// Bounded RGBA8 cover texture pre-decoded off the UI thread for shader sampling.
pub type DecodedCoverTexture = nanatype_platform::media::DecodedRgbaImage;

/// Decoded/raw album cover art bytes with content hash, MIME type, accent, and shader texture.
#[derive(Debug, Clone)]
pub struct MediaArtwork {
    pub hash: String,
    pub mime: String,
    pub bytes: Arc<[u8]>,
    pub accent: Option<nanatype_model::Rgba8>,
    pub texture: Option<DecodedCoverTexture>,
}

impl PartialEq for MediaArtwork {
    fn eq(&self, other: &Self) -> bool {
        self.hash == other.hash && self.mime == other.mime
    }
}

impl Eq for MediaArtwork {}

impl MediaArtwork {
    /// Sniff image format (PNG, JPEG, WebP, GIF) and pre-decode accent + shader texture once.
    pub fn from_bytes(bytes: Vec<u8>) -> Option<Self> {
        if bytes.is_empty() || bytes.len() > MAX_ARTWORK_BYTES {
            return None;
        }
        let mime = nanatype_platform::media::sniff_image_mime(&bytes)?;
        let hash = blake3::hash(&bytes).to_hex()[..32].to_owned();
        let (accent_rgb, texture) =
            nanatype_platform::media::decode_cover_accent_and_rgba(&bytes, COVER_SHADER_MAX_SIDE);
        Some(Self {
            hash,
            mime: mime.to_owned(),
            bytes: Arc::from(bytes),
            accent: accent_rgb.map(|[r, g, b]| nanatype_model::Rgba8::rgb(r, g, b)),
            texture,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LyricCandidate {
    pub id: String,
    pub source: LyricSource,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_ms: Option<u64>,
    pub has_synced: bool,
    pub has_word_sync: bool,
    pub has_translation: bool,
    pub has_romaji: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover_url: Option<String>,
    pub lyrics: ParsedLyrics,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum FetchStatus {
    #[default]
    Idle,
    Searching,
    Found,
    NotFound,
    Error(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct LyricsSnapshot {
    pub enabled: bool,
    pub platform_supported: bool,
    pub sessions: Vec<MediaSessionInfo>,
    pub active_app_id: Option<String>,
    pub active_app_name: Option<String>,
    pub track: Option<TrackMeta>,
    pub track_key: Option<TrackKey>,
    pub timeline: crate::timeline::TimelineAnchor,
    pub fetch_status: FetchStatus,
    pub candidates: Vec<Arc<LyricCandidate>>,
    pub selected_index: Option<usize>,
    pub user_offset_ms: i32,
    pub manual_lrc_path: Option<String>,
    pub artwork: Option<MediaArtwork>,
}

impl Default for LyricsSnapshot {
    fn default() -> Self {
        Self {
            enabled: false,
            platform_supported: cfg!(any(windows, target_os = "macos")),
            sessions: Vec::new(),
            active_app_id: None,
            active_app_name: None,
            track: None,
            track_key: None,
            timeline: crate::timeline::TimelineAnchor::default(),
            fetch_status: FetchStatus::Idle,
            candidates: Vec::new(),
            selected_index: None,
            user_offset_ms: 0,
            manual_lrc_path: None,
            artwork: None,
        }
    }
}

impl LyricsSnapshot {
    pub fn active_candidate(&self) -> Option<&Arc<LyricCandidate>> {
        self.selected_index.and_then(|i| self.candidates.get(i))
    }

    /// Current playback `(position_ms, duration_ms, progress)` at `now_wall_ms`.
    pub fn duration_and_progress(&self, active: bool, now_wall_ms: u64) -> (u64, u64, f32) {
        let duration_ms = self
            .timeline
            .duration_ms
            .or_else(|| self.track.as_ref().and_then(|t| t.duration_ms))
            .unwrap_or(0);
        let position_ms = if active {
            self.timeline.position_at(now_wall_ms)
        } else {
            0
        };
        let progress = if duration_ms > 0 {
            (position_ms as f32 / duration_ms as f32).clamp(0.0, 1.0)
        } else {
            0.0
        };
        (position_ms, duration_ms, progress)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_query_strips_feat_and_remaster_noise() {
        assert_eq!(
            normalize_query_text("Lemon (feat. Kenshi) [Remastered 2024]"),
            "Lemon"
        );
        assert_eq!(
            normalize_query_text("夜に駆ける - Live Version"),
            "夜に駆ける"
        );
        assert_eq!(
            normalize_query_text("Stay (with Justin)"),
            "Stay (with Justin)"
        );
    }

    #[test]
    fn media_artwork_predecodes_accent_and_bounded_texture_in_one_pass() {
        let img = image::RgbaImage::from_pixel(600, 300, image::Rgba([220, 40, 40, 255]));
        let mut png = Vec::new();
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();

        let art = MediaArtwork::from_bytes(png).expect("valid png");
        assert_eq!(art.mime, "image/png");
        assert_eq!(art.accent, Some(nanatype_model::Rgba8::rgb(220, 40, 40)));
        let tex = art.texture.expect("decoded texture");
        assert_eq!(tex.size, [512, 256]);
        assert_eq!(tex.bytes.len(), 512 * 256 * 4);
    }
}
