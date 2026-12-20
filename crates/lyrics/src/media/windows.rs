use std::collections::HashMap;

use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession, GlobalSystemMediaTransportControlsSessionManager,
    GlobalSystemMediaTransportControlsSessionMediaProperties,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus,
};
use windows::Storage::Streams::{DataReader, IInputStream};
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize};
use windows::core::Interface;

use super::{MediaBackend, RawSession, friendly_app_name};
use crate::model::{MAX_ARTWORK_BYTES, MediaArtwork, MediaControl, PlaybackState, TrackMeta};

/// Difference between Windows FILETIME epoch (1601-01-01) and Unix epoch (1970-01-01) in 100ns ticks.
const WINDOWS_TO_UNIX_TICKS: i64 = 116_444_736_000_000_000;
const MAX_FUTURE_SKEW_MS: u64 = 5_000;
const MAX_PAST_AGE_MS: u64 = 24 * 60 * 60 * 1_000;
const MAX_ARTWORK_CACHE_ENTRIES: usize = 32;

pub struct WindowsSmtcBackend {
    ro_initialized: bool,
    manager: Option<GlobalSystemMediaTransportControlsSessionManager>,
    artwork_cache: HashMap<(String, String), Option<MediaArtwork>>,
}

impl WindowsSmtcBackend {
    pub fn new() -> Self {
        let ro_initialized = unsafe { RoInitialize(RO_INIT_MULTITHREADED).is_ok() };
        Self {
            ro_initialized,
            manager: None,
            artwork_cache: HashMap::new(),
        }
    }

    fn ensure_manager(
        &mut self,
    ) -> Result<&GlobalSystemMediaTransportControlsSessionManager, String> {
        if self.manager.is_none() {
            let op = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
                .map_err(|e| format!("SMTC RequestAsync failed: {e}"))?;
            let mgr = op
                .join()
                .map_err(|e| format!("SMTC session manager unavailable: {e}"))?;
            self.manager = Some(mgr);
        }
        Ok(self.manager.as_ref().expect("initialized above"))
    }
}

impl Drop for WindowsSmtcBackend {
    fn drop(&mut self) {
        self.manager = None;
        if self.ro_initialized {
            unsafe {
                RoUninitialize();
            }
        }
    }
}

impl MediaBackend for WindowsSmtcBackend {
    fn poll(&mut self, now_wall_ms: u64) -> Result<Vec<RawSession>, String> {
        let mgr = self.ensure_manager()?;
        let current_app_id = mgr
            .GetCurrentSession()
            .ok()
            .and_then(|s| s.SourceAppUserModelId().ok())
            .map(|h| h.to_string_lossy());

        let sessions = match mgr.GetSessions() {
            Ok(list) => list,
            Err(e) => {
                // Reset cached manager on RPC disconnection so next poll reacquires cleanly.
                self.manager = None;
                return Err(format!("SMTC GetSessions failed: {e}"));
            }
        };

        let mut out = Vec::new();
        let count = sessions.Size().unwrap_or(0);
        let mut marked_current = false;
        for i in 0..count {
            let Ok(session) = sessions.GetAt(i) else {
                continue;
            };
            if let Some(mut raw) = read_session(&session, now_wall_ms, &mut self.artwork_cache) {
                if !marked_current && current_app_id.as_deref().is_some_and(|id| id == raw.app_id) {
                    raw.is_system_current = true;
                    marked_current = true;
                }
                out.push(raw);
            }
        }
        Ok(out)
    }

    fn control(&mut self, app_id: &str, action: MediaControl) -> Result<(), String> {
        let mgr = self.ensure_manager()?;
        let sessions = mgr
            .GetSessions()
            .map_err(|e| format!("SMTC GetSessions failed: {e}"))?;
        let count = sessions.Size().unwrap_or(0);
        let session = (0..count)
            .filter_map(|i| sessions.GetAt(i).ok())
            .find(|s| {
                s.SourceAppUserModelId()
                    .is_ok_and(|id| id.to_string_lossy() == app_id)
            })
            .ok_or_else(|| format!("no media session for {app_id}"))?;
        let op = match action {
            MediaControl::TogglePlayPause => session.TryTogglePlayPauseAsync(),
            MediaControl::Previous => session.TrySkipPreviousAsync(),
            MediaControl::Next => session.TrySkipNextAsync(),
        }
        .map_err(|e| format!("SMTC {action:?} failed: {e}"))?;
        match op.join() {
            Ok(true) => Ok(()),
            Ok(false) => Err(format!("{app_id} declined {action:?}")),
            Err(e) => Err(format!("SMTC {action:?} failed: {e}")),
        }
    }
}

fn read_session(
    session: &GlobalSystemMediaTransportControlsSession,
    now_wall_ms: u64,
    artwork_cache: &mut HashMap<(String, String), Option<MediaArtwork>>,
) -> Option<RawSession> {
    let app_id = session.SourceAppUserModelId().ok()?.to_string_lossy();
    let app_name = friendly_app_name(&app_id);

    let playback = session.GetPlaybackInfo().ok();
    let status = playback
        .as_ref()
        .and_then(|p| p.PlaybackStatus().ok())
        .map(map_status)
        .unwrap_or(PlaybackState::Stopped);
    let rate = playback
        .as_ref()
        .and_then(|p| p.PlaybackRate().ok())
        .and_then(|r| r.Value().ok())
        .filter(|r| r.is_finite() && *r > 0.0)
        .unwrap_or(1.0);

    let timeline = session.GetTimelineProperties().ok();
    let position_ms = timeline
        .as_ref()
        .and_then(|t| t.Position().ok())
        .map(|ts| (ts.Duration / 10_000).max(0) as u64)
        .unwrap_or(0);
    let end_ms = timeline
        .as_ref()
        .and_then(|t| t.EndTime().ok())
        .map(|ts| (ts.Duration / 10_000).max(0) as u64)
        .filter(|&d| d > 0);
    let timeline_updated_wall_ms = timeline
        .as_ref()
        .and_then(|t| t.LastUpdatedTime().ok())
        .and_then(|dt| parse_smtc_last_updated_ms(dt.UniversalTime, now_wall_ms));

    let props = session
        .TryGetMediaPropertiesAsync()
        .ok()
        .and_then(|op| op.join().ok());
    let title = props
        .as_ref()
        .and_then(|p| p.Title().ok())
        .map(|s| s.to_string_lossy().trim().to_owned())
        .unwrap_or_default();
    let artist = props
        .as_ref()
        .and_then(|p| p.Artist().ok())
        .map(|s| s.to_string_lossy().trim().to_owned())
        .unwrap_or_default();
    let album = props
        .as_ref()
        .and_then(|p| p.AlbumTitle().ok())
        .map(|s| s.to_string_lossy().trim().to_owned())
        .unwrap_or_default();

    let track = TrackMeta {
        title,
        artist,
        album,
        duration_ms: end_ms,
    };
    let artwork = if !track.is_empty() {
        let cache_key = (app_id.clone(), track.key().hash);
        if let Some(cached) = artwork_cache.get(&cache_key) {
            cached.clone()
        } else {
            let art = props.as_ref().and_then(read_thumbnail);
            if artwork_cache.len() >= MAX_ARTWORK_CACHE_ENTRIES {
                artwork_cache.clear();
            }
            artwork_cache.insert(cache_key, art.clone());
            art
        }
    } else {
        None
    };

    Some(RawSession {
        app_id,
        app_name,
        status,
        track,
        position_ms,
        timeline_updated_wall_ms,
        rate,
        is_system_current: false,
        artwork,
    })
}

fn read_thumbnail(
    props: &GlobalSystemMediaTransportControlsSessionMediaProperties,
) -> Option<MediaArtwork> {
    let thumb_ref = props.Thumbnail().ok()?;
    let stream = thumb_ref.OpenReadAsync().ok()?.join().ok()?;
    let size = stream.Size().ok()?;
    if size == 0 || size > MAX_ARTWORK_BYTES as u64 {
        return None;
    }
    let input: IInputStream = stream.cast().ok()?;
    let reader = DataReader::CreateDataReader(&input).ok()?;
    let loaded = reader.LoadAsync(size as u32).ok()?.join().ok()?;
    if loaded == 0 || loaded as usize > MAX_ARTWORK_BYTES {
        return None;
    }
    let mut buf = vec![0u8; loaded as usize];
    reader.ReadBytes(&mut buf).ok()?;
    MediaArtwork::from_bytes(buf)
}

fn parse_smtc_last_updated_ms(ticks: i64, now_wall_ms: u64) -> Option<u64> {
    if ticks <= WINDOWS_TO_UNIX_TICKS {
        return None;
    }
    let unix_ms = ((ticks - WINDOWS_TO_UNIX_TICKS) / 10_000) as u64;
    // Reject future timestamps (e.g. local UTC+8 time written as UniversalTime).
    if unix_ms > now_wall_ms.saturating_add(MAX_FUTURE_SKEW_MS) {
        return None;
    }
    if now_wall_ms.saturating_sub(unix_ms) >= MAX_PAST_AGE_MS {
        return None;
    }
    // Clamp tiny forward clock jitter so anchor_wall_ms <= now_wall_ms.
    Some(unix_ms.min(now_wall_ms))
}

fn map_status(status: GlobalSystemMediaTransportControlsSessionPlaybackStatus) -> PlaybackState {
    match status {
        GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing => PlaybackState::Playing,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus::Paused => PlaybackState::Paused,
        _ => PlaybackState::Stopped,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn to_filetime_ticks(unix_ms: u64) -> i64 {
        WINDOWS_TO_UNIX_TICKS + (unix_ms as i64) * 10_000
    }

    #[test]
    fn parse_smtc_last_updated_ms_validates_and_clamps() {
        let now = 1_700_000_000_000u64;

        assert_eq!(parse_smtc_last_updated_ms(0, now), None);
        assert_eq!(parse_smtc_last_updated_ms(WINDOWS_TO_UNIX_TICKS, now), None);

        let valid_past = now - 12_000;
        assert_eq!(
            parse_smtc_last_updated_ms(to_filetime_ticks(valid_past), now),
            Some(valid_past)
        );

        let small_jitter = now + 1_500;
        assert_eq!(
            parse_smtc_last_updated_ms(to_filetime_ticks(small_jitter), now),
            Some(now)
        );

        let utc8_skew = now + 8 * 3_600_000;
        assert_eq!(
            parse_smtc_last_updated_ms(to_filetime_ticks(utc8_skew), now),
            None
        );

        let ancient = now - 25 * 3_600_000;
        assert_eq!(
            parse_smtc_last_updated_ms(to_filetime_ticks(ancient), now),
            None
        );
    }
}
