use std::process::Command;
use std::time::Duration;

use super::{MediaBackend, RawSession, friendly_app_name};
use crate::model::{PlaybackState, TrackMeta};

const ACTIVE_POLL: Duration = Duration::from_millis(250);
const IDLE_MIN_POLL: Duration = Duration::from_secs(3);
const IDLE_MAX_POLL: Duration = Duration::from_secs(5);

#[derive(Default)]
pub struct MacOsMediaBackend {
    idle_streak: u8,
}

impl MediaBackend for MacOsMediaBackend {
    fn poll(&mut self, now_wall_ms: u64) -> Result<Vec<RawSession>, String> {
        const SCRIPT: &str = r#"
set rec to ASCII character 30
set sep to ASCII character 31
set out to ""
if application "Music" is running then
    tell application "Music"
        set st to player state as string
        if st is "stopped" then
            set row to "com.apple.Music" & sep & "stopped"
        else
            set tr to current track
            set row to "com.apple.Music" & sep & st & sep & (name of tr) & sep & (artist of tr) & sep & (album of tr) & sep & ((duration of tr) as string) & sep & ((player position) as string)
        end if
    end tell
    set out to row
end if
if application "Spotify" is running then
    tell application "Spotify"
        set st to player state as string
        if st is "stopped" then
            set row to "com.spotify.client" & sep & "stopped"
        else
            set tr to current track
            set row to "com.spotify.client" & sep & st & sep & (name of tr) & sep & (artist of tr) & sep & (album of tr) & sep & ((duration of tr) as string) & sep & ((player position) as string)
        end if
    end tell
    if out is "" then
        set out to row
    else
        set out to out & rec & row
    end if
end if
return out
"#;
        let sessions = run_osascript(SCRIPT)
            .map(|out| parse_combined_output(&out, now_wall_ms))
            .unwrap_or_default();
        self.record_poll_result(!sessions.is_empty());
        Ok(sessions)
    }

    fn poll_interval(&self) -> Duration {
        self.current_interval()
    }
}

impl MacOsMediaBackend {
    fn record_poll_result(&mut self, active: bool) {
        if active {
            self.idle_streak = 0;
        } else {
            self.idle_streak = self.idle_streak.saturating_add(1).min(4);
        }
    }

    fn current_interval(&self) -> Duration {
        match self.idle_streak {
            0 => ACTIVE_POLL,
            1 => IDLE_MIN_POLL,
            _ => IDLE_MAX_POLL,
        }
    }
}

fn parse_combined_output(raw: &str, now_wall_ms: u64) -> Vec<RawSession> {
    let mut sessions = Vec::new();
    for record in raw.split('\x1e').map(str::trim).filter(|r| !r.is_empty()) {
        let Some((app_id, rest)) = record.split_once('\x1f') else {
            continue;
        };
        let duration_in_seconds = app_id.trim() == "com.apple.Music";
        if let Some(session) =
            parse_player_output(app_id.trim(), rest, now_wall_ms, duration_in_seconds)
        {
            sessions.push(session);
        }
    }
    sessions
}

fn run_osascript(script: &str) -> Option<String> {
    let output = Command::new("osascript")
        .args(["-e", script])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    (!text.is_empty()).then_some(text)
}

fn parse_player_output(
    app_id: &str,
    raw: &str,
    _now_wall_ms: u64,
    duration_in_seconds: bool,
) -> Option<RawSession> {
    if raw == "stopped" {
        return None;
    }
    let mut parts = raw.split('\x1f');
    let state_str = parts.next()?.trim();
    let status = match state_str {
        "playing" => PlaybackState::Playing,
        "paused" => PlaybackState::Paused,
        _ => PlaybackState::Stopped,
    };
    let title = parts.next()?.trim().to_owned();
    let artist = parts.next().unwrap_or("").trim().to_owned();
    let album = parts.next().unwrap_or("").trim().to_owned();
    let dur_val = parts
        .next()
        .and_then(|s| s.trim().replace(',', ".").parse::<f64>().ok());
    let pos_val = parts
        .next()
        .and_then(|s| s.trim().replace(',', ".").parse::<f64>().ok());

    let duration_ms = dur_val.and_then(|v| {
        if !v.is_finite() || v <= 0.0 {
            None
        } else if duration_in_seconds {
            Some((v * 1000.0).round() as u64)
        } else {
            Some(v.round() as u64)
        }
    });
    let position_ms = pos_val
        .filter(|v| v.is_finite() && *v >= 0.0)
        .map(|v| (v * 1000.0).round() as u64)
        .unwrap_or(0);

    Some(RawSession {
        app_id: app_id.to_owned(),
        app_name: friendly_app_name(app_id),
        status,
        track: TrackMeta {
            title,
            artist,
            album,
            duration_ms,
        },
        position_ms,
        timeline_updated_wall_ms: None,
        rate: 1.0,
        is_system_current: status == PlaybackState::Playing,
        artwork: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_combined_music_and_spotify_records() {
        let raw = concat!(
            "com.apple.Music\x1fplaying\x1fSong A\x1fArtist A\x1fAlbum A\x1f180.5\x1f42.25",
            "\x1e",
            "com.spotify.client\x1fpaused\x1fSong B\x1fArtist B\x1fAlbum B\x1f210000\x1f15.5"
        );
        let sessions = parse_combined_output(raw, 1_000);
        assert_eq!(sessions.len(), 2);
        assert_eq!(sessions[0].app_id, "com.apple.Music");
        assert_eq!(sessions[0].track.duration_ms, Some(180_500));
        assert_eq!(sessions[0].position_ms, 42_250);
        assert_eq!(sessions[1].app_id, "com.spotify.client");
        assert_eq!(sessions[1].track.duration_ms, Some(210_000));
        assert_eq!(sessions[1].position_ms, 15_500);
    }

    #[test]
    fn adaptive_backoff_slows_when_idle_and_resets_when_active() {
        let mut backend = MacOsMediaBackend::default();
        assert_eq!(backend.current_interval(), Duration::from_millis(250));
        backend.record_poll_result(false);
        assert_eq!(backend.current_interval(), Duration::from_secs(3));
        backend.record_poll_result(false);
        assert_eq!(backend.current_interval(), Duration::from_secs(5));
        backend.record_poll_result(true);
        assert_eq!(backend.current_interval(), Duration::from_millis(250));
    }
}
