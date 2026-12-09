use std::process::Command;

use super::{MediaBackend, RawSession, friendly_app_name};
use crate::model::{PlaybackState, TrackMeta};

#[derive(Default)]
pub struct MacOsMediaBackend;

impl MediaBackend for MacOsMediaBackend {
    fn poll(&mut self, now_wall_ms: u64) -> Result<Vec<RawSession>, String> {
        let mut sessions = Vec::new();
        if process_running("Music")
            && let Some(s) = query_apple_music(now_wall_ms)
        {
            sessions.push(s);
        }
        if process_running("Spotify")
            && let Some(s) = query_spotify(now_wall_ms)
        {
            sessions.push(s);
        }
        Ok(sessions)
    }
}

fn process_running(name: &str) -> bool {
    Command::new("pgrep")
        .args(["-x", name])
        .output()
        .is_ok_and(|o| o.status.success())
}

fn query_apple_music(now_wall_ms: u64) -> Option<RawSession> {
    const SCRIPT: &str = r#"
if application "Music" is not running then return ""
tell application "Music"
    set st to player state as string
    if st is "stopped" then return "stopped"
    set tr to current track
    set sep to ASCII character 31
    return st & sep & (name of tr) & sep & (artist of tr) & sep & (album of tr) & sep & ((duration of tr) as string) & sep & ((player position) as string)
end tell
"#;
    let out = run_osascript(SCRIPT)?;
    parse_player_output(
        "com.apple.Music",
        &out,
        now_wall_ms,
        true, // Music reports duration in seconds
    )
}

fn query_spotify(now_wall_ms: u64) -> Option<RawSession> {
    const SCRIPT: &str = r#"
if application "Spotify" is not running then return ""
tell application "Spotify"
    set st to player state as string
    if st is "stopped" then return "stopped"
    set tr to current track
    set sep to ASCII character 31
    return st & sep & (name of tr) & sep & (artist of tr) & sep & (album of tr) & sep & ((duration of tr) as string) & sep & ((player position) as string)
end tell
"#;
    let out = run_osascript(SCRIPT)?;
    parse_player_output(
        "com.spotify.client",
        &out,
        now_wall_ms,
        false, // Spotify reports duration in milliseconds
    )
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
