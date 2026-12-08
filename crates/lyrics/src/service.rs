use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use crossbeam_channel::{Receiver, Sender, after, never, select, unbounded};
use nanatype_settings::LyricsProvider;

use crate::cache::{LyricsStore, now_unix_ms};
use crate::media::{create_backend, select_session, to_session_infos};
use crate::model::{
    FetchStatus, LyricCandidate, LyricsSnapshot, TimelineAnchor, TrackKey, TrackMeta,
};
use crate::providers::{
    build_http_agent, fetch_online, load_manual_file, search_local, sort_candidates,
};

const POLL_INTERVAL: Duration = Duration::from_millis(250);
const SEEK_TOLERANCE_MS: u64 = 450;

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
}

struct FetchRes {
    generation: u64,
    key: TrackKey,
    candidates: Vec<LyricCandidate>,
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

struct ServiceState {
    config: ServiceConfig,
    store: LyricsStore,
    snapshot: LyricsSnapshot,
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
                let _ = fetch_res_tx.send(FetchRes {
                    generation: req.generation,
                    key: req.key,
                    candidates,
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
    let track_changed = state.snapshot.track_key != next_key
        || state.snapshot.active_app_id.as_deref() != Some(session.app_id.as_str());

    state.snapshot.active_app_id = Some(session.app_id.clone());
    state.snapshot.active_app_name = Some(session.app_name.clone());
    state.snapshot.track = (!session.track.is_empty()).then(|| session.track.clone());
    state.snapshot.track_key = next_key;
    state.snapshot.timeline = TimelineAnchor {
        status: session.status,
        anchor_position_ms: session.position_ms,
        anchor_wall_ms: session.anchor_wall_ms,
        rate: session.rate,
        duration_ms: session.track.duration_ms,
    };

    if track_changed {
        if state.snapshot.track.is_some() {
            state.load_candidates_for_current_track(fetch_tx, false);
        } else {
            state.snapshot.fetch_status = FetchStatus::Idle;
            state.snapshot.candidates.clear();
            state.snapshot.selected_index = None;
            state.snapshot.user_offset_ms = 0;
            state.snapshot.manual_lrc_path = None;
        }
    }
}
