//! Default native move, scale, and context-menu gestures for unlocked overlay windows.
use nana_ui_platform::{
    InputModifiers, InputPayload, PointerPhase, WheelUnit, WindowId, host::WindowCommand,
};
use nanatype_settings::{Lock, Placement};

use crate::windows::{OVERLAY_MIN, OverlayId};

fn interactive(lock: Lock, handled: bool) -> bool {
    lock != Lock::Locked && !handled
}

/// Only unhandled right-button releases open a menu; a press must never drag.
pub(super) fn menu_position(
    lock: Lock,
    payload: &InputPayload,
    handled: bool,
) -> Option<(f32, f32)> {
    if !interactive(lock, handled) {
        return None;
    }
    match payload {
        InputPayload::Pointer(p)
            if p.phase == PointerPhase::Up
                && p.button == 2
                && p.x.is_finite()
                && p.y.is_finite() =>
        {
            Some((p.x, p.y))
        }
        _ => None,
    }
}

fn wheel_zoom_allowed(overlay: &OverlayId, modifiers: InputModifiers) -> bool {
    match overlay {
        OverlayId::Display | OverlayId::Lyrics | OverlayId::Custom(_) => true,
        OverlayId::History | OverlayId::Danmaku => modifiers.control || modifiers.meta,
    }
}

/// Whether `payload` on an unlocked overlay is a wheel-zoom gesture that should
/// bypass any inner scroll container's normal wheel handling.
pub(super) fn wants_wheel_zoom(overlay: &OverlayId, lock: Lock, payload: &InputPayload) -> bool {
    lock != Lock::Locked
        && matches!(payload, InputPayload::Wheel(w) if wheel_zoom_allowed(overlay, w.modifiers))
}

/// Whether a pointer hit on `History` / `Danmaku` landed only on the passive
/// scroll container (not on an interactive control like search and not on an
/// active scrollbar thumb drag), so overlay window drag / context menu still apply.
pub(super) fn passive_scroll_hit(
    doc: Option<&nana_ui::runtime::RuntimeDocument>,
    overlay: &OverlayId,
    pointer_hit: Option<nana_ui::runtime::StableNodeId>,
) -> bool {
    if !matches!(overlay, OverlayId::History | OverlayId::Danmaku) {
        return false;
    }
    let (Some(doc), Some(hit)) = (doc, pointer_hit) else {
        return false;
    };
    let world = doc.context().world();
    let is_generic = world
        .accessibility(hit)
        .is_none_or(|a| a.role == nana_ui::runtime::AccessibilityRole::Generic);
    if !is_generic {
        return false;
    }
    !world
        .pointer_captures(doc.document())
        .iter()
        .any(|(_, captured)| *captured == hit)
}

pub(super) fn command(
    id: WindowId,
    overlay: &OverlayId,
    lock: Lock,
    payload: &InputPayload,
    handled: bool,
    frame: Option<Placement>,
) -> Option<WindowCommand> {
    if !interactive(lock, handled) {
        return None;
    }
    let unmodified_wheel = !matches!(overlay, OverlayId::History | OverlayId::Danmaku);
    match payload {
        InputPayload::Pointer(p) if p.phase == PointerPhase::Down && p.button == 0 => {
            Some(WindowCommand::Drag(id))
        }
        InputPayload::Wheel(wheel)
            if unmodified_wheel || wheel.modifiers.control || wheel.modifiers.meta =>
        {
            let frame = frame?;
            if ![
                frame.x,
                frame.y,
                wheel.x.into(),
                wheel.y.into(),
                wheel.delta_y.into(),
            ]
            .into_iter()
            .all(f64::is_finite)
                || !(OVERLAY_MIN.0..=8192.0).contains(&frame.w)
                || !(OVERLAY_MIN.1..=8192.0).contains(&frame.h)
                || wheel.delta_y == 0.0
            {
                return None;
            }
            // One wheel notch grows by 10%; trackpads retain fractional motion.
            let steps = f64::from(wheel.delta_y)
                / match wheel.unit {
                    WheelUnit::Lines => 1.0,
                    WheelUnit::Pixels => 40.0,
                };
            let min = (OVERLAY_MIN.0 / frame.w).max(OVERLAY_MIN.1 / frame.h);
            let max = (8192.0 / frame.w).min(8192.0 / frame.h);
            let scale = 1.1_f64.powf(steps.clamp(-20.0, 20.0)).clamp(min, max);
            if (scale - 1.0).abs() < f64::EPSILON {
                return None;
            }
            // Keep the point under the pointer in the same desktop position.
            Some(WindowCommand::SetBounds {
                id,
                position: (
                    (frame.x + f64::from(wheel.x).clamp(0.0, frame.w) * (1.0 - scale)) as f32,
                    (frame.y + f64::from(wheel.y).clamp(0.0, frame.h) * (1.0 - scale)) as f32,
                ),
                size: ((frame.w * scale) as f32, (frame.h * scale) as f32),
            })
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::windows::WindowKind;
    use nana_ui_platform::{PointerId, PointerInput, WheelInput};

    const FRAME: Placement = Placement {
        x: 100.0,
        y: 200.0,
        w: 800.0,
        h: 400.0,
    };

    fn wheel_mod(
        delta_y: f32,
        unit: WheelUnit,
        modifiers: nana_ui_platform::InputModifiers,
    ) -> InputPayload {
        InputPayload::Wheel(WheelInput {
            pointer_id: PointerId(1),
            x: 400.0,
            y: 200.0,
            delta_x: 0.0,
            delta_y,
            unit,
            modifiers,
        })
    }

    fn wheel(delta_y: f32, unit: WheelUnit) -> InputPayload {
        wheel_mod(delta_y, unit, Default::default())
    }

    fn ctrl_wheel(delta_y: f32, unit: WheelUnit) -> InputPayload {
        wheel_mod(delta_y, unit, nana_ui_platform::InputModifiers::primary())
    }

    #[test]
    fn unlocked_overlays_accept_default_gestures() {
        let press = InputPayload::Pointer(PointerInput::mouse(PointerPhase::Down, 10.0, 10.0));
        let plain_wheel = wheel(1.0, WheelUnit::Lines);
        let mod_wheel = ctrl_wheel(1.0, WheelUnit::Lines);
        let mut all_overlays = OverlayId::BUILTINS.to_vec();
        all_overlays.push(OverlayId::Custom("scene-1".into()));

        for overlay in all_overlays {
            let wid = overlay
                .builtin_kind()
                .map_or(WindowId(1000), WindowKind::id);
            for lock in [Lock::Locked, Lock::Interactive] {
                let unlocked = lock != Lock::Locked;
                assert_eq!(
                    command(wid, &overlay, lock, &press, false, Some(FRAME)).is_some(),
                    unlocked
                );
                assert!(command(wid, &overlay, lock, &press, true, Some(FRAME)).is_none());

                assert_eq!(
                    command(wid, &overlay, lock, &plain_wheel, false, Some(FRAME)).is_some(),
                    unlocked
                        && matches!(
                            overlay,
                            OverlayId::Display | OverlayId::Lyrics | OverlayId::Custom(_)
                        )
                );
                assert!(command(wid, &overlay, lock, &plain_wheel, true, Some(FRAME)).is_none());

                assert_eq!(
                    command(wid, &overlay, lock, &mod_wheel, false, Some(FRAME)).is_some(),
                    unlocked
                );
                assert_eq!(wants_wheel_zoom(&overlay, lock, &mod_wheel), unlocked);
            }
        }
        assert!(matches!(
            command(
                WindowKind::Display.id(),
                &OverlayId::Display,
                Lock::Interactive,
                &press,
                false,
                None
            ),
            Some(WindowCommand::Drag(_))
        ));
    }

    #[test]
    fn right_release_opens_only_unhandled_unlocked_broadcast_menus() {
        let mut pointer = PointerInput::mouse(PointerPhase::Up, 40.0, 30.0);
        pointer.button = 2;
        for lock in [Lock::Locked, Lock::Interactive] {
            let payload = InputPayload::Pointer(pointer);
            let allowed = lock == Lock::Interactive;
            assert_eq!(
                menu_position(lock, &payload, false),
                allowed.then_some((40.0, 30.0))
            );
            assert_eq!(menu_position(lock, &payload, true), None);
            assert!(
                command(
                    WindowKind::Display.id(),
                    &OverlayId::Display,
                    lock,
                    &payload,
                    false,
                    Some(FRAME),
                )
                .is_none()
            );
        }
        for phase in [PointerPhase::Down, PointerPhase::Up] {
            for button in [0, 1, 2] {
                pointer.phase = phase;
                pointer.button = button;
                let payload = InputPayload::Pointer(pointer);
                assert_eq!(
                    menu_position(Lock::Interactive, &payload, false).is_some(),
                    phase == PointerPhase::Up && button == 2
                );
                assert_eq!(
                    command(
                        WindowKind::Display.id(),
                        &OverlayId::Display,
                        Lock::Interactive,
                        &payload,
                        false,
                        Some(FRAME)
                    )
                    .is_some(),
                    phase == PointerPhase::Down && button == 0
                );
            }
        }
        pointer.x = f32::NAN;
        assert!(menu_position(Lock::Interactive, &InputPayload::Pointer(pointer), false).is_none());
    }

    fn zoom(frame: Placement, delta: f32, unit: WheelUnit) -> ((f32, f32), (f32, f32)) {
        match command(
            WindowKind::History.id(),
            &OverlayId::History,
            Lock::Interactive,
            &ctrl_wheel(delta, unit),
            false,
            Some(frame),
        )
        .unwrap()
        {
            WindowCommand::SetBounds { position, size, .. } => (position, size),
            _ => panic!("expected resize"),
        }
    }

    #[test]
    fn wheel_scales_proportionally_around_the_pointer_and_reverses() {
        let (pos, size) = zoom(FRAME, 1.0, WheelUnit::Lines);
        assert_eq!(pos, (60.0, 180.0));
        assert_eq!(size, (880.0, 440.0));
        assert_eq!(zoom(FRAME, 40.0, WheelUnit::Pixels), (pos, size));
        let frame = Placement {
            x: pos.0.into(),
            y: pos.1.into(),
            w: size.0.into(),
            h: size.1.into(),
        };
        let (_, restored) = zoom(frame, -1.0, WheelUnit::Lines);
        assert_eq!(restored, (800.0, 400.0));
        assert!(zoom(FRAME, 1.0, WheelUnit::Pixels).1.0 < size.0);
    }

    #[test]
    fn zoom_respects_both_size_limits_and_ignores_invalid_motion() {
        let small = Placement {
            w: 200.0,
            h: 100.0,
            ..FRAME
        };
        assert_eq!(zoom(small, -100.0, WheelUnit::Lines).1, (192.0, 96.0));
        let large = Placement {
            w: 8000.0,
            h: 4000.0,
            ..FRAME
        };
        assert_eq!(zoom(large, 100.0, WheelUnit::Lines).1, (8192.0, 4096.0));
        for delta in [0.0, f32::NAN, f32::INFINITY] {
            assert!(
                command(
                    WindowKind::History.id(),
                    &OverlayId::History,
                    Lock::Interactive,
                    &ctrl_wheel(delta, WheelUnit::Lines),
                    false,
                    Some(FRAME)
                )
                .is_none()
            );
        }
    }

    #[test]
    fn production_overlay_views_leave_default_gestures_for_the_host() {
        use crate::ui::Ui;
        use nana_ui::runtime::view::{AnyView, IntoView};
        use nana_ui::runtime::{DocumentId, HeadlessInput, RuntimeDocument};
        use nana_ui_devtools::agent::RuntimeAgentSession;
        use std::sync::Arc;

        for kind in [
            WindowKind::Display,
            WindowKind::History,
            WindowKind::Danmaku,
        ] {
            let overlay = OverlayId::from_kind(kind).unwrap();
            let mut settings = nanatype_settings::Settings::default();
            let lock = overlay.window_config(&settings).unwrap().lock;
            assert_eq!(lock, Lock::Interactive);
            settings.history.hide_latest = nanatype_settings::HideLatest::Never;
            let skin = nanatype_theme::SkinRegistry::new(None, "0.1.0")
                .load(nanatype_theme::DEFAULT_SKIN)
                .unwrap()
                .skin;
            let mut core = crate::core_bridge::core_from_settings(&settings, &skin);
            for _ in 0..20 {
                core.handle(
                    nanatype_core::Cmd::SendMarkup("测试台词 Test line".into()),
                    0,
                );
                core.handle(nanatype_core::Cmd::Skip, 1);
            }
            let ui = Ui::new(Arc::new(settings), skin, crate::i18n::Locale::ZhCn);
            ui.display.set(Arc::new(core.display().clone()));
            let rows: Arc<Vec<_>> = Arc::new(core.history().iter().cloned().collect());
            ui.history.set(rows.clone());
            ui.danmaku.set(rows);
            let id = DocumentId::new(1).unwrap();
            let mut doc = RuntimeDocument::new(id);
            doc.context_mut()
                .mount_view_root(id, move || -> AnyView {
                    match kind {
                        WindowKind::Display => crate::ui::scene::display_window(ui).into_any(),
                        WindowKind::Danmaku => crate::ui::scene::danmaku_window(ui).into_any(),
                        _ => crate::ui::scene::history_window(ui).into_any(),
                    }
                })
                .unwrap();
            let mut session = RuntimeAgentSession::new(doc, 800, 400).unwrap();
            let mut input = HeadlessInput::bind(session.document_mut().context_mut(), id);
            // Drag stays available on empty/passive viewport for all three overlays.
            let press =
                InputPayload::Pointer(PointerInput::mouse(PointerPhase::Down, 400.0, 200.0));
            let outcome = input
                .route(session.document_mut().context_mut(), press.clone())
                .unwrap();
            let drag_handled = outcome.handled
                && !passive_scroll_hit(Some(session.document()), &overlay, outcome.pointer_hit);
            assert!(
                command(kind.id(), &overlay, lock, &press, drag_handled, Some(FRAME)).is_some(),
                "{kind:?} drag: {outcome:?}"
            );
            // Right-click release on empty/passive viewport opens context menu.
            let mut release = PointerInput::mouse(PointerPhase::Up, 400.0, 200.0);
            release.button = 2;
            let right_up = InputPayload::Pointer(release);
            let right_outcome = input
                .route(session.document_mut().context_mut(), right_up.clone())
                .unwrap();
            let right_handled = right_outcome.handled
                && !passive_scroll_hit(
                    Some(session.document()),
                    &overlay,
                    right_outcome.pointer_hit,
                );
            assert!(
                menu_position(lock, &right_up, right_handled).is_some(),
                "{kind:?} right menu: {right_outcome:?}"
            );
            // Plain wheel scrolls History/Danmaku instead of zooming, while zooming Display.
            let plain = wheel(-1.0, WheelUnit::Lines);
            let outcome = input
                .route(session.document_mut().context_mut(), plain.clone())
                .unwrap();
            let zoomed_plain = command(
                kind.id(),
                &overlay,
                lock,
                &plain,
                outcome.handled,
                Some(FRAME),
            )
            .is_some();
            if kind == WindowKind::Display {
                assert!(zoomed_plain, "Display plain wheel must zoom");
            } else {
                assert!(outcome.handled, "{kind:?} plain wheel must scroll list");
                assert!(!zoomed_plain, "{kind:?} plain wheel must not zoom");
            }
            // Ctrl/Cmd+Wheel zooms all three overlays when bypassing inner scroll.
            let zoom_wheel = ctrl_wheel(1.0, WheelUnit::Lines);
            let zoom_handled = false;
            assert!(
                wants_wheel_zoom(&overlay, lock, &zoom_wheel)
                    && command(
                        kind.id(),
                        &overlay,
                        lock,
                        &zoom_wheel,
                        zoom_handled,
                        Some(FRAME)
                    )
                    .is_some(),
                "{kind:?} modifier wheel must zoom"
            );
        }
    }
}
