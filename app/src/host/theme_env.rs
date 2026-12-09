//! Per-window theme scoping, locale/reduced-motion propagation, animation clock
//! waking, and toast stack management.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use nana_ui::CompiledTheme;
use nana_ui::runtime::{
    AnimatableProperty, AnimationId, AnimationSpec, Entity, MutationQueue, RuntimeDocument,
    StableNodeId, Toast, ToastStack,
};
use nana_ui_platform::WindowId;

use crate::app::App;
use crate::msg::{HostMsg, Msg};
use crate::ui::feedback::ToastRequest;
use crate::windows::WindowKind;

/// Minimum clock lag before rebasing a newly-started compositor track so stale
/// input clocks or slow Frame-0 layout/upload don't eat into popup motion.
const STALE_ANIMATION_REBASE_THRESHOLD: Duration = Duration::from_millis(8);

#[derive(Default)]
pub(super) struct ThemeEnv {
    toasts: HashMap<WindowId, Entity<ToastStack>>,
    /// Language and reduced motion each document was last given;
    /// re-sent only when they change (or to a new window), not per message.
    doc_env: HashMap<WindowId, (crate::i18n::Locale, bool)>,
    /// The app theme each output window last held back from: an output
    /// window keeps the plain theme whatever the app's own windows wear.
    output_held: HashMap<WindowId, Arc<CompiledTheme>>,
    /// The scene host's animation clock, to bring documents up to now.
    animation_clock: Option<nana_ui::RuntimeAnimationClock>,
    /// Compositor track IDs present before a window frame flushes reactive
    /// bindings, used to identify tracks created on Frame 0.
    pre_flush_compositor_tracks: HashMap<WindowId, HashSet<AnimationId>>,
}

impl ThemeEnv {
    pub fn register_toasts(&mut self, id: WindowId, stack: Entity<ToastStack>) {
        self.toasts.insert(id, stack);
    }

    pub fn remove_window(&mut self, id: WindowId) {
        self.doc_env.remove(&id);
        self.output_held.remove(&id);
        self.toasts.remove(&id);
        self.pre_flush_compositor_tracks.remove(&id);
    }

    pub fn invalidate_doc_env(&mut self, id: WindowId) {
        self.doc_env.remove(&id);
    }

    pub fn clear_doc_env(&mut self) {
        self.doc_env.clear();
    }

    pub fn init_window_theme(
        &mut self,
        id: WindowId,
        kind: WindowKind,
        doc: &mut RuntimeDocument,
        app: &App,
    ) {
        let cx = doc.context_mut();
        cx.set_reduced_motion(app.settings.playback.reduced_motion);
        let _ = cx.set_theme_tokens(if kind.canvas().is_some() {
            self.output_held.insert(id, app.appearance.theme.clone());
            app.appearance.output_theme.clone()
        } else {
            app.appearance.theme.clone()
        });
    }

    /// Initialize theme tokens for a dynamic output/overlay window (`overlays.custom`).
    pub fn init_output_window_theme(&mut self, id: WindowId, doc: &mut RuntimeDocument, app: &App) {
        let cx = doc.context_mut();
        cx.set_reduced_motion(app.settings.playback.reduced_motion);
        self.output_held.insert(id, app.appearance.theme.clone());
        let _ = cx.set_theme_tokens(app.appearance.output_theme.clone());
    }

    /// A new app theme reaches every window's document (the scene host
    /// installs it); an output window takes the plain one back before it
    /// paints, so high contrast and the UI scale never reach the broadcast.
    pub fn hold_output_theme(
        &mut self,
        id: WindowId,
        docs: &mut HashMap<WindowId, RuntimeDocument>,
        app: &App,
    ) {
        if !WindowKind::from_id(id).is_none_or(|k| k.canvas().is_some()) {
            return;
        }
        let theme = &app.appearance.theme;
        if self
            .output_held
            .get(&id)
            .is_some_and(|held| Arc::ptr_eq(held, theme))
        {
            return;
        }
        if let Some(doc) = docs.get_mut(&id) {
            let _ = doc
                .context_mut()
                .set_theme_tokens(app.appearance.output_theme.clone());
            self.output_held.insert(id, theme.clone());
        }
    }

    pub fn sync_doc_env(&mut self, docs: &mut HashMap<WindowId, RuntimeDocument>, app: &App) {
        let locale = app.ui.locale.get_untracked();
        // Reduced motion is controlled solely by the app's own setting,
        // never by the OS preference.
        let reduced = app.settings.playback.reduced_motion;
        self.doc_env.retain(|id, _| docs.contains_key(id));
        for (id, doc) in docs {
            if self.doc_env.get(id) == Some(&(locale, reduced)) {
                continue;
            }
            self.doc_env.insert(*id, (locale, reduced));
            apply_doc_env(doc.context_mut(), locale, reduced);
        }
    }

    pub fn sync_animation_clock(&mut self, epoch: Instant) {
        self.animation_clock = Some(nana_ui::RuntimeAnimationClock::new(epoch));
    }

    pub fn wake_animation_clock(&self, doc: &mut RuntimeDocument) {
        if let Some(clock) = self.animation_clock {
            clock.wake(doc.context_mut(), Instant::now());
        }
    }

    /// Bring `doc`'s animation clock to host `now` right after an input event
    /// so exit animations started during input routing aren't stamped at a
    /// stale timestamp, rebasing tracks that just started at `prev_now`.
    pub fn sync_input_animation_clock(&self, doc: &mut RuntimeDocument) {
        if let Some(clock) = self.animation_clock {
            let now = clock.runtime_time(Instant::now());
            let _ = sync_input_animation_clock_at(doc, now);
        }
    }

    /// Record active compositor track IDs before a frame flushes reactive state.
    pub fn capture_pre_flush_tracks(&mut self, id: WindowId, doc: &RuntimeDocument) {
        let ids = active_compositor_tracks(doc)
            .into_iter()
            .map(|spec| spec.id)
            .collect();
        self.pre_flush_compositor_tracks.insert(id, ids);
    }

    /// Rebase newly-created Frame-0 compositor tracks if layout/upload spent
    /// longer than [`STALE_ANIMATION_REBASE_THRESHOLD`] after Frame 0 started.
    pub fn rebase_frame_zero_animations(&mut self, id: WindowId, doc: &mut RuntimeDocument) {
        let previous = self
            .pre_flush_compositor_tracks
            .remove(&id)
            .unwrap_or_default();
        if let Some(clock) = self.animation_clock {
            let now = clock.runtime_time(Instant::now());
            let _ = rebase_frame_zero_animations_at(doc, &previous, now);
        }
    }

    /// Push the app's new toasts into the settings window (when open) and
    /// the input window (while it is visible).
    pub fn show_toasts(
        &self,
        docs: &mut HashMap<WindowId, RuntimeDocument>,
        pending: &mut Vec<ToastRequest>,
        input_visible: bool,
    ) {
        let requests = std::mem::take(pending);
        if requests.is_empty() {
            return;
        }
        for request in requests {
            let mut shown = false;
            for kind in [WindowKind::Settings, WindowKind::Input] {
                let wanted = match kind {
                    WindowKind::Input => input_visible,
                    _ => request.settings,
                };
                let id = kind.id();
                let (true, Some(stack), Some(doc)) =
                    (wanted, self.toasts.get(&id).copied(), docs.get_mut(&id))
                else {
                    continue;
                };
                shown |= request.push(doc, stack, move |toast| {
                    Msg::Host(HostMsg::ToastDismissed(kind, toast))
                });
            }
            request.retry_unless(shown, pending);
        }
    }

    pub fn dismiss_toast(
        &self,
        docs: &mut HashMap<WindowId, RuntimeDocument>,
        kind: WindowKind,
        toast: Entity<Toast>,
    ) {
        let id = kind.id();
        if let (Some(stack), Some(doc)) = (self.toasts.get(&id).copied(), docs.get_mut(&id)) {
            let _ = doc.context_mut().remove_toast(stack, toast);
        }
    }
}

fn apply_doc_env(
    cx: &mut nana_ui::runtime::AppContext,
    locale: crate::i18n::Locale,
    reduced: bool,
) {
    crate::apply_locale(cx, locale);
    cx.set_reduced_motion(reduced);
    // The app paints its own high contrast (`AppearanceState::theme`), honouring
    // the setting over the system's; NanaUI's overlay would replace
    // it in every window, the broadcast ones too.
    cx.set_high_contrast(false);
}

fn active_compositor_tracks(doc: &RuntimeDocument) -> Vec<AnimationSpec> {
    let world = doc.context().world();
    let targets: HashSet<StableNodeId> = world
        .presentation_store()
        .overlays()
        .filter_map(|overlay| StableNodeId::new(overlay.track.target.get()))
        .collect();
    let mut tracks = Vec::new();
    for node in targets {
        for spec in world.animation_tracks(node) {
            if matches!(
                spec.property,
                AnimatableProperty::Opacity | AnimatableProperty::Transform
            ) && spec.timing.duration > Duration::ZERO
            {
                tracks.push(spec);
            }
        }
    }
    tracks
}

fn rebase_tracks_matching(
    doc: &mut RuntimeDocument,
    now: Duration,
    include: impl Fn(&AnimationSpec) -> bool,
) -> usize {
    let mut queue = MutationQueue::new();
    let mut rebased = 0;
    for mut spec in active_compositor_tracks(doc) {
        if include(&spec)
            && now.saturating_sub(spec.timing.start) > STALE_ANIMATION_REBASE_THRESHOLD
        {
            spec.timing.start = now;
            queue.replace_animation(spec);
            rebased += 1;
        }
    }
    if rebased > 0 {
        let _ = doc.context_mut().commit_mutations(queue);
        doc.sync_presentation_clock(now);
    }
    rebased
}

fn sync_input_animation_clock_at(doc: &mut RuntimeDocument, now: Duration) -> usize {
    let prev_now = doc.context().world().animation_now();
    let rebased = if now.saturating_sub(prev_now) > STALE_ANIMATION_REBASE_THRESHOLD {
        rebase_tracks_matching(doc, now, |spec| spec.timing.start == prev_now)
    } else {
        0
    };
    doc.sync_presentation_clock(now);
    rebased
}

fn rebase_frame_zero_animations_at(
    doc: &mut RuntimeDocument,
    previous: &HashSet<AnimationId>,
    now: Duration,
) -> usize {
    rebase_tracks_matching(doc, now, |spec| !previous.contains(&spec.id))
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::time::Duration;

    use super::{apply_doc_env, rebase_frame_zero_animations_at, sync_input_animation_clock_at};
    use crate::i18n::Locale;
    use nana_ui::runtime::{
        AnimatableProperty, AnimationId, AnimationSpec, DocumentId, Easing, MotionTo, MotionValue,
        MutationQueue, RuntimeDocument, Stack,
    };
    use nana_ui_core::PaintTransform;

    #[test]
    fn doc_env_ignores_system_reduced_motion() {
        let mut doc = RuntimeDocument::new(DocumentId::new(1).unwrap());
        doc.context_mut().set_system_reduced_motion(true);
        assert!(doc.context().reduced_motion());

        apply_doc_env(doc.context_mut(), Locale::EnUs, false);
        assert!(!doc.context().reduced_motion());

        // Subsequent OS reduced-motion updates do not override the app setting.
        doc.context_mut().set_system_reduced_motion(true);
        assert!(!doc.context().reduced_motion());

        apply_doc_env(doc.context_mut(), Locale::EnUs, true);
        assert!(doc.context().reduced_motion());
    }

    #[test]
    fn sync_input_animation_clock_rebases_stale_tracks_and_keeps_in_flight_tracks() {
        let document = DocumentId::new(1).unwrap();
        let mut doc = RuntimeDocument::new(document);
        let node = doc
            .context_mut()
            .create_component(document, Stack::column(0.0))
            .unwrap()
            .stable_id();
        let prev_now = Duration::from_millis(100);
        doc.sync_presentation_clock(prev_now);

        let stale_id = AnimationId::new(1).unwrap();
        let in_flight_id = AnimationId::new(2).unwrap();
        let zero_dur_id = AnimationId::new(3).unwrap();
        let mut queue = MutationQueue::new();
        queue.start_animation(
            AnimationSpec::new(
                stale_id,
                node,
                prev_now,
                Duration::from_millis(160),
                Duration::from_millis(16),
                Easing::Linear,
            )
            .with_property(AnimatableProperty::Opacity)
            .with_range(
                MotionValue::Scalar(1.0),
                MotionTo::Value(MotionValue::Scalar(0.0)),
            ),
        );
        queue.start_animation(
            AnimationSpec::new(
                in_flight_id,
                node,
                Duration::from_millis(50),
                Duration::from_millis(160),
                Duration::from_millis(16),
                Easing::Linear,
            )
            .with_property(AnimatableProperty::Transform)
            .with_range(
                MotionValue::Transform(PaintTransform {
                    a: 1.0,
                    b: 0.0,
                    c: 0.0,
                    d: 1.0,
                    e: 0.0,
                    f: 6.0,
                }),
                MotionTo::Value(MotionValue::Transform(PaintTransform {
                    a: 1.0,
                    b: 0.0,
                    c: 0.0,
                    d: 1.0,
                    e: 0.0,
                    f: 0.0,
                })),
            ),
        );
        queue.start_animation(
            AnimationSpec::new(
                zero_dur_id,
                node,
                prev_now,
                Duration::ZERO,
                Duration::from_millis(16),
                Easing::Linear,
            )
            .with_property(AnimatableProperty::Opacity)
            .with_range(
                MotionValue::Scalar(0.0),
                MotionTo::Value(MotionValue::Scalar(1.0)),
            ),
        );
        doc.context_mut().commit_mutations(queue).unwrap();

        let now = Duration::from_millis(500);
        let rebased = sync_input_animation_clock_at(&mut doc, now);
        assert_eq!(rebased, 1);

        let tracks = doc.context().world().animation_tracks(node);
        let start_of = |id| {
            tracks
                .iter()
                .find(|t| t.id == id)
                .map(|t| t.timing.start)
                .expect("track present")
        };
        assert_eq!(start_of(stale_id), now);
        assert_eq!(start_of(in_flight_id), Duration::from_millis(50));
        assert_eq!(start_of(zero_dur_id), prev_now);
        assert_eq!(doc.context().world().animation_now(), now);
    }

    #[test]
    fn frame_zero_rebase_shifts_only_new_tracks_past_threshold() {
        let document = DocumentId::new(1).unwrap();
        let mut doc = RuntimeDocument::new(document);
        let node = doc
            .context_mut()
            .create_component(document, Stack::column(0.0))
            .unwrap()
            .stable_id();
        let start = Duration::from_millis(100);
        doc.sync_presentation_clock(start);

        let existing_id = AnimationId::new(10).unwrap();
        let new_id = AnimationId::new(11).unwrap();
        let mut queue = MutationQueue::new();
        queue.start_animation(
            AnimationSpec::new(
                existing_id,
                node,
                start,
                Duration::from_millis(160),
                Duration::from_millis(16),
                Easing::Linear,
            )
            .with_property(AnimatableProperty::Opacity)
            .with_range(
                MotionValue::Scalar(0.0),
                MotionTo::Value(MotionValue::Scalar(1.0)),
            ),
        );
        queue.start_animation(
            AnimationSpec::new(
                new_id,
                node,
                start,
                Duration::from_millis(160),
                Duration::from_millis(16),
                Easing::Linear,
            )
            .with_property(AnimatableProperty::Transform)
            .with_range(
                MotionValue::Transform(PaintTransform {
                    a: 1.0,
                    b: 0.0,
                    c: 0.0,
                    d: 1.0,
                    e: 0.0,
                    f: 8.0,
                }),
                MotionTo::Value(MotionValue::Transform(PaintTransform {
                    a: 1.0,
                    b: 0.0,
                    c: 0.0,
                    d: 1.0,
                    e: 0.0,
                    f: 0.0,
                })),
            ),
        );
        doc.context_mut().commit_mutations(queue).unwrap();

        let previous = HashSet::from([existing_id]);
        let now = Duration::from_millis(125);
        let rebased = rebase_frame_zero_animations_at(&mut doc, &previous, now);
        assert_eq!(rebased, 1);

        let tracks = doc.context().world().animation_tracks(node);
        let start_of = |id| {
            tracks
                .iter()
                .find(|t| t.id == id)
                .map(|t| t.timing.start)
                .expect("track present")
        };
        assert_eq!(start_of(existing_id), start);
        assert_eq!(start_of(new_id), now);
    }
}
