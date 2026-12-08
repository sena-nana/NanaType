use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession, GlobalSystemMediaTransportControlsSessionManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus,
};
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize};

use super::{MediaBackend, RawSession, friendly_app_name};
use crate::model::{PlaybackState, TrackMeta};

/// Difference between Windows FILETIME epoch (1601-01-01) and Unix epoch (1970-01-01) in 100ns ticks.
const WINDOWS_TO_UNIX_TICKS: i64 = 116_444_736_000_000_000;

pub struct WindowsSmtcBackend {
    ro_initialized: bool,
    manager: Option<GlobalSystemMediaTransportControlsSessionManager>,
}

impl WindowsSmtcBackend {
    pub fn new() -> Self {
        let ro_initialized = unsafe { RoInitialize(RO_INIT_MULTITHREADED).is_ok() };
        Self {
            ro_initialized,
            manager: None,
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
            if let Some(mut raw) = read_session(&session, now_wall_ms) {
                if !marked_current && current_app_id.as_deref().is_some_and(|id| id == raw.app_id) {
                    raw.is_system_current = true;
                    marked_current = true;
                }
                out.push(raw);
            }
        }
        Ok(out)
    }
}

fn read_session(
    session: &GlobalSystemMediaTransportControlsSession,
    now_wall_ms: u64,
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
    let anchor_wall_ms = timeline
        .as_ref()
        .and_then(|t| t.LastUpdatedTime().ok())
        .and_then(|dt| {
            let ticks = dt.UniversalTime;
            if ticks <= WINDOWS_TO_UNIX_TICKS {
                None
            } else {
                let unix_ms = ((ticks - WINDOWS_TO_UNIX_TICKS) / 10_000) as u64;
                // Guard against bogus timestamps far from current wall clock.
                (unix_ms.abs_diff(now_wall_ms) < 24 * 60 * 60 * 1_000).then_some(unix_ms)
            }
        })
        .unwrap_or(now_wall_ms);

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

    Some(RawSession {
        app_id,
        app_name,
        status,
        track: TrackMeta {
            title,
            artist,
            album,
            duration_ms: end_ms,
        },
        position_ms,
        anchor_wall_ms,
        rate,
        is_system_current: false,
    })
}

fn map_status(status: GlobalSystemMediaTransportControlsSessionPlaybackStatus) -> PlaybackState {
    match status {
        GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing => PlaybackState::Playing,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus::Paused => PlaybackState::Paused,
        _ => PlaybackState::Stopped,
    }
}
