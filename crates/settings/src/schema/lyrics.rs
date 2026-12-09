use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use super::clamp_ord;

/// Maximum blocked player app identifiers retained in settings.
pub const MAX_LYRICS_BLOCKED_APPS: usize = 64;

/// Supported online lyrics sources in priority order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LyricsProvider {
    Lrclib,
    Netease,
    QqMusic,
}

impl LyricsProvider {
    pub const ALL: [Self; 3] = [Self::Lrclib, Self::Netease, Self::QqMusic];

    pub fn key(self) -> &'static str {
        match self {
            Self::Lrclib => "lrclib",
            Self::Netease => "netease",
            Self::QqMusic => "qq_music",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.key() == key)
    }
}

/// How the lyrics window decides whether to render as a single-line subtitle bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LyricsSingleLineMode {
    /// Follow `skin.single_line` from the main display settings.
    #[default]
    Follow,
    On,
    Off,
}

impl LyricsSingleLineMode {
    pub const ALL: [Self; 3] = [Self::Follow, Self::On, Self::Off];

    pub fn key(self) -> &'static str {
        match self {
            Self::Follow => "follow",
            Self::On => "on",
            Self::Off => "off",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.key() == key)
    }

    pub fn resolve(self, display_single_line: bool) -> bool {
        match self {
            Self::Follow => display_single_line,
            Self::On => true,
            Self::Off => false,
        }
    }
}

/// Optional secondary line displayed under the active lyric line (suppressed in single-line mode).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LyricsSecondaryLine {
    #[default]
    Translation,
    Romaji,
    NextLine,
    Off,
}

impl LyricsSecondaryLine {
    pub const ALL: [Self; 4] = [Self::Translation, Self::Romaji, Self::NextLine, Self::Off];

    pub fn key(self) -> &'static str {
        match self {
            Self::Translation => "translation",
            Self::Romaji => "romaji",
            Self::NextLine => "next_line",
            Self::Off => "off",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.key() == key)
    }
}

/// How lyric lines enter/reveal on the lyrics box.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LyricsRevealMode {
    /// Word-by-word synced reveal when word timestamps exist, otherwise whole-line entrance.
    #[default]
    Smart,
    /// Always reveal the whole line at once with the skin's entrance animation.
    Line,
    /// Pace each character across the line duration like a typewriter.
    AdaptiveTypewriter,
}

impl LyricsRevealMode {
    pub const ALL: [Self; 3] = [Self::Smart, Self::Line, Self::AdaptiveTypewriter];

    pub fn key(self) -> &'static str {
        match self {
            Self::Smart => "smart",
            Self::Line => "line",
            Self::AdaptiveTypewriter => "adaptive_typewriter",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|r| r.key() == key)
    }
}

/// What the lyrics box displays when a track is playing but no synced lyrics are found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LyricsNoLyricsBehavior {
    #[default]
    ShowTrack,
    Hide,
}

impl LyricsNoLyricsBehavior {
    pub const ALL: [Self; 2] = [Self::ShowTrack, Self::Hide];

    pub fn key(self) -> &'static str {
        match self {
            Self::ShowTrack => "show_track",
            Self::Hide => "hide",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|b| b.key() == key)
    }
}

/// What the lyrics box displays during an intro or long instrumental gap.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LyricsInterludeBehavior {
    #[default]
    Hide,
    MusicNote,
}

impl LyricsInterludeBehavior {
    pub const ALL: [Self; 2] = [Self::Hide, Self::MusicNote];

    pub fn key(self) -> &'static str {
        match self {
            Self::Hide => "hide",
            Self::MusicNote => "music_note",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|b| b.key() == key)
    }
}

/// Visual template mode used by the independent lyrics / media window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LyricsDisplayMode {
    /// Classic skin dialogue box rendering synced lines as typewriter/subtitle text.
    #[default]
    Classic,
    /// Universal NowPlaying card (album cover, metadata, progress bar, inline lyric).
    NowPlaying,
    /// Universal composable lyrics layout (dual / single / scrolling).
    Lyrics,
}

impl LyricsDisplayMode {
    pub const ALL: [Self; 3] = [Self::Classic, Self::NowPlaying, Self::Lyrics];

    pub fn key(self) -> &'static str {
        match self {
            Self::Classic => "classic",
            Self::NowPlaying => "now_playing",
            Self::Lyrics => "lyrics",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.key() == key)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LyricsSettings {
    /// Master switch for SMTC / media session monitoring & lyrics fetching.
    pub enabled: bool,
    /// Display template mode (`classic`, `now_playing`, `lyrics`).
    pub display_mode: LyricsDisplayMode,
    /// Preset for NowPlaying template (`card`, `compact`, `vinyl`).
    pub now_playing_preset: String,
    /// Override single-line subtitle mode independently of the main display box.
    pub single_line: LyricsSingleLineMode,
    /// Show `♪ Title - Artist` in the dialogue box's nameplate.
    pub show_nameplate: bool,
    /// Secondary line below the current lyric (ignored when single-line is active).
    pub secondary_line: LyricsSecondaryLine,
    /// Animation style when switching or singing lines.
    pub reveal_mode: LyricsRevealMode,
    /// Seconds after pausing before the lyrics box fades out (`0` hides immediately on pause).
    pub pause_hide_secs: u16,
    /// Behaviour when playing a track without synced lyrics.
    pub no_lyrics: LyricsNoLyricsBehavior,
    /// Behaviour during song intro or long interlude gaps.
    pub interlude: LyricsInterludeBehavior,
    /// Gap duration in milliseconds before treating a break between lines as an interlude.
    pub interlude_gap_ms: u32,
    /// Enabled online lyric sources, tried in listed order.
    pub providers: Vec<LyricsProvider>,
    /// Optional local folder scanned for `.lrc` files matching the playing track.
    pub local_dir: Option<String>,
    /// Ignore common web browsers when auto-selecting a media session.
    pub filter_browsers: bool,
    /// Case-insensitive app IDs / process names excluded from auto-selection.
    pub blocked_apps: Vec<String>,
    /// Locked media session app ID; `None` follows the active session automatically.
    pub pinned_app: Option<String>,
}

impl Default for LyricsSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            display_mode: LyricsDisplayMode::Classic,
            now_playing_preset: "card".into(),
            single_line: LyricsSingleLineMode::Follow,
            show_nameplate: true,
            secondary_line: LyricsSecondaryLine::Translation,
            reveal_mode: LyricsRevealMode::Smart,
            pause_hide_secs: 3,
            no_lyrics: LyricsNoLyricsBehavior::ShowTrack,
            interlude: LyricsInterludeBehavior::Hide,
            interlude_gap_ms: 5000,
            providers: LyricsProvider::ALL.to_vec(),
            local_dir: None,
            filter_browsers: true,
            blocked_apps: Vec::new(),
            pinned_app: None,
        }
    }
}

fn sanitize_opt_string(slot: &mut Option<String>, max_chars: usize, dirty: &mut bool) {
    let next = slot
        .as_deref()
        .map(|s| s.trim().chars().take(max_chars).collect::<String>())
        .filter(|s| !s.is_empty());
    if *slot != next {
        *slot = next;
        *dirty = true;
    }
}

impl LyricsSettings {
    pub(crate) fn sanitize(&mut self) -> bool {
        let mut dirty = false;
        sanitize_opt_string(&mut self.local_dir, 1024, &mut dirty);
        sanitize_opt_string(&mut self.pinned_app, 256, &mut dirty);
        if !matches!(
            self.now_playing_preset.as_str(),
            "card" | "compact" | "vinyl"
        ) {
            self.now_playing_preset = "card".into();
            dirty = true;
        }
        clamp_ord(&mut self.pause_hide_secs, 0, 60, &mut dirty);
        clamp_ord(&mut self.interlude_gap_ms, 2_000, 30_000, &mut dirty);

        let mut seen_providers = BTreeSet::new();
        let before_providers = self.providers.len();
        self.providers.retain(|p| seen_providers.insert(*p));
        if self.providers.len() != before_providers {
            dirty = true;
        }

        let mut seen_apps = BTreeSet::new();
        let mut next_apps =
            Vec::with_capacity(self.blocked_apps.len().min(MAX_LYRICS_BLOCKED_APPS));
        for app in &self.blocked_apps {
            let trimmed: String = app.trim().chars().take(256).collect();
            if trimmed.is_empty() {
                continue;
            }
            let key = trimmed.to_ascii_lowercase();
            if seen_apps.insert(key) {
                next_apps.push(trimmed);
                if next_apps.len() >= MAX_LYRICS_BLOCKED_APPS {
                    break;
                }
            }
        }
        if next_apps != self.blocked_apps {
            self.blocked_apps = next_apps;
            dirty = true;
        }

        dirty
    }
}
