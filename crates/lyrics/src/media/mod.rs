#[cfg(target_os = "macos")]
mod macos;
#[cfg(not(any(windows, target_os = "macos")))]
mod stub;
#[cfg(windows)]
mod windows;

use crate::model::{MediaArtwork, MediaControl, MediaSessionInfo, PlaybackState, TrackMeta};

/// Whether this platform's backend can send [`MediaControl`] to a player.
pub const MEDIA_CONTROL_SUPPORTED: bool = cfg!(windows);

#[derive(Debug, Clone)]
pub struct RawSession {
    pub app_id: String,
    pub app_name: String,
    pub status: PlaybackState,
    pub track: TrackMeta,
    pub position_ms: u64,
    pub timeline_updated_wall_ms: Option<u64>,
    pub rate: f64,
    pub is_system_current: bool,
    pub artwork: Option<MediaArtwork>,
}

use std::time::Duration;

pub trait MediaBackend: Send {
    fn poll(&mut self, now_wall_ms: u64) -> Result<Vec<RawSession>, String>;

    fn poll_interval(&self) -> Duration {
        Duration::from_millis(250)
    }

    /// Send `action` to the session of `app_id`. Only backends that report
    /// [`MEDIA_CONTROL_SUPPORTED`] implement it.
    fn control(&mut self, _app_id: &str, _action: MediaControl) -> Result<(), String> {
        Err("media control is not supported on this platform".into())
    }
}

pub fn create_backend() -> Box<dyn MediaBackend> {
    #[cfg(windows)]
    {
        Box::new(windows::WindowsSmtcBackend::new())
    }
    #[cfg(target_os = "macos")]
    {
        Box::new(macos::MacOsMediaBackend::default())
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        Box::new(stub::StubMediaBackend)
    }
}

pub fn is_browser_app(app_id: &str) -> bool {
    let lower = app_id.trim().to_ascii_lowercase();
    [
        "chrome",
        "msedge",
        "edge",
        "firefox",
        "brave",
        "opera",
        "vivaldi",
        "arc.exe",
        "company.thebrowser.browser",
        "safari",
        "chromium",
        "360se",
        "qqbrowser",
        "sogouexplorer",
        "waterfox",
        "zen.exe",
        "librewolf",
    ]
    .iter()
    .any(|b| lower.contains(b))
}

pub fn friendly_app_name(app_id: &str) -> String {
    let trimmed = app_id.trim();
    if trimmed.is_empty() {
        return "Media Player".to_owned();
    }
    let lower = trimmed.to_ascii_lowercase();
    let known = [
        ("cloudmusic", "网易云音乐"),
        ("netease", "网易云音乐"),
        ("qqmusic", "QQ 音乐"),
        ("kugou", "酷狗音乐"),
        ("kuwo", "酷我音乐"),
        ("spotify", "Spotify"),
        ("com.apple.music", "Apple Music"),
        ("applemusic", "Apple Music"),
        ("apple music", "Apple Music"),
        ("itunes", "iTunes"),
        ("foobar2000", "foobar2000"),
        ("musicbee", "MusicBee"),
        ("aimp", "AIMP"),
        ("potplayer", "PotPlayer"),
        ("vlc", "VLC"),
        ("yesplaymusic", "YesPlayMusic"),
        ("lx-music", "LX Music"),
        ("lxmusic", "LX Music"),
        ("saltplayer", "Salt Player"),
        ("cider", "Cider"),
        ("msedge", "Microsoft Edge"),
        ("chrome", "Google Chrome"),
        ("firefox", "Firefox"),
        ("brave", "Brave"),
        ("opera", "Opera"),
        ("vivaldi", "Vivaldi"),
        ("zune", "Windows Media Player"),
        ("microsoft.mediaplayer", "Windows Media Player"),
    ];
    for (needle, label) in known {
        if lower.contains(needle) {
            return label.to_owned();
        }
    }
    // Strip UWP package family suffixes or .exe extensions for display.
    let base = trimmed
        .split('!')
        .next()
        .unwrap_or(trimmed)
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(trimmed);
    let base = base
        .strip_suffix(".exe")
        .or_else(|| base.strip_suffix(".EXE"))
        .unwrap_or(base);
    if base.is_empty() {
        trimmed.to_owned()
    } else {
        base.to_owned()
    }
}

pub fn to_session_infos(sessions: &[RawSession]) -> Vec<MediaSessionInfo> {
    sessions
        .iter()
        .map(|s| MediaSessionInfo {
            app_id: s.app_id.clone(),
            app_name: s.app_name.clone(),
            status: s.status,
            track: s.track.clone(),
            is_system_current: s.is_system_current,
        })
        .collect()
}

fn is_blocked(app_id: &str, filter_browsers: bool, blocked_apps: &[String]) -> bool {
    if filter_browsers && is_browser_app(app_id) {
        return true;
    }
    let lower = app_id.trim().to_ascii_lowercase();
    blocked_apps.iter().any(|b| {
        let b = b.trim().to_ascii_lowercase();
        !b.is_empty() && (lower == b || lower.contains(&b))
    })
}

/// Select the best matching session according to lock/filter rules.
pub fn select_session<'a>(
    sessions: &'a [RawSession],
    pinned_app: Option<&str>,
    filter_browsers: bool,
    blocked_apps: &[String],
) -> Option<&'a RawSession> {
    if let Some(pinned) = pinned_app.map(str::trim).filter(|s| !s.is_empty()) {
        return sessions
            .iter()
            .find(|s| s.app_id.eq_ignore_ascii_case(pinned));
    }

    let allowed = sessions
        .iter()
        .filter(|s| !s.track.is_empty() && !is_blocked(&s.app_id, filter_browsers, blocked_apps))
        .collect::<Vec<_>>();

    if allowed.is_empty() {
        return None;
    }

    // Priority:
    // 1. System-current playing session
    // 2. Any playing session
    // 3. System-current paused session
    // 4. Any paused session
    // 5. System-current session
    allowed
        .iter()
        .copied()
        .find(|s| s.is_system_current && s.status == PlaybackState::Playing)
        .or_else(|| {
            allowed
                .iter()
                .copied()
                .find(|s| s.status == PlaybackState::Playing)
        })
        .or_else(|| {
            allowed
                .iter()
                .copied()
                .find(|s| s.is_system_current && s.status == PlaybackState::Paused)
        })
        .or_else(|| {
            allowed
                .iter()
                .copied()
                .find(|s| s.status == PlaybackState::Paused)
        })
        .or_else(|| allowed.iter().copied().find(|s| s.is_system_current))
        .or_else(|| allowed.first().copied())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk(app_id: &str, status: PlaybackState, current: bool, title: &str) -> RawSession {
        RawSession {
            app_id: app_id.into(),
            app_name: friendly_app_name(app_id),
            status,
            track: TrackMeta {
                title: title.into(),
                artist: "Artist".into(),
                album: String::new(),
                duration_ms: Some(180_000),
            },
            position_ms: 10_000,
            timeline_updated_wall_ms: Some(1_000),
            rate: 1.0,
            is_system_current: current,
            artwork: None,
        }
    }

    #[test]
    fn session_selection_filters_browsers_and_respects_pinning() {
        let sessions = vec![
            mk("msedge.exe", PlaybackState::Playing, true, "Video"),
            mk("cloudmusic.exe", PlaybackState::Playing, false, "Song"),
        ];
        let picked = select_session(&sessions, None, true, &[]).unwrap();
        assert_eq!(picked.app_id, "cloudmusic.exe");

        let pinned = select_session(&sessions, Some("msedge.exe"), true, &[]).unwrap();
        assert_eq!(pinned.app_id, "msedge.exe");

        let blocked = select_session(&sessions, None, true, &["cloudmusic.exe".into()]);
        assert!(blocked.is_none());
    }
}
