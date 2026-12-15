use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use crossbeam_channel::{Receiver, Sender, after, never, select, unbounded};
use nanatype_settings::LyricsProvider;

use crate::cache::{LyricsStore, now_unix_ms};
use crate::media::{RawSession, create_backend, select_session, to_session_infos};
use crate::model::{
    FetchStatus, LyricCandidate, LyricsSnapshot, MAX_ARTWORK_BYTES, MediaArtwork, PlaybackState,
    TimelineAnchor, TrackKey, TrackMeta,
};
use crate::providers::{
    build_http_agent, fetch_online, load_manual_file, search_local, sort_candidates,
};

const POLL_INTERVAL: Duration = Duration::from_millis(250);
const SEEK_TOLERANCE_MS: u64 = 450;
const HEARTBEAT_WINDOW_MS: u64 = 15_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceConfig {
    pub enabled: bool,
    pub providers: Vec<LyricsProvider>,
    pub local_dir: Option<PathBuf>,
    pub filter_browsers: bool,
    pub blocked_apps: Vec<String>,
    pub pinned_app: Option<String>,
}

impl Default for ServiceConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            providers: LyricsProvider::ALL.to_vec(),
            local_dir: None,
            filter_browsers: true,
            blocked_apps: Vec::new(),
            pinned_app: None,
        }
    }
}

#[derive(Debug, Clone)]
pub enum LyricsEvent {
    Snapshot(Arc<LyricsSnapshot>),
    CacheCleared(Result<(), String>),
}

enum Cmd {
    SetConfig(ServiceConfig),
    NudgeOffset(i32),
    ResetOffset,
    SelectCandidate(usize),
    SetManualFile(Option<PathBuf>),
    RefreshSearch,
    ClearCache,
    Shutdown,
}

struct FetchReq {
    generation: u64,
    key: TrackKey,
    track: TrackMeta,
    providers: Vec<LyricsProvider>,
    needs_artwork: bool,
}

struct FetchRes {
    generation: u64,
    key: TrackKey,
    candidates: Vec<LyricCandidate>,
    artwork: Option<MediaArtwork>,
    error: Option<String>,
}

pub struct LyricsService {
    tx: Sender<Cmd>,
    worker: Option<JoinHandle<()>>,
}

impl LyricsService {
    pub fn start(
        config_dir: PathBuf,
        cache_dir: PathBuf,
        initial: ServiceConfig,
        emit: impl Fn(LyricsEvent) + Send + Sync + 'static,
    ) -> Self {
        let (tx, rx) = unbounded();
        let worker = thread::Builder::new()
            .name("nanatype-lyrics".into())
            .spawn(move || run_service(config_dir, cache_dir, initial, rx, emit))
            .ok();
        Self { tx, worker }
    }

    pub fn set_config(&self, config: ServiceConfig) {
        let _ = self.tx.send(Cmd::SetConfig(config));
    }

    pub fn nudge_offset(&self, delta_ms: i32) {
        let _ = self.tx.send(Cmd::NudgeOffset(delta_ms));
    }

    pub fn reset_offset(&self) {
        let _ = self.tx.send(Cmd::ResetOffset);
    }

    pub fn select_candidate(&self, index: usize) {
        let _ = self.tx.send(Cmd::SelectCandidate(index));
    }

    pub fn set_manual_file(&self, path: Option<PathBuf>) {
        let _ = self.tx.send(Cmd::SetManualFile(path));
    }

    pub fn refresh_search(&self) {
        let _ = self.tx.send(Cmd::RefreshSearch);
    }

    pub fn clear_cache(&self) {
        let _ = self.tx.send(Cmd::ClearCache);
    }
}

impl Drop for LyricsService {
    fn drop(&mut self) {
        let _ = self.tx.send(Cmd::Shutdown);
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct RawTimelineSample {
    position_ms: u64,
    updated_wall_ms: Option<u64>,
}

#[derive(Debug, Clone, Default)]
struct TimelineTracker {
    last_raw: Option<RawTimelineSample>,
    stale_same_pos_updates: u8,
    last_same_pos_update_wall: Option<u64>,
}

impl TimelineTracker {
    fn reset(&mut self) {
        self.last_raw = None;
        self.stale_same_pos_updates = 0;
        self.last_same_pos_update_wall = None;
    }

    fn update(
        &mut self,
        prev: &TimelineAnchor,
        session: &RawSession,
        now_wall: u64,
        track_changed: bool,
        same_app: bool,
    ) -> TimelineAnchor {
        let next_raw = RawTimelineSample {
            position_ms: session.position_ms,
            updated_wall_ms: session.timeline_updated_wall_ms,
        };
        let prev_raw = self.last_raw;
        self.last_raw = Some(next_raw);

        // Case 1: New track (or new active player).
        if track_changed {
            self.stale_same_pos_updates = 0;
            self.last_same_pos_update_wall = None;
            let (anchor_position_ms, anchor_wall_ms) =
                if same_app && prev_raw == Some(next_raw) && next_raw.updated_wall_ms.is_some() {
                    // Previous track's TimelineProperties carried over verbatim on track change.
                    (0, now_wall)
                } else {
                    (
                        session.position_ms,
                        session.timeline_updated_wall_ms.unwrap_or(now_wall),
                    )
                };
            return TimelineAnchor {
                status: session.status,
                anchor_position_ms,
                anchor_wall_ms,
                rate: session.rate,
                duration_ms: session.track.duration_ms,
            };
        }

        // Case 2: Player reported a new position_ms (live progress or real seek).
        if prev_raw.map(|r| r.position_ms) != Some(session.position_ms) {
            self.stale_same_pos_updates = 0;
            self.last_same_pos_update_wall = None;
            return TimelineAnchor {
                status: session.status,
                anchor_position_ms: session.position_ms,
                anchor_wall_ms: session.timeline_updated_wall_ms.unwrap_or(now_wall),
                rate: session.rate,
                duration_ms: session.track.duration_ms,
            };
        }

        // Case 3: Playback status changed while raw position_ms stayed identical.
        if prev.status != session.status {
            self.stale_same_pos_updates = 0;
            self.last_same_pos_update_wall = None;
            let has_fresh_ts =
                session.timeline_updated_wall_ms.is_some() && prev_raw != Some(next_raw);
            let (anchor_position_ms, anchor_wall_ms) = match session.status {
                PlaybackState::Stopped => (
                    session.position_ms,
                    session.timeline_updated_wall_ms.unwrap_or(now_wall),
                ),
                PlaybackState::Paused => {
                    if has_fresh_ts {
                        (
                            session.position_ms,
                            session.timeline_updated_wall_ms.unwrap(),
                        )
                    } else {
                        (prev.position_at(now_wall), now_wall)
                    }
                }
                PlaybackState::Playing => {
                    if has_fresh_ts {
                        (
                            session.position_ms,
                            session.timeline_updated_wall_ms.unwrap(),
                        )
                    } else if prev.status == PlaybackState::Stopped {
                        (session.position_ms, now_wall)
                    } else {
                        (prev.anchor_position_ms, now_wall)
                    }
                }
            };
            return TimelineAnchor {
                status: session.status,
                anchor_position_ms,
                anchor_wall_ms,
                rate: session.rate,
                duration_ms: session.track.duration_ms,
            };
        }

        // Case 4: Same track, same status Playing, same position_ms, fresh OS timestamp.
        if session.status == PlaybackState::Playing
            && let Some(upd_wall) = session.timeline_updated_wall_ms
            && prev_raw != Some(next_raw)
        {
            if self.stale_same_pos_updates >= 2 {
                // Broken heartbeat already detected for this track.
            } else if self.stale_same_pos_updates == 1
                && self
                    .last_same_pos_update_wall
                    .is_some_and(|t| upd_wall.saturating_sub(t) > HEARTBEAT_WINDOW_MS)
            {
                self.stale_same_pos_updates = 1;
            } else {
                self.stale_same_pos_updates = self.stale_same_pos_updates.saturating_add(1);
            }
            self.last_same_pos_update_wall = Some(upd_wall);

            if self.stale_same_pos_updates == 1
                && prev.position_at(upd_wall).abs_diff(session.position_ms) > SEEK_TOLERANCE_MS
            {
                return TimelineAnchor {
                    status: session.status,
                    anchor_position_ms: session.position_ms,
                    anchor_wall_ms: upd_wall,
                    rate: session.rate,
                    duration_ms: session.track.duration_ms,
                };
            }
        }

        // Case 5: Preserve existing anchor and keep extrapolating.
        let mut preserved = prev.clone();
        preserved.duration_ms = session.track.duration_ms;
        if (prev.rate - session.rate).abs() > 0.01 {
            preserved.anchor_position_ms = prev.position_at(now_wall);
            preserved.anchor_wall_ms = now_wall;
            preserved.rate = session.rate;
        }
        preserved
    }
}

struct ServiceState {
    config: ServiceConfig,
    store: LyricsStore,
    snapshot: LyricsSnapshot,
    timeline_tracker: TimelineTracker,
    fetch_gen: u64,
    poll_error_reported: bool,
    last_emitted: Option<Arc<LyricsSnapshot>>,
}

impl ServiceState {
    fn new(config_dir: &Path, cache_dir: &Path, config: ServiceConfig) -> Self {
        let snapshot = LyricsSnapshot {
            enabled: config.enabled,
            ..Default::default()
        };
        Self {
            config,
            store: LyricsStore::load(config_dir, cache_dir),
            snapshot,
            timeline_tracker: TimelineTracker::default(),
            fetch_gen: 0,
            poll_error_reported: false,
            last_emitted: None,
        }
    }

    fn emit_if_changed(&mut self, emit: &impl Fn(LyricsEvent)) {
        let changed = self
            .last_emitted
            .as_ref()
            .is_none_or(|prev| snapshots_meaningfully_differ(prev, &self.snapshot));
        if changed {
            let snap = Arc::new(self.snapshot.clone());
            self.last_emitted = Some(snap.clone());
            emit(LyricsEvent::Snapshot(snap));
        }
    }

    fn clear_active_session(&mut self) {
        self.snapshot.active_app_id = None;
        self.snapshot.active_app_name = None;
        self.snapshot.track = None;
        self.snapshot.track_key = None;
        self.snapshot.timeline = TimelineAnchor::default();
        self.snapshot.fetch_status = FetchStatus::Idle;
        self.snapshot.candidates.clear();
        self.snapshot.selected_index = None;
        self.snapshot.user_offset_ms = 0;
        self.snapshot.manual_lrc_path = None;
        self.snapshot.artwork = None;
        self.timeline_tracker.reset();
        self.fetch_gen = self.fetch_gen.wrapping_add(1);
    }

    fn load_candidates_for_current_track(
        &mut self,
        fetch_tx: &Sender<FetchReq>,
        force_online: bool,
    ) {
        let Some(track) = self.snapshot.track.clone() else {
            return;
        };
        let Some(key) = self.snapshot.track_key.clone() else {
            return;
        };

        let ov = self.store.get_override(&key);
        self.snapshot.user_offset_ms = ov.offset_ms;
        self.snapshot.manual_lrc_path = ov.manual_lrc_path.clone();

        let mut candidates: Vec<LyricCandidate> = Vec::new();
        if let Some(manual_path) = ov.manual_lrc_path.as_deref()
            && let Some(c) = load_manual_file(Path::new(manual_path), &track)
        {
            candidates.push(c);
        }
        for c in search_local(self.config.local_dir.as_deref(), &track) {
            if !candidates.iter().any(|e| e.id == c.id) {
                candidates.push(c);
            }
        }

        let cached = if force_online {
            None
        } else {
            self.store.load_cached(&key)
        };
        if let Some(cached_list) = cached {
            for c in cached_list {
                if !candidates.iter().any(|e| e.id == c.id) {
                    candidates.push(c);
                }
            }
        }

        sort_candidates(&mut candidates, &track, &self.config.providers);
        let has_online_in_cache = candidates.iter().any(|c| {
            matches!(
                c.source,
                crate::model::LyricSource::Lrclib
                    | crate::model::LyricSource::Netease
                    | crate::model::LyricSource::QqMusic
            )
        });
        let need_online = !self.config.providers.is_empty()
            && (force_online || (!has_online_in_cache && ov.manual_lrc_path.is_none()));

        self.apply_candidates(candidates, ov.selected_candidate_id.as_deref());

        if need_online {
            self.fetch_gen = self.fetch_gen.wrapping_add(1);
            self.snapshot.fetch_status = FetchStatus::Searching;
            let _ = fetch_tx.send(FetchReq {
                generation: self.fetch_gen,
                key,
                track,
                providers: self.config.providers.clone(),
                needs_artwork: self.snapshot.artwork.is_none(),
            });
        } else {
            self.snapshot.fetch_status = if self.snapshot.candidates.is_empty() {
                FetchStatus::NotFound
            } else {
                FetchStatus::Found
            };
        }
    }

    fn apply_candidates(&mut self, mut list: Vec<LyricCandidate>, preferred_id: Option<&str>) {
        if let Some(track) = &self.snapshot.track {
            sort_candidates(&mut list, track, &self.config.providers);
        }
        let arcs: Vec<Arc<LyricCandidate>> = list.into_iter().map(Arc::new).collect();
        let selected = if let Some(pref) = preferred_id {
            arcs.iter().position(|c| c.id == pref)
        } else {
            None
        }
        .or_else(|| (!arcs.is_empty()).then_some(0));

        self.snapshot.candidates = arcs;
        self.snapshot.selected_index = selected;
    }
}

fn snapshots_meaningfully_differ(prev: &LyricsSnapshot, next: &LyricsSnapshot) -> bool {
    if prev.enabled != next.enabled
        || prev.platform_supported != next.platform_supported
        || prev.sessions != next.sessions
        || prev.active_app_id != next.active_app_id
        || prev.active_app_name != next.active_app_name
        || prev.track != next.track
        || prev.track_key != next.track_key
        || prev.fetch_status != next.fetch_status
        || prev.candidates != next.candidates
        || prev.selected_index != next.selected_index
        || prev.user_offset_ms != next.user_offset_ms
        || prev.manual_lrc_path != next.manual_lrc_path
        || prev.artwork != next.artwork
        || prev.timeline.status != next.timeline.status
        || (prev.timeline.rate - next.timeline.rate).abs() > 0.01
        || prev.timeline.duration_ms != next.timeline.duration_ms
    {
        return true;
    }

    let predicted = prev.timeline.position_at(next.timeline.anchor_wall_ms);
    predicted.abs_diff(next.timeline.anchor_position_ms) > SEEK_TOLERANCE_MS
}

fn run_service(
    config_dir: PathBuf,
    cache_dir: PathBuf,
    initial: ServiceConfig,
    rx: Receiver<Cmd>,
    emit: impl Fn(LyricsEvent) + Send + Sync + 'static,
) {
    let (fetch_req_tx, fetch_req_rx) = unbounded::<FetchReq>();
    let (fetch_res_tx, fetch_res_rx) = unbounded::<FetchRes>();

    let fetch_thread = thread::Builder::new()
        .name("nanatype-lyrics-fetch".into())
        .spawn(move || {
            let agent = build_http_agent();
            while let Ok(req) = fetch_req_rx.recv() {
                let (candidates, error) = fetch_online(&agent, &req.track, &req.providers);
                let artwork = if req.needs_artwork {
                    candidates
                        .iter()
                        .find_map(|c| c.cover_url.as_deref())
                        .and_then(|url| download_artwork(&agent, url))
                } else {
                    None
                };
                let _ = fetch_res_tx.send(FetchRes {
                    generation: req.generation,
                    key: req.key,
                    candidates,
                    artwork,
                    error,
                });
            }
        })
        .ok();

    let mut backend = create_backend();
    let mut state = ServiceState::new(&config_dir, &cache_dir, initial);
    state.emit_if_changed(&emit);

    loop {
        let tick = if state.config.enabled {
            after(POLL_INTERVAL)
        } else {
            never()
        };

        select! {
            recv(rx) -> cmd => match cmd {
                Ok(Cmd::Shutdown) | Err(_) => break,
                Ok(Cmd::SetConfig(next_cfg)) => {
                    let was_enabled = state.config.enabled;
                    let local_changed = state.config.local_dir != next_cfg.local_dir;
                    let providers_changed = state.config.providers != next_cfg.providers;
                    state.config = next_cfg;
                    state.snapshot.enabled = state.config.enabled;
                    if !state.config.enabled {
                        state.snapshot.sessions.clear();
                        state.clear_active_session();
                        state.emit_if_changed(&emit);
                        continue;
                    }
                    if !was_enabled {
                        // Immediately poll on enable.
                        poll_once(&mut *backend, &mut state, &fetch_req_tx);
                    } else if (local_changed || providers_changed) && state.snapshot.track.is_some() {
                        state.load_candidates_for_current_track(&fetch_req_tx, false);
                    } else {
                        poll_once(&mut *backend, &mut state, &fetch_req_tx);
                    }
                    state.emit_if_changed(&emit);
                }
                Ok(Cmd::NudgeOffset(delta)) => {
                    if let Some(key) = state.snapshot.track_key.clone() {
                        let ov = state.store.update_override(&key, |o| {
                            o.offset_ms = o.offset_ms.saturating_add(delta).clamp(-30_000, 30_000);
                        });
                        state.snapshot.user_offset_ms = ov.offset_ms;
                        state.emit_if_changed(&emit);
                    }
                }
                Ok(Cmd::ResetOffset) => {
                    if let Some(key) = state.snapshot.track_key.clone() {
                        let ov = state.store.update_override(&key, |o| o.offset_ms = 0);
                        state.snapshot.user_offset_ms = ov.offset_ms;
                        state.emit_if_changed(&emit);
                    }
                }
                Ok(Cmd::SelectCandidate(idx)) => {
                    if let Some(cand_id) = state.snapshot.candidates.get(idx).map(|c| c.id.clone()) {
                        state.snapshot.selected_index = Some(idx);
                        if let Some(key) = state.snapshot.track_key.clone() {
                            state.store.update_override(&key, |o| {
                                o.selected_candidate_id = Some(cand_id);
                            });
                        }
                        state.emit_if_changed(&emit);
                    }
                }
                Ok(Cmd::SetManualFile(path)) => {
                    if let Some(key) = state.snapshot.track_key.clone() {
                        let str_path = path.as_ref().map(|p| p.display().to_string());
                        state.store.update_override(&key, |o| {
                            o.manual_lrc_path = str_path.clone();
                            if let Some(p) = &str_path {
                                o.selected_candidate_id = Some(format!("manual:{p}"));
                            } else if o.selected_candidate_id.as_deref().is_some_and(|id| id.starts_with("manual:")) {
                                o.selected_candidate_id = None;
                            }
                        });
                        state.load_candidates_for_current_track(&fetch_req_tx, false);
                        state.emit_if_changed(&emit);
                    }
                }
                Ok(Cmd::RefreshSearch) => {
                    if state.config.enabled && state.snapshot.track.is_some() {
                        state.load_candidates_for_current_track(&fetch_req_tx, true);
                        state.emit_if_changed(&emit);
                    }
                }
                Ok(Cmd::ClearCache) => {
                    let res = state.store.clear_cache();
                    emit(LyricsEvent::CacheCleared(res));
                }
            },
            recv(fetch_res_rx) -> res => {
                if let Ok(res) = res
                    && res.generation == state.fetch_gen
                    && state.snapshot.track_key.as_ref() == Some(&res.key)
                {
                    if !res.candidates.is_empty() {
                        state.store.save_cached(&res.key, &res.candidates);
                    }
                    let mut merged: Vec<LyricCandidate> = state
                        .snapshot
                        .candidates
                        .iter()
                        .filter(|c| !matches!(
                            c.source,
                            crate::model::LyricSource::Lrclib
                                | crate::model::LyricSource::Netease
                                | crate::model::LyricSource::QqMusic
                        ))
                        .map(|c| (**c).clone())
                        .collect();
                    for c in res.candidates {
                        if !merged.iter().any(|e| e.id == c.id) {
                            merged.push(c);
                        }
                    }
                    let pref = state.store.get_override(&res.key).selected_candidate_id;
                    state.apply_candidates(merged, pref.as_deref());
                    if state.snapshot.artwork.is_none()
                        && let Some(art) = res.artwork
                    {
                        state.snapshot.artwork = Some(art);
                    }
                    state.snapshot.fetch_status = if !state.snapshot.candidates.is_empty() {
                        FetchStatus::Found
                    } else if let Some(err) = res.error {
                        FetchStatus::Error(err)
                    } else {
                        FetchStatus::NotFound
                    };
                    state.emit_if_changed(&emit);
                }
            },
            recv(tick) -> _ => {
                if state.config.enabled {
                    poll_once(&mut *backend, &mut state, &fetch_req_tx);
                    state.emit_if_changed(&emit);
                }
            }
        }
    }

    drop(fetch_req_tx);
    if let Some(handle) = fetch_thread {
        let _ = handle.join();
    }
}

fn poll_once(
    backend: &mut dyn crate::media::MediaBackend,
    state: &mut ServiceState,
    fetch_tx: &Sender<FetchReq>,
) {
    let now_wall = now_unix_ms();
    let sessions = match backend.poll(now_wall) {
        Ok(list) => {
            state.poll_error_reported = false;
            list
        }
        Err(err) => {
            if !state.poll_error_reported {
                nanatype_diag::report!(crate::diag::SESSION_POLL_FAILED; "{err}");
                state.poll_error_reported = true;
            }
            return;
        }
    };

    state.snapshot.sessions = to_session_infos(&sessions);
    let chosen = select_session(
        &sessions,
        state.config.pinned_app.as_deref(),
        state.config.filter_browsers,
        &state.config.blocked_apps,
    );

    let Some(session) = chosen else {
        state.clear_active_session();
        return;
    };

    let next_key = (!session.track.is_empty()).then(|| session.track.key());
    let same_app = state.snapshot.active_app_id.as_deref() == Some(session.app_id.as_str());
    let track_changed = state.snapshot.track_key != next_key || !same_app;
    let prev_status = state.snapshot.timeline.status;
    let prev_timeline = state.snapshot.timeline.clone();
    let prev_raw_pos = state.timeline_tracker.last_raw.map(|r| r.position_ms);

    state.snapshot.active_app_id = Some(session.app_id.clone());
    state.snapshot.active_app_name = Some(session.app_name.clone());
    state.snapshot.track = (!session.track.is_empty()).then(|| session.track.clone());
    state.snapshot.track_key = next_key;
    state.snapshot.timeline =
        state
            .timeline_tracker
            .update(&prev_timeline, session, now_wall, track_changed, same_app);

    if track_changed {
        state.snapshot.artwork = session.artwork.clone();
        if state.snapshot.track.is_some() {
            state.load_candidates_for_current_track(fetch_tx, false);
        } else {
            state.snapshot.fetch_status = FetchStatus::Idle;
            state.snapshot.candidates.clear();
            state.snapshot.selected_index = None;
            state.snapshot.user_offset_ms = 0;
            state.snapshot.manual_lrc_path = None;
            state.snapshot.artwork = None;
        }
    } else if state.snapshot.artwork.is_none()
        && let Some(art) = &session.artwork
    {
        state.snapshot.artwork = Some(art.clone());
    }

    if track_changed || prev_status != session.status {
        nanatype_diag::event!(
            crate::diag::SESSION_CHANGED,
            status = status_code(state.snapshot.timeline.status),
            has_timeline_ts = session.timeline_updated_wall_ms.is_some(),
            position_ms = state.snapshot.timeline.anchor_position_ms,
            candidates = state.snapshot.candidates.len() as u64
        );
    } else {
        let drift_ms = prev_timeline
            .position_at(state.snapshot.timeline.anchor_wall_ms)
            .abs_diff(state.snapshot.timeline.anchor_position_ms);
        if drift_ms > SEEK_TOLERANCE_MS {
            let reason = if prev_raw_pos != Some(session.position_ms) {
                1u64
            } else {
                2u64
            };
            nanatype_diag::event!(
                crate::diag::TIMELINE_REANCHORED,
                reason = reason,
                position_ms = state.snapshot.timeline.anchor_position_ms,
                drift_ms = drift_ms
            );
        }
    }
}

fn download_artwork(agent: &ureq::Agent, url: &str) -> Option<MediaArtwork> {
    if !url.starts_with("https://") {
        return None;
    }
    let mut resp = agent.get(url).call().ok()?;
    let bytes = resp
        .body_mut()
        .with_config()
        .limit(MAX_ARTWORK_BYTES as u64)
        .read_to_vec()
        .ok()?;
    MediaArtwork::from_bytes(bytes)
}

fn status_code(status: PlaybackState) -> u64 {
    match status {
        PlaybackState::Stopped => 0,
        PlaybackState::Playing => 1,
        PlaybackState::Paused => 2,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::friendly_app_name;

    fn mk_session(
        app_id: &str,
        title: &str,
        status: PlaybackState,
        position_ms: u64,
        timeline_updated_wall_ms: Option<u64>,
        rate: f64,
    ) -> RawSession {
        RawSession {
            app_id: app_id.into(),
            app_name: friendly_app_name(app_id),
            status,
            track: TrackMeta {
                title: title.into(),
                artist: "Artist".into(),
                album: String::new(),
                duration_ms: Some(240_000),
            },
            position_ms,
            timeline_updated_wall_ms,
            rate,
            is_system_current: true,
            artwork: None,
        }
    }

    fn mk_snap(timeline: TimelineAnchor) -> LyricsSnapshot {
        LyricsSnapshot {
            enabled: true,
            active_app_id: Some("cloudmusic.exe".into()),
            track: Some(TrackMeta {
                title: "Song".into(),
                artist: "Artist".into(),
                album: String::new(),
                duration_ms: Some(240_000),
            }),
            timeline,
            ..Default::default()
        }
    }

    #[test]
    fn missing_last_updated_time_and_static_zero_position_extrapolate_without_reset() {
        let mut tracker = TimelineTracker::default();
        let t0 = 1_700_000_000_000u64;
        let s0 = mk_session(
            "cloudmusic.exe",
            "Song",
            PlaybackState::Playing,
            0,
            None,
            1.0,
        );
        let initial_anchor = tracker.update(&TimelineAnchor::default(), &s0, t0, true, false);
        assert_eq!(initial_anchor.anchor_position_ms, 0);
        assert_eq!(initial_anchor.anchor_wall_ms, t0);

        let initial_snap = mk_snap(initial_anchor.clone());
        let mut current = initial_anchor;
        for step in 1..=12 {
            let now = t0 + step * 250;
            let poll = mk_session(
                "cloudmusic.exe",
                "Song",
                PlaybackState::Playing,
                0,
                None,
                1.0,
            );
            current = tracker.update(&current, &poll, now, false, true);
            assert_eq!(current.anchor_position_ms, 0);
            assert_eq!(current.anchor_wall_ms, t0);
            assert_eq!(current.position_at(now), step * 250);
            let next_snap = mk_snap(current.clone());
            assert!(!snapshots_meaningfully_differ(&initial_snap, &next_snap));
        }
        assert_eq!(current.position_at(t0 + 3_000), 3_000);
    }

    #[test]
    fn pause_and_resume_with_missing_timestamp_preserve_extrapolated_position() {
        let mut tracker = TimelineTracker::default();
        let t0 = 1_700_000_000_000u64;
        let s0 = mk_session(
            "cloudmusic.exe",
            "Song",
            PlaybackState::Playing,
            0,
            None,
            1.0,
        );
        let mut current = tracker.update(&TimelineAnchor::default(), &s0, t0, true, false);

        // Pause at +30s while SMTC still reports position_ms = 0, timestamp = None.
        let t_pause = t0 + 30_000;
        let s_pause = mk_session(
            "cloudmusic.exe",
            "Song",
            PlaybackState::Paused,
            0,
            None,
            1.0,
        );
        current = tracker.update(&current, &s_pause, t_pause, false, true);
        assert_eq!(current.status, PlaybackState::Paused);
        assert_eq!(current.anchor_position_ms, 30_000);
        assert_eq!(current.position_at(t_pause + 5_000), 30_000);

        // Resume at +40s; position must continue from 30s, not jump back to 0.
        let t_resume = t_pause + 10_000;
        let s_resume = mk_session(
            "cloudmusic.exe",
            "Song",
            PlaybackState::Playing,
            0,
            None,
            1.0,
        );
        current = tracker.update(&current, &s_resume, t_resume, false, true);
        assert_eq!(current.status, PlaybackState::Playing);
        assert_eq!(current.anchor_position_ms, 30_000);
        assert_eq!(current.anchor_wall_ms, t_resume);
        assert_eq!(current.position_at(t_resume + 2_500), 32_500);
    }

    #[test]
    fn coarse_one_second_ticks_with_none_timestamp_extrapolate_and_accept_seek() {
        let mut tracker = TimelineTracker::default();
        let t0 = 1_700_000_000_000u64;
        let s0 = mk_session("player", "Song", PlaybackState::Playing, 0, None, 1.0);
        let mut current = tracker.update(&TimelineAnchor::default(), &s0, t0, true, false);

        // Polls at 250, 500, 750ms still see position_ms = 0; anchor stays at t0.
        for ms in [250u64, 500, 750] {
            let poll = mk_session("player", "Song", PlaybackState::Playing, 0, None, 1.0);
            current = tracker.update(&current, &poll, t0 + ms, false, true);
            assert_eq!(current.anchor_wall_ms, t0);
            assert_eq!(current.position_at(t0 + ms), ms);
        }

        // At 1000ms, coarse player ticks to 1000ms.
        let s1 = mk_session("player", "Song", PlaybackState::Playing, 1_000, None, 1.0);
        current = tracker.update(&current, &s1, t0 + 1_000, false, true);
        assert_eq!(current.anchor_position_ms, 1_000);
        assert_eq!(current.anchor_wall_ms, t0 + 1_000);

        // Real backward seek to 200ms at t0 + 1250ms.
        let s_seek = mk_session("player", "Song", PlaybackState::Playing, 200, None, 1.0);
        current = tracker.update(&current, &s_seek, t0 + 1_250, false, true);
        assert_eq!(current.anchor_position_ms, 200);
        assert_eq!(current.anchor_wall_ms, t0 + 1_250);
    }

    #[test]
    fn compliant_smtc_player_extrapolates_and_handles_seek_and_repeat_one() {
        let mut tracker = TimelineTracker::default();
        let t0 = 1_700_000_000_000u64;
        let s0 = mk_session(
            "spotify.exe",
            "Song",
            PlaybackState::Playing,
            0,
            Some(t0),
            1.0,
        );
        let mut current = tracker.update(&TimelineAnchor::default(), &s0, t0, true, false);

        // Unchanged timestamp at +2s keeps extrapolating.
        let s_poll = mk_session(
            "spotify.exe",
            "Song",
            PlaybackState::Playing,
            0,
            Some(t0),
            1.0,
        );
        current = tracker.update(&current, &s_poll, t0 + 2_000, false, true);
        assert_eq!(current.position_at(t0 + 5_000), 5_000);

        // User seeks back to 0:00 at t0 + 5s.
        let s_seek = mk_session(
            "spotify.exe",
            "Song",
            PlaybackState::Playing,
            0,
            Some(t0 + 5_000),
            1.0,
        );
        current = tracker.update(&current, &s_seek, t0 + 5_000, false, true);
        assert_eq!(current.anchor_position_ms, 0);
        assert_eq!(current.anchor_wall_ms, t0 + 5_000);

        // Repeat-One loops back to 0:00 after > 15s (at t0 + 25s).
        let s_repeat = mk_session(
            "spotify.exe",
            "Song",
            PlaybackState::Playing,
            0,
            Some(t0 + 25_000),
            1.0,
        );
        current = tracker.update(&current, &s_repeat, t0 + 25_000, false, true);
        assert_eq!(current.anchor_position_ms, 0);
        assert_eq!(current.anchor_wall_ms, t0 + 25_000);
    }

    #[test]
    fn broken_heartbeat_same_pos_updates_stop_resetting() {
        for interval in [250u64, 1_000] {
            let mut tracker = TimelineTracker::default();
            let t0 = 1_700_000_000_000u64;
            let s0 = mk_session(
                "broken.exe",
                "Song",
                PlaybackState::Playing,
                0,
                Some(t0),
                1.0,
            );
            let mut current = tracker.update(&TimelineAnchor::default(), &s0, t0, true, false);

            for step in 1..=20 {
                let now = t0 + step * interval;
                let poll = mk_session(
                    "broken.exe",
                    "Song",
                    PlaybackState::Playing,
                    0,
                    Some(now),
                    1.0,
                );
                current = tracker.update(&current, &poll, now, false, true);
            }
            let total_ms = 20 * interval;
            // After at most one initial 1s heartbeat, the anchor must stay fixed and extrapolate.
            assert!(
                current.position_at(t0 + total_ms) >= total_ms - interval,
                "interval={interval}: pos={}",
                current.position_at(t0 + total_ms)
            );
        }
    }

    #[test]
    fn track_change_carrying_stale_timeline_starts_at_zero() {
        let mut tracker = TimelineTracker::default();
        let t0 = 1_700_000_000_000u64;
        let s1 = mk_session(
            "cloudmusic.exe",
            "Song A",
            PlaybackState::Playing,
            0,
            Some(t0),
            1.0,
        );
        let mut current = tracker.update(&TimelineAnchor::default(), &s1, t0, true, false);

        // 180s later, track switches to Song B in same app, but TimelineProperties carried over verbatim.
        let t_switch = t0 + 180_000;
        let s2 = mk_session(
            "cloudmusic.exe",
            "Song B",
            PlaybackState::Playing,
            0,
            Some(t0),
            1.0,
        );
        current = tracker.update(&current, &s2, t_switch, true, true);
        assert_eq!(current.anchor_position_ms, 0);
        assert_eq!(current.anchor_wall_ms, t_switch);
        assert_eq!(current.position_at(t_switch + 1_000), 1_000);
    }

    #[test]
    fn rate_change_rebases_smoothly_at_extrapolated_position() {
        let mut tracker = TimelineTracker::default();
        let t0 = 1_700_000_000_000u64;
        let s0 = mk_session(
            "player.exe",
            "Song",
            PlaybackState::Playing,
            0,
            Some(t0),
            1.0,
        );
        let mut current = tracker.update(&TimelineAnchor::default(), &s0, t0, true, false);

        let t_rate = t0 + 10_000;
        let s_fast = mk_session(
            "player.exe",
            "Song",
            PlaybackState::Playing,
            0,
            Some(t0),
            2.0,
        );
        current = tracker.update(&current, &s_fast, t_rate, false, true);
        assert_eq!(current.anchor_position_ms, 10_000);
        assert_eq!(current.anchor_wall_ms, t_rate);
        assert_eq!(current.rate, 2.0);
        assert_eq!(current.position_at(t_rate + 3_000), 16_000);
    }

    #[test]
    fn artwork_sniffing_and_snapshot_diff() {
        let mut png = vec![0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1A, b'\n'];
        png.extend_from_slice(&[1, 2, 3, 4]);
        let art_a = MediaArtwork::from_bytes(png).expect("valid png header");
        assert_eq!(art_a.mime, "image/png");

        let jpg = vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10];
        let art_b = MediaArtwork::from_bytes(jpg).expect("valid jpeg header");
        assert_eq!(art_b.mime, "image/jpeg");

        assert!(MediaArtwork::from_bytes(b"not-an-image".to_vec()).is_none());

        let t0 = 1_700_000_000_000u64;
        let mut s1 = mk_snap(TimelineAnchor {
            status: PlaybackState::Paused,
            anchor_position_ms: 10_000,
            anchor_wall_ms: t0,
            rate: 1.0,
            duration_ms: Some(240_000),
        });
        let mut s2 = s1.clone();
        assert!(!snapshots_meaningfully_differ(&s1, &s2));
        s1.artwork = Some(art_a);
        assert!(snapshots_meaningfully_differ(&s2, &s1));
        s2.artwork = Some(art_b);
        assert!(snapshots_meaningfully_differ(&s1, &s2));
    }
}
