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
const COVER_DECODE_MAX_SIDE: u32 = 4096;
const COVER_DECODE_MAX_ALLOC: u64 = 64 * 1024 * 1024;

/// Bounded RGBA8 cover texture pre-decoded off the UI thread for shader sampling.
#[derive(Debug, Clone)]
pub struct DecodedCoverTexture {
    pub size: [u32; 2],
    pub bytes: Arc<[u8]>,
}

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
        let mime = sniff_image_mime(&bytes)?;
        let hash = blake3::hash(&bytes).to_hex()[..32].to_owned();
        let (accent, texture) = decode_cover_accent_and_texture(&bytes, COVER_SHADER_MAX_SIDE);
        Some(Self {
            hash,
            mime: mime.to_owned(),
            bytes: Arc::from(bytes),
            accent,
            texture,
        })
    }
}

fn decode_cover_image(bytes: &[u8]) -> Option<image::DynamicImage> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(COVER_DECODE_MAX_SIDE);
    limits.max_image_height = Some(COVER_DECODE_MAX_SIDE);
    limits.max_alloc = Some(COVER_DECODE_MAX_ALLOC);
    reader.limits(limits);
    reader.decode().ok()
}

fn resize_cover_rgba(img: image::DynamicImage, max_side: u32) -> Option<DecodedCoverTexture> {
    let (w, h) = (img.width(), img.height());
    let resized = if w > max_side || h > max_side {
        img.resize(max_side, max_side, image::imageops::FilterType::Triangle)
    } else {
        img
    };
    let rgba = resized.to_rgba8();
    let (rw, rh) = rgba.dimensions();
    (rw > 0 && rh > 0).then(|| DecodedCoverTexture {
        size: [rw, rh],
        bytes: Arc::from(rgba.into_raw()),
    })
}

/// Extract a representative dominant accent colour from cover art bytes,
/// favouring saturated mid-luminance pixels with a mean-RGB fallback.
pub fn extract_dominant_accent(bytes: &[u8]) -> Option<nanatype_model::Rgba8> {
    let img = decode_cover_image(bytes)?;
    extract_dominant_accent_from_image(&img)
}

/// Decode cover bytes into a bounded RGBA8 texture for GPU shader sampling.
pub fn decode_cover_texture(bytes: &[u8], max_side: u32) -> Option<DecodedCoverTexture> {
    let img = decode_cover_image(bytes)?;
    resize_cover_rgba(img, max_side)
}

fn decode_cover_accent_and_texture(
    bytes: &[u8],
    max_side: u32,
) -> (Option<nanatype_model::Rgba8>, Option<DecodedCoverTexture>) {
    let Some(img) = decode_cover_image(bytes) else {
        return (None, None);
    };
    let accent = extract_dominant_accent_from_image(&img);
    let texture = resize_cover_rgba(img, max_side);
    (accent, texture)
}

fn extract_dominant_accent_from_image(img: &image::DynamicImage) -> Option<nanatype_model::Rgba8> {
    let small = img
        .resize_exact(24, 24, image::imageops::FilterType::Triangle)
        .to_rgba8();
    let mut best_score = 0.0f32;
    let mut best_rgb = None;
    let mut sum_r = 0u64;
    let mut sum_g = 0u64;
    let mut sum_b = 0u64;
    let mut count = 0u64;

    for px in small.pixels() {
        let [r, g, b, a] = px.0;
        if a < 128 {
            continue;
        }
        sum_r += u64::from(r);
        sum_g += u64::from(g);
        sum_b += u64::from(b);
        count += 1;

        let rf = f32::from(r) / 255.0;
        let gf = f32::from(g) / 255.0;
        let bf = f32::from(b) / 255.0;
        let max = rf.max(gf).max(bf);
        let min = rf.min(gf).min(bf);
        let delta = max - min;
        if delta < 0.08 {
            continue;
        }
        let sat = if max > 0.0 { delta / max } else { 0.0 };
        let lum = 0.2126 * rf + 0.7152 * gf + 0.0722 * bf;
        if !(0.08..=0.92).contains(&lum) {
            continue;
        }
        let mid_bias = 1.0 - (lum - 0.5).abs() * 1.4;
        let score = sat * sat * mid_bias.max(0.1);
        if score > best_score {
            best_score = score;
            best_rgb = Some(nanatype_model::Rgba8::rgb(r, g, b));
        }
    }

    if let Some(best) = best_rgb {
        Some(best)
    } else {
        Some(nanatype_model::Rgba8::rgb(
            sum_r.checked_div(count)? as u8,
            sum_g.checked_div(count)? as u8,
            sum_b.checked_div(count)? as u8,
        ))
    }
}

fn sniff_image_mime(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if bytes.len() >= 3 && bytes[0] == 0xFF && bytes[1] == 0xD8 && bytes[2] == 0xFF {
        Some("image/jpeg")
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("image/webp")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("image/gif")
    } else {
        None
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

/// Live timeline anchor reported by the OS media session.
#[derive(Debug, Clone, PartialEq)]
pub struct TimelineAnchor {
    pub status: PlaybackState,
    pub anchor_position_ms: u64,
    pub anchor_wall_ms: u64,
    pub rate: f64,
    pub duration_ms: Option<u64>,
}

impl Default for TimelineAnchor {
    fn default() -> Self {
        Self {
            status: PlaybackState::Stopped,
            anchor_position_ms: 0,
            anchor_wall_ms: 0,
            rate: 1.0,
            duration_ms: None,
        }
    }
}

impl TimelineAnchor {
    /// Extrapolated track playback position in milliseconds at `now_wall_ms`.
    pub fn position_at(&self, now_wall_ms: u64) -> u64 {
        let base = if self.status == PlaybackState::Playing && self.rate > 0.0 {
            let elapsed_ms = now_wall_ms.saturating_sub(self.anchor_wall_ms) as f64;
            let advance = (elapsed_ms * self.rate.clamp(0.25, 4.0)).round() as u64;
            self.anchor_position_ms.saturating_add(advance)
        } else {
            self.anchor_position_ms
        };
        match self.duration_ms {
            Some(dur) if dur > 0 => base.min(dur),
            _ => base,
        }
    }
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
    pub timeline: TimelineAnchor,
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
            timeline: TimelineAnchor::default(),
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
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TimelinePosition<'a> {
    /// Before the first timestamped lyric line.
    Intro {
        until_ms: u64,
        next: Option<&'a LyricLine>,
    },
    /// Inside an active lyric line.
    Line {
        index: usize,
        line: &'a LyricLine,
        next: Option<&'a LyricLine>,
        /// Effective playback position relative to the lyric timeline (track_pos + offset).
        lyric_pos_ms: u64,
        /// Estimated end timestamp of the active line.
        end_ms: u64,
        /// Milliseconds until the next line or interlude transition.
        next_transition_in_ms: Option<u64>,
    },
    /// Inside a long silent gap between two lines.
    Interlude {
        until_ms: u64,
        next: Option<&'a LyricLine>,
    },
}

/// Evaluate which lyric line (or intro/interlude) applies at `now_wall_ms`.
pub fn resolve_timeline<'a>(
    snapshot: &'a LyricsSnapshot,
    now_wall_ms: u64,
    interlude_gap_ms: u32,
) -> Option<TimelinePosition<'a>> {
    let candidate = snapshot.active_candidate()?;
    if !candidate.has_synced || candidate.lyrics.lines.is_empty() {
        return None;
    }
    let track_pos_ms = snapshot.timeline.position_at(now_wall_ms);
    let total_offset = i64::from(snapshot.user_offset_ms) + i64::from(candidate.lyrics.offset_ms);
    let lyric_pos_ms = (track_pos_ms as i64 + total_offset).max(0) as u64;
    let lines = &candidate.lyrics.lines;
    let first = &lines[0];
    if lyric_pos_ms < first.start_ms {
        return Some(TimelinePosition::Intro {
            until_ms: first.start_ms.saturating_sub(lyric_pos_ms),
            next: Some(first),
        });
    }

    let idx = lines
        .partition_point(|l| l.start_ms <= lyric_pos_ms)
        .saturating_sub(1);
    let line = &lines[idx];
    let next = lines.get(idx + 1);

    let natural_end = line
        .duration_ms
        .filter(|&d| d > 0)
        .map(|d| line.start_ms.saturating_add(d));
    let next_start = next.map(|n| n.start_ms);

    // If the active line has an explicit end (e.g. YRC or empty line break) and there is a long gap
    // before the next line, treat the silence as an interlude.
    if let (Some(end), Some(ns)) = (natural_end, next_start) {
        let gap = ns.saturating_sub(end);
        if lyric_pos_ms >= end && gap >= u64::from(interlude_gap_ms) {
            return Some(TimelinePosition::Interlude {
                until_ms: ns.saturating_sub(lyric_pos_ms),
                next,
            });
        }
    } else if line.text.trim().is_empty()
        && let Some(ns) = next_start
        && ns.saturating_sub(line.start_ms) >= u64::from(interlude_gap_ms)
    {
        return Some(TimelinePosition::Interlude {
            until_ms: ns.saturating_sub(lyric_pos_ms),
            next,
        });
    }

    let (end_ms, next_transition_in_ms) = match (natural_end, next_start) {
        (Some(end), Some(ns)) => {
            let line_end = end.min(ns).max(line.start_ms);
            let gap = ns.saturating_sub(end);
            let wake_at = if gap >= u64::from(interlude_gap_ms) && lyric_pos_ms < end {
                end
            } else {
                ns
            };
            (line_end, Some(wake_at.saturating_sub(lyric_pos_ms)))
        }
        (None, Some(ns)) => (ns, Some(ns.saturating_sub(lyric_pos_ms))),
        (Some(end), None) => (end, None),
        (None, None) => (
            snapshot
                .timeline
                .duration_ms
                .map(|d| (d as i64 + total_offset).max(0) as u64)
                .filter(|&d| d > line.start_ms)
                .unwrap_or(line.start_ms + 5_000),
            None,
        ),
    };

    Some(TimelinePosition::Line {
        index: idx,
        line,
        next,
        lyric_pos_ms,
        end_ms,
        next_transition_in_ms,
    })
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
    fn resolve_timeline_handles_intro_line_interlude_and_offset() {
        let parsed = ParsedLyrics {
            lines: vec![
                LyricLine {
                    start_ms: 5_000,
                    duration_ms: Some(2_000),
                    text: "Line 1".into(),
                    words: Vec::new(),
                    translation: None,
                    romaji: None,
                },
                LyricLine {
                    start_ms: 15_000,
                    duration_ms: Some(3_000),
                    text: "Line 2".into(),
                    words: Vec::new(),
                    translation: None,
                    romaji: None,
                },
            ],
            offset_ms: 0,
            has_word_sync: false,
            has_translation: false,
            has_romaji: false,
            plain_only: false,
        };
        let cand = Arc::new(LyricCandidate {
            id: "test:1".into(),
            source: LyricSource::Lrclib,
            title: "Song".into(),
            artist: "Artist".into(),
            album: String::new(),
            duration_ms: Some(30_000),
            has_synced: true,
            has_word_sync: false,
            has_translation: false,
            has_romaji: false,
            cover_url: None,
            lyrics: parsed,
        });
        let mut snap = LyricsSnapshot {
            enabled: true,
            candidates: vec![cand],
            selected_index: Some(0),
            timeline: TimelineAnchor {
                status: PlaybackState::Playing,
                anchor_position_ms: 1_000,
                anchor_wall_ms: 100_000,
                rate: 1.0,
                duration_ms: Some(30_000),
            },
            ..Default::default()
        };

        // At wall 101_000 => pos 2_000 => Intro until 5_000 (3_000 ms left).
        assert!(matches!(
            resolve_timeline(&snap, 101_000, 5_000),
            Some(TimelinePosition::Intro {
                until_ms: 3_000,
                ..
            })
        ));

        // At wall 105_000 => pos 6_000 => Line 1 (ends at 7_000, gap to 15_000 is 8_000 >= 5_000 -> wakes in 1_000).
        assert!(matches!(
            resolve_timeline(&snap, 105_000, 5_000),
            Some(TimelinePosition::Line {
                index: 0,
                end_ms: 7_000,
                next_transition_in_ms: Some(1_000),
                ..
            })
        ));

        // At wall 108_000 => pos 9_000 => Interlude until 15_000 (6_000 ms left).
        assert!(matches!(
            resolve_timeline(&snap, 108_000, 5_000),
            Some(TimelinePosition::Interlude {
                until_ms: 6_000,
                ..
            })
        ));

        // +6_000 ms offset shifts pos 9_000 -> 15_000 => Line 2 immediately.
        snap.user_offset_ms = 6_000;
        assert!(matches!(
            resolve_timeline(&snap, 108_000, 5_000),
            Some(TimelinePosition::Line { index: 1, .. })
        ));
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
