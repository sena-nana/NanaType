//! Per-track dialogue presence state machine and frame-demand scheduling.
//!
//! Replaces the process-global `Tracks` mutex array and `Box::leak` test TLS
//! with an owned [`DisplayTrackState`] handle on each [`Stage`] / [`PeerLane`],
//! keeping reactive view getters (`drawn`, `drawn_untracked`) 100% pure.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use nana_ui::runtime::view::{Signal, signal};
use nanatype_core::{DisplayExit, DisplayView};
use nanatype_model::{EntranceKind, LineId};

use super::super::scene::display_track::Source;
use super::super::{ChromeStage, DisplayStage, PreviewStage, SceneFrameDemand, Stage};

/// The box fades in and rises into place when a line appears on an empty
/// box, and fades out when it clears. No overshoot: a box that bounces
/// reads as jitter on stream.
const ENTER_MS: u64 = 180;
const EXIT_MS: u64 = 160;
const ENTER_RISE: f32 = 8.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum DisplayPresence {
    #[default]
    Hidden,
    Entering {
        at_ms: u64,
    },
    Shown,
    Leaving {
        at_ms: u64,
    },
}

#[derive(Clone, Debug, PartialEq)]
struct TrackSnapshot {
    shown: Arc<DisplayView>,
    empty: bool,
    presence: DisplayPresence,
    observed: bool,
    moving_until: u64,
}

impl TrackSnapshot {
    fn new(initial: Arc<DisplayView>) -> Self {
        let empty = initial.empty;
        Self {
            shown: initial,
            empty,
            presence: DisplayPresence::Hidden,
            observed: false,
            moving_until: 0,
        }
    }

    fn see(&mut self, view: Arc<DisplayView>, now: u64) {
        let first = !std::mem::replace(&mut self.observed, true);
        if !view.empty {
            if !first && (self.empty || matches!(self.presence, DisplayPresence::Leaving { .. })) {
                self.presence = DisplayPresence::Entering { at_ms: now };
                self.moving_until = now.saturating_add(ENTER_MS);
            } else if first || matches!(self.presence, DisplayPresence::Hidden) {
                self.presence = DisplayPresence::Shown;
            }
            self.empty = false;
            self.shown = view;
            return;
        }
        if !self.empty {
            if !matches!(self.presence, DisplayPresence::Leaving { .. }) {
                self.presence = DisplayPresence::Leaving { at_ms: now };
                self.moving_until = now.saturating_add(EXIT_MS);
            }
            // Keep `self.shown` so text, name and portrait fade out together.
        } else {
            self.presence = DisplayPresence::Hidden;
            self.shown = view;
        }
    }

    fn presence(&self, now: u64, reduced: bool) -> (f32, f32) {
        match self.presence {
            DisplayPresence::Hidden => (1.0, 0.0),
            DisplayPresence::Shown => (1.0, 0.0),
            DisplayPresence::Leaving { at_ms } => {
                let t = (now.saturating_sub(at_ms) as f32 / EXIT_MS as f32).clamp(0.0, 1.0);
                (1.0 - t * t * t, 0.0)
            }
            DisplayPresence::Entering { at_ms } => {
                let t = (now.saturating_sub(at_ms) as f32 / ENTER_MS as f32).clamp(0.0, 1.0);
                let e = 1.0 - (1.0 - t).powi(3);
                (e, if reduced { 0.0 } else { ENTER_RISE * (1.0 - e) })
            }
        }
    }
}

/// Owned reactive presence/exit state for one dialogue track (local or peer).
#[derive(Clone, Copy)]
pub struct DisplayTrackState {
    state: Signal<TrackSnapshot>,
}

impl DisplayTrackState {
    pub fn new(initial: Arc<DisplayView>) -> Self {
        Self {
            state: signal(TrackSnapshot::new(initial)),
        }
    }

    /// Seed state for a fresh `dialogue_box` mount: a box mounted with a line
    /// already present starts opaque at once.
    pub(crate) fn reset(&self, initial: Arc<DisplayView>) {
        let empty = initial.empty;
        self.state.set(TrackSnapshot {
            shown: initial,
            empty,
            presence: if empty {
                DisplayPresence::Hidden
            } else {
                DisplayPresence::Shown
            },
            observed: true,
            moving_until: 0,
        });
    }

    /// Advance the presence state machine for a new `view` at `now`.
    pub fn see(&self, view: Arc<DisplayView>, now: u64) {
        self.state.update(|s| s.see(view, now));
    }

    /// Pure tracked read of the view currently drawn (keeping the leaving view
    /// until its exit completes).
    pub fn drawn(&self) -> Arc<DisplayView> {
        self.state.with(|s| s.shown.clone())
    }

    /// Pure untracked read of the view currently drawn.
    pub fn drawn_untracked(&self) -> Arc<DisplayView> {
        self.state.with_untracked(|s| s.shown.clone())
    }

    /// Pure tracked read of the box's presence opacity and entrance rise.
    pub fn presence(&self, now: u64, reduced: bool) -> (f32, f32) {
        self.state.with(|s| s.presence(now, reduced))
    }

    /// `data-presence` at `now`, tracked.
    pub(crate) fn presence_state(&self, now: u64) -> &'static str {
        match self.state.with(|s| s.presence) {
            DisplayPresence::Hidden => "hidden",
            DisplayPresence::Entering { at_ms } if now < at_ms.saturating_add(ENTER_MS) => {
                "entering"
            }
            DisplayPresence::Entering { .. } | DisplayPresence::Shown => "shown",
            DisplayPresence::Leaving { at_ms } if now < at_ms.saturating_add(EXIT_MS) => "leaving",
            DisplayPresence::Leaving { .. } => "hidden",
        }
    }

    /// Pure untracked read of the box's transition deadline (`moving_until`).
    pub fn moving_until(&self) -> u64 {
        self.state.with_untracked(|s| s.moving_until)
    }

    fn needs_sync(&self, view: &DisplayView) -> bool {
        self.state
            .with_untracked(|s| s.observed && s.empty != view.empty)
    }
}

/// The typewriter's view as drawn, pure tracked read.
pub(crate) fn drawn(display: DisplayStage) -> Arc<DisplayView> {
    display.track.drawn()
}

pub(crate) fn drawn_for_stage(
    display: DisplayStage,
    preview: PreviewStage,
    source: Source,
) -> Arc<DisplayView> {
    match source {
        Source::Preview => preview.display.get(),
        Source::Display => display.track.drawn(),
    }
}

pub(crate) fn drawn_for(ui: Stage, source: Source) -> Arc<DisplayView> {
    drawn_for_stage(ui.display, ui.preview, source)
}

pub(crate) fn drawn_untracked_for(ui: Stage, source: Source) -> Arc<DisplayView> {
    match source {
        Source::Preview => ui.preview.display.get_untracked(),
        Source::Display => ui.display.track.drawn_untracked(),
    }
}

/// When the last glyph of `view` has finished entering, if any is still to.
fn reveal_settles_at(view: &DisplayView, chrome: ChromeStage) -> Option<u64> {
    let entrance = if chrome.reduced_motion.get() {
        0
    } else {
        let setting = chrome.settings.with(|s| s.playback.entrance);
        super::resolve_entrance(&view.doc, setting, view.entrance)
            .0
            .ms
    };
    view.reveal.settles_at(u64::from(entrance))
}

/// `data-phase` of the drawn line at `now`, tracked.
pub(crate) fn line_phase(display: DisplayStage, chrome: ChromeStage, now: u64) -> &'static str {
    let view = drawn(display);
    let exiting = view.exit.is_some_and(|exit| match exit {
        DisplayExit::Fade { at_ms, .. } | DisplayExit::Presentation { at_ms, .. } => now >= at_ms,
    });
    if exiting || display.track.presence_state(now) == "leaving" {
        "exiting"
    } else if reveal_settles_at(&view, chrome).is_some_and(|end| now < end) {
        "typing"
    } else {
        "settled"
    }
}

/// Whether a skin that styles `data-phase` still waits for the line to
/// settle. Glyphs that appear without an intro need no frames of their own.
fn phase_pending(display: DisplayStage, chrome: ChromeStage, view: &DisplayView, now: u64) -> bool {
    let pending = nana_ui::runtime::view::untrack(|| reveal_settles_at(view, chrome))
        .is_some_and(|end| now <= end.saturating_add(50));
    pending
        && display.skin.with_untracked(|skin| {
            skin.part_registry
                .contract_id_by_tag("nana-dialogue")
                .is_some_and(|contract| {
                    skin.compiled_style()
                        .selected_states(contract)
                        .contains("phase")
                })
        })
}

/// The display box's opacity and entrance rise at `now`: hidden while empty,
/// then its entrance, exit and `[fade]`.
pub(crate) fn box_presence(
    display: DisplayStage,
    view: &DisplayView,
    now: u64,
    reduced: bool,
) -> (f32, f32) {
    let fade = view
        .exit
        .and_then(|e| e.fade())
        .map(|(at, ms)| 1.0 - (now.saturating_sub(at) as f32 / ms.max(1) as f32).clamp(0.0, 1.0))
        .unwrap_or(1.0);
    let (shown, rise) = display.track.presence(now, reduced);
    (if view.empty { 0.0 } else { fade * shown }, rise)
}

/// One id per preview pass, so shader line-age restarts with the sample.
pub(crate) fn fresh_preview_line() -> LineId {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    LineId(NEXT.fetch_add(1, Ordering::Relaxed))
}

/// Whether the display still needs frames for a glyph reveal's compositor
/// transition. Pacing itself is owned by Core, whose last reveal wake is when
/// the final glyph *starts* to enter; this keeps frames until it has entered.
/// Scramble requests its own frames (`text_effects::scramble::animating`).
pub fn display_compositor_needs_tick(ui: Stage, now: u64) -> bool {
    display_compositor_needs_tick_stage(
        ui.display,
        ui.chrome,
        super::super::materials::enabled(ui),
        now,
    )
}

fn display_compositor_needs_tick_stage(
    display: DisplayStage,
    chrome: ChromeStage,
    materials_enabled: bool,
    now: u64,
) -> bool {
    let view = display.display.get_untracked();
    if view.empty
        || chrome.reduced_motion.get_untracked()
        || view.entrance.kind == EntranceKind::None
        || view.entrance.ms == 0
    {
        return false;
    }
    let has_scramble = display
        .skin
        .with_untracked(|skin| skin.dialogue.reveal.scramble.is_some());
    let scramble_disabled = has_scramble && !materials_enabled;
    if scramble_disabled {
        return false;
    }
    view.reveal
        .settles_at(u64::from(view.entrance.ms))
        .is_some_and(|end| now < end)
}

/// Whether the display needs frames for the box itself (fade, shake, the
/// continue mark). Text reveal and effects request their own frames.
pub fn display_animating(ui: Stage, now: u64) -> bool {
    display_animating_stage(ui.display, ui.chrome, now)
}

fn display_animating_stage(display: DisplayStage, chrome: ChromeStage, now: u64) -> bool {
    let moving_until = display.track.moving_until();
    if moving_until > 0 && now <= moving_until.saturating_add(50) {
        return true;
    }
    let view = display.display.get_untracked();
    if display.track.needs_sync(&view) {
        return true;
    }
    if view.empty {
        return false;
    }
    if let Some((at_ms, ms)) = view.exit.and_then(|e| e.presentation())
        && now < at_ms + u64::from(ms)
    {
        return true;
    }
    if let Some((at, ms)) = view.exit.and_then(|e| e.fade())
        && now <= at + u64::from(ms) + 50
    {
        return true;
    }
    if let Some(sh) = view.shake
        && now <= sh.at_ms + u64::from(sh.ms) + 50
    {
        return true;
    }
    if phase_pending(display, chrome, &view, now) {
        return true;
    }
    let moves = display.skin.with_untracked(|s| {
        let c = &s.dialogue.continue_;
        c.image.is_some() && c.frames > 1
    });
    view.continue_indicator && moves && !chrome.reduced_motion.get_untracked()
}

/// Complete frame demand for a dialogue track (`ui` or `ui.lane(seat)`),
/// unifying box transitions, glyph reveal compositor ticks, shaders, sweep,
/// text light, and text scramble for the host.
pub fn frame_demand(ui: Stage, now: u64) -> SceneFrameDemand {
    let tick_clock = display_animating(ui, now) || display_compositor_needs_tick(ui, now);
    let shaders = super::super::shader_effects::wake(ui);
    let render_only = shaders == super::super::shader_effects::Wake::Continuous
        || super::super::effects::sweep::animating(ui)
        || super::super::text_effects::light::animating(ui, now)
        || super::super::text_effects::scramble::animating(ui, now);
    let next_at = match shaders {
        super::super::shader_effects::Wake::At(at) => Some(at),
        _ => None,
    };
    SceneFrameDemand {
        tick_clock,
        render_only,
        next_at,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nanatype_model::Entrance;

    #[test]
    fn a_populated_initial_mount_is_opaque_even_at_clock_zero() {
        let mut stage = TrackSnapshot::new(Arc::new(DisplayView::empty(Entrance {
            kind: EntranceKind::None,
            ms: 0,
        })));
        let mut view = DisplayView::empty(Entrance {
            kind: EntranceKind::None,
            ms: 0,
        });
        view.empty = false;
        stage.see(Arc::new(view), 0);
        assert_eq!(stage.presence(0, false), (1.0, 0.0));
        assert_eq!(stage.presence(48, false), (1.0, 0.0));
    }
}
