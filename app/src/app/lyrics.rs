use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use nanatype_core::{DisplayView, Reveal, SegmentReveal};
use nanatype_lyrics::{
    FetchStatus, LyricCandidate, LyricLine, LyricSource, LyricsEvent, LyricsService,
    LyricsSnapshot, MediaSessionInfo, PlaybackState, ServiceConfig, TimelinePosition,
    resolve_timeline,
};
use nanatype_model::{
    Document, Entrance, EntranceKind, Inline, Paragraph, Rgba8, Size, Speaker, Style, TextRun,
};
use nanatype_settings::{
    LyricsInterludeBehavior, LyricsNoLyricsBehavior, LyricsRevealMode, LyricsSecondaryLine,
    LyricsSettings, Settings,
};

use super::App;
use crate::clock;
use crate::msg::{LyricsMsg, Msg};
use crate::ui::scene::{LyricLineItem, LyricsSceneState, MediaSceneState};

const SEEK_REDRAW_TOLERANCE_MS: u64 = 450;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LyricsCandidateUi {
    pub index: usize,
    pub source: LyricSource,
    pub title: String,
    pub artist: String,
    pub has_synced: bool,
    pub has_word_sync: bool,
    pub has_translation: bool,
    pub selected: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LyricsSessionUi {
    pub app_id: String,
    pub app_name: String,
    pub track_label: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct UiState {
    pub enabled: bool,
    pub platform_supported: bool,
    pub status: PlaybackState,
    pub fetch_status: FetchStatus,
    pub app_id: Option<String>,
    pub app_name: Option<String>,
    pub track_label: String,
    pub active_line: String,
    pub user_offset_ms: i32,
    pub manual_lrc_path: Option<String>,
    pub selected_source: Option<LyricSource>,
    pub candidates: Vec<LyricsCandidateUi>,
    pub sessions: Vec<LyricsSessionUi>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct RenderedSignature {
    empty: bool,
    primary: String,
    secondary: Option<String>,
    speaker: String,
    mode: LyricsRevealMode,
    reduced_motion: bool,
    paused: bool,
    user_offset_ms: i32,
    word_synced: bool,
    origin_ms: Option<u64>,
}

pub struct LyricsController {
    pub service: Option<LyricsService>,
    config_dir: PathBuf,
    cache_dir: PathBuf,
    post: Arc<dyn Fn(Msg) + Send + Sync>,
    snapshot: Arc<LyricsSnapshot>,
    tick_generation: u64,
    pause_since_ms: Option<u64>,
    revision: u64,
    last_rendered: Option<RenderedSignature>,
    last_track_hash: Option<String>,
    track_changed_ms: u64,
    cached_cover_hash: Option<String>,
    cached_cover_url: Option<String>,
    cached_cover_accent: Option<Rgba8>,
    cached_cover_texture: Option<Arc<nanatype_theme::ShaderTexture>>,
    last_broadcast_media: Option<(Option<String>, PlaybackState, bool)>,
    last_broadcast_lyric: Option<(String, String, bool)>,
}

impl LyricsController {
    pub fn new(
        config_dir: PathBuf,
        cache_dir: PathBuf,
        settings: &Settings,
        post: impl Fn(Msg) + Send + Sync + 'static,
    ) -> Self {
        let initial = service_config(&settings.lyrics);
        let initial_snapshot = LyricsSnapshot {
            enabled: initial.enabled,
            ..Default::default()
        };
        let post: Arc<dyn Fn(Msg) + Send + Sync> = Arc::new(post);
        let service = initial.enabled.then(|| {
            let emit = Arc::clone(&post);
            LyricsService::start(
                config_dir.clone(),
                cache_dir.clone(),
                initial,
                move |event| emit(Msg::Lyrics(LyricsMsg::Event(event))),
            )
        });
        Self {
            service,
            config_dir,
            cache_dir,
            post,
            snapshot: Arc::new(initial_snapshot),
            tick_generation: 0,
            pause_since_ms: None,
            revision: 0,
            last_rendered: None,
            last_track_hash: None,
            track_changed_ms: 0,
            cached_cover_hash: None,
            cached_cover_url: None,
            cached_cover_accent: None,
            cached_cover_texture: None,
            last_broadcast_media: None,
            last_broadcast_lyric: None,
        }
    }

    fn ensure_service(&mut self, cfg: ServiceConfig) -> &LyricsService {
        let config_dir = self.config_dir.clone();
        let cache_dir = self.cache_dir.clone();
        let post = Arc::clone(&self.post);
        self.service.get_or_insert_with(|| {
            LyricsService::start(config_dir, cache_dir, cfg, move |event| {
                post(Msg::Lyrics(LyricsMsg::Event(event)));
            })
        })
    }
}

fn service_config(cfg: &LyricsSettings) -> ServiceConfig {
    ServiceConfig {
        enabled: cfg.enabled,
        providers: cfg.providers.clone(),
        local_dir: cfg.local_dir.as_deref().map(PathBuf::from),
        filter_browsers: cfg.filter_browsers,
        blocked_apps: cfg.blocked_apps.clone(),
        pinned_app: cfg.pinned_app.clone(),
    }
}

fn candidate_ui(c: &LyricCandidate, index: usize, selected: Option<usize>) -> LyricsCandidateUi {
    LyricsCandidateUi {
        index,
        source: c.source.clone(),
        title: c.title.clone(),
        artist: c.artist.clone(),
        has_synced: c.has_synced,
        has_word_sync: c.has_word_sync,
        has_translation: c.has_translation,
        selected: selected == Some(index),
    }
}

fn session_ui(s: &MediaSessionInfo) -> LyricsSessionUi {
    LyricsSessionUi {
        app_id: s.app_id.clone(),
        app_name: s.app_name.clone(),
        track_label: s.track.display_label(),
    }
}

fn build_ui_state(enabled: bool, snap: &LyricsSnapshot, active_line: String) -> UiState {
    let active_cand = snap.active_candidate();
    UiState {
        enabled,
        platform_supported: snap.platform_supported,
        status: snap.timeline.status,
        fetch_status: snap.fetch_status.clone(),
        app_id: snap.active_app_id.clone(),
        app_name: snap.active_app_name.clone(),
        track_label: snap
            .track
            .as_ref()
            .map(|t| t.display_label())
            .unwrap_or_default(),
        active_line,
        user_offset_ms: snap.user_offset_ms,
        manual_lrc_path: snap.manual_lrc_path.clone(),
        selected_source: active_cand.map(|c| c.source.clone()),
        candidates: snap
            .candidates
            .iter()
            .enumerate()
            .map(|(i, c)| candidate_ui(c, i, snap.selected_index))
            .collect(),
        sessions: snap.sessions.iter().map(session_ui).collect(),
    }
}

/// Option list (`app_id`, display label) for the player-selector dropdowns,
/// preserving a persisted `pinned_app` even when that player is not active.
pub fn player_options(
    st: &UiState,
    pinned_app: Option<&str>,
    auto_label: String,
    include_track: bool,
) -> Vec<(String, String)> {
    let mut opts = vec![(String::new(), auto_label)];
    for sess in &st.sessions {
        let label = if !include_track || sess.track_label.is_empty() {
            sess.app_name.clone()
        } else {
            format!("{} ({})", sess.app_name, sess.track_label)
        };
        opts.push((sess.app_id.clone(), label));
    }
    if let Some(pin) = pinned_app
        && !opts.iter().any(|(id, _)| id.eq_ignore_ascii_case(pin))
    {
        opts.push((pin.to_owned(), nanatype_lyrics::friendly_app_name(pin)));
    }
    opts
}

fn segment_reveal(origin_ms: u64, offsets: Vec<u32>, total_u32: u32) -> Reveal {
    Reveal {
        visible_from: 0,
        shown: 0,
        segment: Some(SegmentReveal {
            origin_ms,
            start: 0,
            reveal_ms: Arc::from(offsets),
        }),
        unit_times: None,
        hidden_from: total_u32,
    }
}

fn secondary_text<'a>(
    mode: LyricsSecondaryLine,
    single_line: bool,
    line: &'a LyricLine,
    next: Option<&'a LyricLine>,
) -> Option<&'a str> {
    if single_line {
        return None;
    }
    let raw = match mode {
        LyricsSecondaryLine::Translation => line.translation.as_deref(),
        LyricsSecondaryLine::Romaji => line.romaji.as_deref(),
        LyricsSecondaryLine::NextLine => next.map(|n| n.text.as_str()),
        LyricsSecondaryLine::Off => None,
    }?;
    let trimmed = raw.trim();
    (!trimmed.is_empty()).then_some(trimmed)
}

fn build_word_offsets(
    line: &LyricLine,
    primary_units: usize,
    total_units: usize,
    rate: f64,
) -> Option<Vec<u32>> {
    if line.words.is_empty() || primary_units == 0 {
        return None;
    }
    let mut offsets = Vec::with_capacity(total_units);
    let mut last_off = 0u32;
    for w in &line.words {
        let count = Document::plain(&w.text).units().len();
        if count == 0 {
            continue;
        }
        let rel_start = w.start_ms.saturating_sub(line.start_ms);
        let dur = w.duration_ms;
        for step in 0..count {
            if offsets.len() >= primary_units {
                break;
            }
            let frac = if count <= 1 {
                0.0
            } else {
                step as f64 / count as f64
            };
            let raw_ms = rel_start as f64 + (dur as f64) * frac;
            let scaled = ((raw_ms / rate).round().max(0.0) as u64).min(u64::from(u32::MAX)) as u32;
            last_off = last_off.max(scaled);
            offsets.push(last_off);
        }
    }
    while offsets.len() < primary_units {
        offsets.push(last_off);
    }
    while offsets.len() < total_units {
        offsets.push(0);
    }
    Some(offsets)
}

fn build_typewriter_offsets(
    line: &LyricLine,
    end_ms: u64,
    primary_units: usize,
    total_units: usize,
    rate: f64,
) -> Vec<u32> {
    let mut offsets = Vec::with_capacity(total_units);
    let span = end_ms.saturating_sub(line.start_ms).clamp(400, 6_000) * 80 / 100;
    for i in 0..primary_units {
        let raw_ms = if primary_units <= 1 {
            0.0
        } else {
            span as f64 * (i as f64 / (primary_units - 1) as f64)
        };
        let scaled = ((raw_ms / rate).round().max(0.0) as u64).min(u64::from(u32::MAX)) as u32;
        offsets.push(scaled);
    }
    while offsets.len() < total_units {
        offsets.push(0);
    }
    offsets
}

impl App {
    pub(super) fn lyrics_start(&mut self) {
        self.lyrics_update_display();
    }

    pub(super) fn lyrics_configure(&mut self) {
        let cfg = service_config(&self.settings.lyrics);
        if cfg.enabled {
            let was_running = self.session.lyrics.service.is_some();
            let svc = self.session.lyrics.ensure_service(cfg.clone());
            if was_running {
                svc.set_config(cfg);
            }
        } else if self.session.lyrics.service.take().is_some()
            || self.session.lyrics.snapshot.enabled
        {
            self.session.lyrics.pause_since_ms = None;
            self.session.lyrics.snapshot = Arc::new(LyricsSnapshot {
                enabled: false,
                ..Default::default()
            });
        }
        self.lyrics_update_display();
    }

    pub(super) fn lyrics_toggle_enabled(&mut self) {
        self.edit(|s| {
            if !s.lyrics.enabled {
                s.lyrics.enabled = true;
                if !s.overlays.lyrics.visible && !s.output.lyrics.enabled {
                    s.overlays.lyrics.visible = true;
                }
            } else {
                s.lyrics.enabled = false;
                s.overlays.lyrics.visible = false;
            }
        });
    }

    pub(super) fn lyrics_msg(&mut self, msg: LyricsMsg) {
        match msg {
            LyricsMsg::ToggleEnabled => self.lyrics_toggle_enabled(),
            LyricsMsg::Event(LyricsEvent::Snapshot(snap)) => {
                let paused_with_track =
                    snap.timeline.status == PlaybackState::Paused && snap.track.is_some();
                if paused_with_track {
                    if self.session.lyrics.pause_since_ms.is_none() {
                        self.session.lyrics.pause_since_ms = Some(clock::now_ms());
                    }
                } else {
                    self.session.lyrics.pause_since_ms = None;
                }
                self.session.lyrics.snapshot = snap;
                self.lyrics_update_display();
            }
            LyricsMsg::Event(LyricsEvent::CacheCleared(res)) => match res {
                Ok(()) => self.notice(self.ui.now_t("lyrics-cache-cleared"), false),
                Err(err) => self.notice(err, true),
            },
            LyricsMsg::NudgeOffset(delta) => {
                if let Some(svc) = &self.session.lyrics.service {
                    svc.nudge_offset(delta);
                }
            }
            LyricsMsg::ResetOffset => {
                if let Some(svc) = &self.session.lyrics.service {
                    svc.reset_offset();
                }
            }
            LyricsMsg::SelectCandidate(idx) => {
                if let Some(svc) = &self.session.lyrics.service {
                    svc.select_candidate(idx);
                }
            }
            LyricsMsg::RefreshSearch => {
                if let Some(svc) = &self.session.lyrics.service {
                    svc.refresh_search();
                }
            }
            LyricsMsg::SetManualFile(path) => {
                if let Some(svc) = &self.session.lyrics.service {
                    svc.set_manual_file(Some(path));
                }
            }
            LyricsMsg::ClearManualFile => {
                if let Some(svc) = &self.session.lyrics.service {
                    svc.set_manual_file(None);
                }
            }
            LyricsMsg::ClearCache => {
                let cfg = service_config(&self.settings.lyrics);
                self.session.lyrics.ensure_service(cfg).clear_cache();
            }
            LyricsMsg::Tick(generation) => {
                if generation == self.session.lyrics.tick_generation {
                    self.lyrics_update_display();
                }
            }
        }
    }

    pub(super) fn lyrics_update_display(&mut self) {
        self.session.lyrics.tick_generation = self.session.lyrics.tick_generation.wrapping_add(1);
        let tick_gen = self.session.lyrics.tick_generation;

        let snap = Arc::clone(&self.session.lyrics.snapshot);
        let cfg = &self.settings.lyrics;
        let reduced_motion = self.settings.playback.reduced_motion;
        let entrance = if reduced_motion {
            Entrance {
                kind: EntranceKind::None,
                ms: 0,
            }
        } else {
            let spec = &self.appearance.lyrics_skin.dialogue.reveal.entrance;
            Entrance {
                kind: spec.kind,
                ms: spec.ms,
            }
        };

        let now_mono = clock::now_ms();
        let now_wall = nanatype_lyrics::now_unix_ms();

        let mut next_wake_ms: Option<u64> = None;
        let mut active_line_text = String::new();

        enum RenderContent<'a> {
            Empty,
            Static {
                primary: String,
                speaker: String,
            },
            Line {
                line: &'a LyricLine,
                primary: String,
                secondary: Option<String>,
                speaker: String,
                lyric_pos_ms: u64,
                end_ms: u64,
            },
        }

        let mut hidden_by_state = false;
        let paused = snap.timeline.status == PlaybackState::Paused;
        let rate = snap.timeline.rate.clamp(0.25, 4.0);

        if !cfg.enabled || snap.track.is_none() || snap.timeline.status == PlaybackState::Stopped {
            self.session.lyrics.pause_since_ms = None;
            hidden_by_state = true;
        } else if paused {
            let paused_at = *self.session.lyrics.pause_since_ms.get_or_insert(now_mono);
            let hide_after_ms = u64::from(cfg.pause_hide_secs).saturating_mul(1000);
            let elapsed_pause = now_mono.saturating_sub(paused_at);
            if hide_after_ms == 0 || elapsed_pause >= hide_after_ms {
                hidden_by_state = true;
            } else {
                next_wake_ms = Some((hide_after_ms - elapsed_pause).clamp(50, 15_000));
            }
        }

        let mut active_index: Option<usize> = None;
        let mut is_interlude = false;
        let mut scene_current = String::new();
        let mut scene_secondary = String::new();
        let mut scene_next = String::new();

        let content = if hidden_by_state {
            RenderContent::Empty
        } else if let Some(track) = snap.track.as_ref() {
            let single_line = cfg.single_line.resolve(self.settings.skin.single_line);
            let speaker_label = if cfg.show_nameplate && !track.display_label().is_empty() {
                format!("♪ {}", track.display_label())
            } else {
                String::new()
            };

            match resolve_timeline(&snap, now_wall, cfg.interlude_gap_ms) {
                Some(TimelinePosition::Line {
                    index,
                    line,
                    next,
                    lyric_pos_ms,
                    end_ms,
                    next_transition_in_ms,
                    ..
                }) => {
                    active_index = Some(index);
                    if snap.timeline.status == PlaybackState::Playing
                        && let Some(wait_ms) = next_transition_in_ms
                    {
                        let wall_wait = ((wait_ms as f64 / rate).ceil() as u64).clamp(16, 15_000);
                        next_wake_ms =
                            Some(next_wake_ms.map_or(wall_wait, |prev| prev.min(wall_wait)));
                    }
                    let primary = line.text.trim();
                    if primary.is_empty() {
                        is_interlude = true;
                        match cfg.interlude {
                            LyricsInterludeBehavior::Hide => RenderContent::Empty,
                            LyricsInterludeBehavior::MusicNote => {
                                active_line_text = "♪ …".to_owned();
                                scene_current = active_line_text.clone();
                                RenderContent::Static {
                                    primary: "♪ …".to_owned(),
                                    speaker: speaker_label,
                                }
                            }
                        }
                    } else {
                        let scene_sec = secondary_text(cfg.secondary_line, false, line, next)
                            .map(str::to_owned);
                        scene_current = primary.to_owned();
                        scene_secondary = scene_sec.unwrap_or_default();
                        scene_next = next.map(|n| n.text.trim().to_owned()).unwrap_or_default();

                        let secondary = secondary_text(cfg.secondary_line, single_line, line, next)
                            .map(str::to_owned);
                        active_line_text = primary.to_owned();
                        RenderContent::Line {
                            line,
                            primary: primary.to_owned(),
                            secondary,
                            speaker: speaker_label,
                            lyric_pos_ms,
                            end_ms,
                        }
                    }
                }
                Some(
                    TimelinePosition::Intro { until_ms, .. }
                    | TimelinePosition::Interlude { until_ms, .. },
                ) => {
                    is_interlude = true;
                    if snap.timeline.status == PlaybackState::Playing {
                        let wall_wait = ((until_ms as f64 / rate).ceil() as u64).clamp(16, 15_000);
                        next_wake_ms =
                            Some(next_wake_ms.map_or(wall_wait, |prev| prev.min(wall_wait)));
                    }
                    match cfg.interlude {
                        LyricsInterludeBehavior::Hide => RenderContent::Empty,
                        LyricsInterludeBehavior::MusicNote => {
                            active_line_text = "♪ …".to_owned();
                            scene_current = active_line_text.clone();
                            RenderContent::Static {
                                primary: "♪ …".to_owned(),
                                speaker: speaker_label,
                            }
                        }
                    }
                }
                None => match cfg.no_lyrics {
                    LyricsNoLyricsBehavior::Hide => RenderContent::Empty,
                    LyricsNoLyricsBehavior::ShowTrack => {
                        let label = track.display_label();
                        if label.is_empty() {
                            RenderContent::Empty
                        } else {
                            let text = format!("♪ {label}");
                            active_line_text = text.clone();
                            RenderContent::Static {
                                primary: text,
                                speaker: String::new(),
                            }
                        }
                    }
                },
            }
        } else {
            RenderContent::Empty
        };

        // The now-playing card draws a progress bar that moves while a track plays.
        let custom_now_playing = self.settings.overlays.custom.iter().any(|cfg| {
            cfg.overlay.visible
                && (cfg.template == nanatype_theme::TEMPLATE_NOW_PLAYING
                    || cfg.template == "now_playing")
        });
        let lyrics_now_playing = !hidden_by_state
            && self.settings.overlays.lyrics.template.as_deref()
                == Some(nanatype_theme::TEMPLATE_NOW_PLAYING);
        if (lyrics_now_playing || custom_now_playing)
            && snap.timeline.status == PlaybackState::Playing
            && snap.track.is_some()
        {
            next_wake_ms = Some(next_wake_ms.map_or(500, |w| w.min(500)));
        }

        if let Some(wait_ms) = next_wake_ms {
            self.session.scheduler.post_after(
                Duration::from_millis(wait_ms),
                Msg::Lyrics(LyricsMsg::Tick(tick_gen)),
            );
        }

        // Update cover cache and scene state signals for universal template scenes.
        match snap.artwork.as_ref() {
            Some(art) => {
                if self.session.lyrics.cached_cover_hash.as_deref() != Some(art.hash.as_str()) {
                    self.session.lyrics.cached_cover_hash = Some(art.hash.clone());
                    self.session.lyrics.cached_cover_url = crate::media::global()
                        .and_then(|m| m.cover_bytes_url(&art.mime, &art.bytes));
                    self.session.lyrics.cached_cover_accent = art.accent;
                    self.session.lyrics.cached_cover_texture = art.texture.as_ref().map(|t| {
                        Arc::new(nanatype_theme::ShaderTexture {
                            size: t.size,
                            bytes: Arc::clone(&t.bytes),
                        })
                    });
                }
            }
            None => {
                self.session.lyrics.cached_cover_hash = None;
                self.session.lyrics.cached_cover_url = None;
                self.session.lyrics.cached_cover_accent = None;
                self.session.lyrics.cached_cover_texture = None;
            }
        }

        let cur_track_hash = snap.track_key.as_ref().map(|k| k.hash.as_str());
        if cur_track_hash != self.session.lyrics.last_track_hash.as_deref() {
            self.session.lyrics.last_track_hash = cur_track_hash.map(str::to_owned);
            self.session.lyrics.track_changed_ms = now_mono;
        }

        let has_track = !hidden_by_state && snap.track.is_some();
        let duration_ms = snap
            .timeline
            .duration_ms
            .or_else(|| snap.track.as_ref().and_then(|t| t.duration_ms))
            .unwrap_or(0);
        let position_ms = if has_track {
            snap.timeline.position_at(now_wall)
        } else {
            0
        };
        let progress = if duration_ms > 0 {
            (position_ms as f32 / duration_ms as f32).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let media_scene = Arc::new(
            if let Some(track) = snap.track.as_ref().filter(|_| has_track) {
                MediaSceneState {
                    has_track: true,
                    title: track.title.clone(),
                    artist: track.artist.clone(),
                    album: track.album.clone(),
                    app_name: snap.active_app_name.clone().unwrap_or_default(),
                    status: snap.timeline.status,
                    playing: snap.timeline.status == PlaybackState::Playing,
                    paused: snap.timeline.status == PlaybackState::Paused,
                    position_ms,
                    duration_ms,
                    progress,
                    has_cover: self.session.lyrics.cached_cover_url.is_some(),
                    cover_url: self.session.lyrics.cached_cover_url.clone(),
                    cover_hash: self.session.lyrics.cached_cover_hash.clone(),
                    cover_accent: self.session.lyrics.cached_cover_accent,
                    cover_texture: self.session.lyrics.cached_cover_texture.clone(),
                    track_changed_ms: self.session.lyrics.track_changed_ms,
                }
            } else {
                MediaSceneState::default()
            },
        );
        self.ui.media_scene.set_if_changed(Arc::clone(&media_scene));

        let lyrics_scene = Arc::new(if has_track {
            let cand = snap.active_candidate();
            let has_synced = cand.is_some_and(|c| c.has_synced);
            let has_lyrics = cand.is_some_and(|c| !c.lyrics.lines.is_empty());
            let lines_vec = if let Some(c) = cand {
                let total = c.lyrics.lines.len();
                let center = active_index.unwrap_or(0);
                let start = center.saturating_sub(2);
                let end = (center + 5).min(total);
                c.lyrics.lines[start..end]
                    .iter()
                    .enumerate()
                    .map(|(offset, l)| {
                        let idx = start + offset;
                        let next_l = c.lyrics.lines.get(idx + 1);
                        LyricLineItem {
                            text: l.text.trim().to_owned(),
                            secondary: secondary_text(cfg.secondary_line, false, l, next_l)
                                .unwrap_or_default()
                                .to_owned(),
                            active: active_index == Some(idx),
                            past: active_index.is_some_and(|a| idx < a),
                            index: idx,
                        }
                    })
                    .collect()
            } else {
                Vec::new()
            };
            LyricsSceneState {
                has_lyrics,
                has_synced,
                has_secondary: !scene_secondary.is_empty(),
                is_interlude,
                current: scene_current,
                secondary: scene_secondary,
                next: scene_next,
                lines: Arc::new(lines_vec),
            }
        } else {
            LyricsSceneState::default()
        });
        self.ui
            .lyrics_scene
            .set_if_changed(Arc::clone(&lyrics_scene));

        if self.integrations.plugins.has_running() {
            let media_sig = (
                media_scene
                    .has_track
                    .then(|| snap.track_key.as_ref().map(|k| k.hash.clone()))
                    .flatten(),
                media_scene.status,
                media_scene.has_cover,
            );
            if self.session.lyrics.last_broadcast_media.as_ref() != Some(&media_sig) {
                self.session.lyrics.last_broadcast_media = Some(media_sig);
                let status_str = match media_scene.status {
                    PlaybackState::Playing => "playing",
                    PlaybackState::Paused => "paused",
                    PlaybackState::Stopped => "stopped",
                };
                self.integrations.plugins.broadcast(
                    serde_json::json!({
                        "type": "media_update",
                        "has_track": media_scene.has_track,
                        "title": media_scene.title,
                        "artist": media_scene.artist,
                        "album": media_scene.album,
                        "app_name": media_scene.app_name,
                        "status": status_str,
                        "playing": media_scene.playing,
                        "duration_ms": media_scene.duration_ms,
                        "has_cover": media_scene.has_cover,
                    }),
                    self.ui,
                );
            }
            let lyric_sig = (
                lyrics_scene.current.clone(),
                lyrics_scene.secondary.clone(),
                lyrics_scene.is_interlude,
            );
            if self.session.lyrics.last_broadcast_lyric.as_ref() != Some(&lyric_sig) {
                self.session.lyrics.last_broadcast_lyric = Some(lyric_sig);
                self.integrations.plugins.broadcast(
                    serde_json::json!({
                        "type": "lyric_line",
                        "text": lyrics_scene.current,
                        "secondary": lyrics_scene.secondary,
                        "is_interlude": lyrics_scene.is_interlude,
                    }),
                    self.ui,
                );
            }
        } else {
            self.session.lyrics.last_broadcast_media = None;
            self.session.lyrics.last_broadcast_lyric = None;
        }

        let ui_state = Arc::new(build_ui_state(cfg.enabled, &snap, active_line_text));
        self.ui.media.lyrics.set_if_changed(ui_state);

        let base_text_color = self.appearance.lyrics_skin.dialogue.text.color;
        let (signature, next_view): (RenderedSignature, DisplayView) = match content {
            RenderContent::Empty => (
                RenderedSignature {
                    empty: true,
                    primary: String::new(),
                    secondary: None,
                    speaker: String::new(),
                    mode: cfg.reveal_mode,
                    reduced_motion,
                    paused,
                    user_offset_ms: snap.user_offset_ms,
                    word_synced: false,
                    origin_ms: None,
                },
                DisplayView::empty(entrance),
            ),
            RenderContent::Static { primary, speaker } => {
                let doc = Document::plain(&primary);
                let total_units = doc.units().len() as u32;
                let mut view = DisplayView::empty(entrance);
                view.doc = Arc::new(doc);
                view.speaker = Speaker {
                    name: speaker.clone(),
                    ..Speaker::default()
                };
                view.reveal = Reveal::full(total_units);
                view.entrance = entrance;
                view.empty = false;
                (
                    RenderedSignature {
                        empty: false,
                        primary,
                        secondary: None,
                        speaker,
                        mode: cfg.reveal_mode,
                        reduced_motion,
                        paused,
                        user_offset_ms: snap.user_offset_ms,
                        word_synced: false,
                        origin_ms: None,
                    },
                    view,
                )
            }
            RenderContent::Line {
                line,
                primary,
                secondary,
                speaker,
                lyric_pos_ms,
                end_ms,
            } => {
                let primary_doc = Document::plain(&primary);
                let primary_units = primary_doc.units().len();
                let mut paragraphs =
                    vec![Paragraph::new(vec![Inline::Text(TextRun::plain(&primary))])];
                if let Some(sec) = secondary.as_deref() {
                    let sec_color = Rgba8::rgba(
                        base_text_color.r,
                        base_text_color.g,
                        base_text_color.b,
                        ((f32::from(base_text_color.a) * 0.72).round() as u8).max(1),
                    );
                    let mut run = TextRun::plain(sec);
                    run.style = Style {
                        size: Some(Size::Em(0.78)),
                        color: Some(sec_color),
                        ..Style::default()
                    };
                    paragraphs.push(Paragraph::new(vec![Inline::Text(run)]));
                }
                let doc = Document::from_paragraphs(paragraphs);
                let total_units = doc.units().len();
                let total_u32 = total_units as u32;

                let elapsed_lyric = lyric_pos_ms.saturating_sub(line.start_ms);
                let elapsed_wall = ((elapsed_lyric as f64 / rate).round() as u64).min(600_000);

                let (reveal, word_synced, origin_ms) =
                    if reduced_motion || paused || total_units == 0 {
                        (Reveal::full(total_u32), false, None)
                    } else {
                        let timed = match cfg.reveal_mode {
                            LyricsRevealMode::Line => None,
                            LyricsRevealMode::Smart => {
                                build_word_offsets(line, primary_units, total_units, rate)
                            }
                            LyricsRevealMode::AdaptiveTypewriter => Some(build_typewriter_offsets(
                                line,
                                end_ms,
                                primary_units,
                                total_units,
                                rate,
                            )),
                        };
                        if let Some(offsets) = timed {
                            let origin = now_mono.saturating_sub(elapsed_wall).max(1);
                            (
                                segment_reveal(origin, offsets, total_u32),
                                true,
                                Some(origin),
                            )
                        } else {
                            let origin = now_mono.max(1);
                            (
                                segment_reveal(origin, vec![0u32; total_units], total_u32),
                                false,
                                None,
                            )
                        }
                    };

                let mut view = DisplayView::empty(entrance);
                view.doc = Arc::new(doc);
                view.speaker = Speaker {
                    name: speaker.clone(),
                    ..Speaker::default()
                };
                view.reveal = reveal;
                view.entrance = entrance;
                view.empty = false;

                (
                    RenderedSignature {
                        empty: false,
                        primary,
                        secondary,
                        speaker,
                        mode: cfg.reveal_mode,
                        reduced_motion,
                        paused,
                        user_offset_ms: snap.user_offset_ms,
                        word_synced,
                        origin_ms,
                    },
                    view,
                )
            }
        };

        let same_visual = self
            .session
            .lyrics
            .last_rendered
            .as_ref()
            .is_some_and(|prev| {
                prev.empty == signature.empty
                    && prev.primary == signature.primary
                    && prev.secondary == signature.secondary
                    && prev.speaker == signature.speaker
                    && prev.mode == signature.mode
                    && prev.reduced_motion == signature.reduced_motion
                    && prev.paused == signature.paused
                    && prev.user_offset_ms == signature.user_offset_ms
                    && prev.word_synced == signature.word_synced
                    && match (prev.origin_ms, signature.origin_ms) {
                        (Some(a), Some(b)) => a.abs_diff(b) <= SEEK_REDRAW_TOLERANCE_MS,
                        (None, None) => true,
                        _ => false,
                    }
            });

        if !same_visual {
            self.session.lyrics.last_rendered = Some(signature);
            self.session.lyrics.revision = self.session.lyrics.revision.wrapping_add(1);
            let mut final_view = next_view;
            final_view.revision = self.session.lyrics.revision;
            self.ui.lyrics_display.set(Arc::new(final_view));
        }
    }
}
