//! Pure lyric timeline tracking and line/interlude position resolution.

use crate::media::RawSession;
use crate::model::{LyricLine, LyricsSnapshot, PlaybackState};

use nanatype_model::Document;

pub const SEEK_TOLERANCE_MS: u64 = 450;
pub const HEARTBEAT_WINDOW_MS: u64 = 15_000;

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
    /// Clamped playback rate in `[0.25, 4.0]`.
    pub fn effective_rate(&self) -> f64 {
        self.rate.clamp(0.25, 4.0)
    }

    /// Convert a lyric-time wait delta into a bounded wall-clock wait in milliseconds.
    pub fn scale_wait_ms(&self, lyric_wait_ms: u64, min_ms: u64, max_ms: u64) -> u64 {
        ((lyric_wait_ms as f64 / self.effective_rate()).ceil() as u64).clamp(min_ms, max_ms)
    }

    /// Compute a reveal `origin_ms` in host clock space from elapsed lyric milliseconds.
    pub fn origin_wall_ms(&self, now_ms: u64, lyric_elapsed_ms: u64) -> u64 {
        let elapsed_wall =
            ((lyric_elapsed_ms as f64 / self.effective_rate()).round() as u64).min(600_000);
        now_ms.saturating_sub(elapsed_wall).max(1)
    }

    /// Extrapolated track playback position in milliseconds at `now_wall_ms`.
    pub fn position_at(&self, now_wall_ms: u64) -> u64 {
        let base = if self.status == PlaybackState::Playing && self.rate > 0.0 {
            let elapsed_ms = now_wall_ms.saturating_sub(self.anchor_wall_ms) as f64;
            let advance = (elapsed_ms * self.effective_rate()).round() as u64;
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

/// Compute per-unit word-sync reveal offsets scaled by playback `rate`, or `None` when word sync is unavailable.
pub fn word_reveal_offsets(
    line: &LyricLine,
    primary_units: usize,
    total_units: usize,
    rate: f64,
) -> Option<Vec<u32>> {
    if line.words.is_empty() || primary_units == 0 {
        return None;
    }
    let rate = rate.clamp(0.25, 4.0);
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

/// Compute adaptive typewriter reveal offsets spanning up to 80% of the line duration scaled by `rate`.
pub fn typewriter_reveal_offsets(
    line: &LyricLine,
    end_ms: u64,
    primary_units: usize,
    total_units: usize,
    rate: f64,
) -> Vec<u32> {
    let rate = rate.clamp(0.25, 4.0);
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct RawTimelineSample {
    position_ms: u64,
    updated_wall_ms: Option<u64>,
}

/// Pure OS-media timeline state machine that filters broken SMTC/player heartbeats
/// and updates the anchor only on track changes, seeks, state transitions, or rate shifts.
#[derive(Debug, Clone, Default)]
pub(crate) struct TimelineTracker {
    last_raw: Option<RawTimelineSample>,
    stale_same_pos_updates: u8,
    last_same_pos_update_wall: Option<u64>,
}

impl TimelineTracker {
    pub(crate) fn last_raw_position_ms(&self) -> Option<u64> {
        self.last_raw.map(|r| r.position_ms)
    }

    pub(crate) fn reset(&mut self) {
        self.last_raw = None;
        self.stale_same_pos_updates = 0;
        self.last_same_pos_update_wall = None;
    }

    pub(crate) fn update(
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

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::model::{LyricCandidate, LyricSource, ParsedLyrics};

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

        assert!(matches!(
            resolve_timeline(&snap, 101_000, 5_000),
            Some(TimelinePosition::Intro {
                until_ms: 3_000,
                ..
            })
        ));

        assert!(matches!(
            resolve_timeline(&snap, 105_000, 5_000),
            Some(TimelinePosition::Line {
                index: 0,
                end_ms: 7_000,
                next_transition_in_ms: Some(1_000),
                ..
            })
        ));

        assert!(matches!(
            resolve_timeline(&snap, 108_000, 5_000),
            Some(TimelinePosition::Interlude {
                until_ms: 6_000,
                ..
            })
        ));

        snap.user_offset_ms = 6_000;
        assert!(matches!(
            resolve_timeline(&snap, 108_000, 5_000),
            Some(TimelinePosition::Line { index: 1, .. })
        ));
    }

    #[test]
    fn rate_clamping_wait_scaling_and_reveal_offsets() {
        let anchor = TimelineAnchor {
            status: PlaybackState::Playing,
            anchor_position_ms: 1_000,
            anchor_wall_ms: 10_000,
            rate: 10.0,
            duration_ms: Some(20_000),
        };
        assert_eq!(anchor.effective_rate(), 4.0);
        assert_eq!(anchor.scale_wait_ms(800, 16, 15_000), 200);
        assert_eq!(anchor.origin_wall_ms(50_000, 800), 49_800);

        let line = LyricLine {
            start_ms: 1_000,
            duration_ms: Some(2_000),
            text: "ab".into(),
            words: vec![crate::model::LyricWord {
                start_ms: 1_000,
                duration_ms: 1_000,
                text: "ab".into(),
            }],
            translation: None,
            romaji: None,
        };
        assert_eq!(
            word_reveal_offsets(&line, 2, 4, 2.0),
            Some(vec![0, 250, 0, 0])
        );
        assert_eq!(
            typewriter_reveal_offsets(&line, 3_000, 2, 3, 2.0),
            vec![0, 800, 0]
        );
    }
}
