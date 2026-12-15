use super::*;
use crate::shell::{EDGE_SNAP_DISTANCE, snap_rect_edges};
pub(super) const TRAY_HINT_MARGIN: f64 = 16.0;
pub(super) const COMPANION_GAP: f64 = 12.0;

#[derive(Debug, Clone, PartialEq)]
pub struct Desired {
    pub visible: bool,
    pub passthrough: bool,
    pub on_top: bool,
    pub resizable: bool,
    pub shadow: WindowShadow,
    pub size: (f32, f32),
}

/// Apply an explicit show/hide action while preserving persistent settings.
pub(crate) fn set_input_visibility(s: &mut Settings, input_visible: &mut bool, visible: bool) {
    *input_visible = visible;
    if visible {
        s.overlays.input.visible = true;
    }
}

pub fn desired(kind: WindowKind, skin: &Skin, s: &Settings, input_visible: bool) -> Desired {
    desired_window(
        &ManagedWindow::from(kind),
        s,
        input_visible,
        size_of(kind, skin, s),
    )
}

pub fn desired_window(
    win: &ManagedWindow,
    s: &Settings,
    input_visible: bool,
    size: (f32, f32),
) -> Desired {
    let o = win.window_config(s);
    let visible = match win {
        ManagedWindow::Input => input_visible,
        ManagedWindow::Settings | ManagedWindow::Script => true,
        // Shown by [`QuickBarState`] / [`WindowManager::tray_hint_wanted`].
        ManagedWindow::Quick | ManagedWindow::TrayHint => false,
        ManagedWindow::Overlay(_) => o.is_some_and(|o| o.visible),
    };
    let lock = o.map(|o| o.lock).unwrap_or(Lock::Interactive);
    let shadow = match win {
        ManagedWindow::Input => {
            if input_is_translucent(s) {
                WindowShadow::None
            } else {
                WindowShadow::Auto
            }
        }
        ManagedWindow::Settings | ManagedWindow::Script => WindowShadow::Auto,
        ManagedWindow::Quick | ManagedWindow::TrayHint | ManagedWindow::Overlay(_) => {
            WindowShadow::None
        }
    };
    Desired {
        visible,
        passthrough: win.is_overlay() && lock == Lock::Locked,
        on_top: matches!(win, ManagedWindow::Quick | ManagedWindow::TrayHint)
            || o.is_some_and(|o| o.always_on_top),
        resizable: matches!(
            win,
            ManagedWindow::Input | ManagedWindow::Settings | ManagedWindow::Script
        ) || (win.is_overlay() && lock != Lock::Locked),
        shadow,
        size,
    }
}

/// Whether an already-open window should be forced back to `desired`'s size.
/// Ordinary windows and unlocked broadcast windows keep the user's size.
pub fn pins_size(kind: WindowKind, resizable: bool) -> bool {
    pins_size_window(&ManagedWindow::from(kind), resizable)
}

pub fn pins_size_window(win: &ManagedWindow, resizable: bool) -> bool {
    match win {
        ManagedWindow::Input | ManagedWindow::Settings | ManagedWindow::Script => false,
        ManagedWindow::Overlay(_) if resizable => false,
        _ => true,
    }
}

#[derive(Default)]
pub(super) struct Slot {
    pub(super) window_id: Option<WindowId>,
    /// An open was asked for and the window is not ready yet.
    opening: bool,
    ready: bool,
    closing: bool,
    handle: Option<WindowHandle>,
    applied: Option<Desired>,
    /// Logical top-left and size last reported by the window.
    frame: Option<Placement>,
    pub(super) placed: bool,
}

pub struct WindowManager {
    pub(super) slots: HashMap<ManagedWindow, Slot>,
    pub(super) by_window: HashMap<WindowId, ManagedWindow>,
    next_custom_id: u64,
    pub monitors: Vec<MonitorInfo>,
    pub geometry: GeometryStore,
    pub geometry_dirty: bool,
    /// Declarative open/focus intent for windows opened on demand (`Settings`).
    settings_wanted: bool,
    /// Companion script outline window open intent.
    pub script_wanted: bool,
    /// System-tray guide popup visibility.
    tray_hint_wanted: bool,
    /// True once `request_displays()` starts and cleared when `WindowMsg::Displays` arrives.
    pub waiting_for_displays: bool,
    /// Monotonic counter for debounced non-Windows edge-snap timers.
    input_snap_epoch: u64,
    /// Last snapped `(x, y)` position to avoid re-triggering on echo `Moved` events.
    last_snapped_input: Option<(f64, f64)>,
    focus_requests: Vec<ManagedWindow>,
}

impl Default for WindowManager {
    fn default() -> Self {
        Self {
            slots: HashMap::new(),
            by_window: HashMap::new(),
            next_custom_id: CUSTOM_OVERLAY_WINDOW_ID_BASE,
            monitors: Vec::new(),
            geometry: GeometryStore::default(),
            geometry_dirty: false,
            settings_wanted: false,
            script_wanted: false,
            tray_hint_wanted: false,
            waiting_for_displays: false,
            input_snap_epoch: 0,
            last_snapped_input: None,
            focus_requests: Vec::new(),
        }
    }
}

/// Compute a snapped `(x, y)` for `frame` against its monitor work area, or
/// `None` if already snapped or outside `EDGE_SNAP_DISTANCE`.
pub fn snap_input_frame(frame: Placement, monitors: &[MonitorInfo]) -> Option<(f64, f64)> {
    let m = nanatype_settings::monitor_for(monitors, frame)?;
    let [sx, sy] = snap_rect_edges(
        [frame.x, frame.y, frame.w, frame.h],
        m.work_area,
        [0.0; 4],
        EDGE_SNAP_DISTANCE,
    );
    ((sx - frame.x).abs() > 0.5 || (sy - frame.y).abs() > 0.5).then_some((sx, sy))
}

pub(super) fn overlaps(a: Placement, b: Placement) -> bool {
    a.x < b.x + b.w && a.x + a.w > b.x && a.y < b.y + b.h && a.y + a.h > b.y
}

impl WindowManager {
    pub fn window_for_id(&self, id: WindowId) -> Option<ManagedWindow> {
        WindowKind::from_id(id)
            .map(ManagedWindow::from)
            .or_else(|| self.by_window.get(&id).cloned())
    }

    pub fn window_id(&self, win: &ManagedWindow) -> Option<WindowId> {
        win.fixed_window_id()
            .or_else(|| self.slots.get(win).and_then(|s| s.window_id))
    }

    pub fn is_open(&self, kind: WindowKind) -> bool {
        self.is_open_window(&ManagedWindow::from(kind))
    }

    pub fn is_open_window(&self, win: &ManagedWindow) -> bool {
        self.slots.get(win).is_some_and(|s| s.ready)
    }

    pub fn open_script(&mut self) {
        self.script_wanted = true;
        if self.is_open(WindowKind::Script) {
            self.request_focus(WindowKind::Script);
        }
    }

    pub fn close_script(&mut self) {
        self.script_wanted = false;
    }

    pub fn toggle_script(&mut self) {
        if self.script_wanted {
            self.close_script();
        } else {
            self.open_script();
        }
    }

    pub fn script_wanted(&self) -> bool {
        self.script_wanted
    }

    pub fn request_settings(&mut self) {
        self.settings_wanted = true;
        if self.is_open(WindowKind::Settings) {
            self.request_focus(WindowKind::Settings);
        }
    }

    pub fn close_settings(&mut self) {
        self.settings_wanted = false;
    }

    pub fn show_tray_hint(&mut self) {
        self.tray_hint_wanted = true;
    }

    pub fn dismiss_tray_hint(&mut self) {
        self.tray_hint_wanted = false;
    }

    pub fn request_focus(&mut self, kind: WindowKind) {
        self.request_focus_window(ManagedWindow::from(kind));
    }

    pub fn request_focus_window(&mut self, win: ManagedWindow) {
        if !self.focus_requests.contains(&win) {
            self.focus_requests.push(win);
        }
    }

    pub fn take_focus_requests(&mut self) -> Vec<ManagedWindow> {
        std::mem::take(&mut self.focus_requests)
    }

    pub fn note_input_moved(&mut self, pos: (f64, f64)) -> Option<u64> {
        if let Some((sx, sy)) = self.last_snapped_input
            && (pos.0 - sx).abs() <= 1.5
            && (pos.1 - sy).abs() <= 1.5
        {
            return None;
        }
        self.last_snapped_input = None;
        self.input_snap_epoch = self.input_snap_epoch.wrapping_add(1);
        Some(self.input_snap_epoch)
    }

    pub fn try_snap_input(&mut self, epoch: u64) -> Option<(f32, f32)> {
        if epoch != self.input_snap_epoch {
            return None;
        }
        let frame = self.frame(WindowKind::Input)?;
        let (sx, sy) = snap_input_frame(frame, &self.monitors)?;
        self.last_snapped_input = Some((sx, sy));
        Some((sx as f32, sy as f32))
    }

    /// Whether to ask for `win`'s window: it is neither open nor asked for.
    /// Asking once more before it is ready would open it twice.
    pub fn should_open_window(&mut self, win: &ManagedWindow) -> Option<WindowId> {
        let fixed = win.fixed_window_id();
        let next_custom = &mut self.next_custom_id;
        let slot = self.slots.entry(win.clone()).or_insert_with(|| {
            let wid = fixed.unwrap_or_else(|| {
                let id = WindowId(*next_custom);
                *next_custom = next_custom.wrapping_add(1);
                id
            });
            Slot {
                window_id: Some(wid),
                ..Slot::default()
            }
        });
        let wid = slot.window_id.unwrap_or_else(|| {
            let wid = fixed.unwrap_or_else(|| {
                let id = WindowId(*next_custom);
                *next_custom = next_custom.wrapping_add(1);
                id
            });
            slot.window_id = Some(wid);
            wid
        });
        self.by_window.insert(wid, win.clone());
        let open = !slot.ready && !slot.opening;
        slot.opening = true;
        open.then_some(wid)
    }

    pub fn should_open(&mut self, kind: WindowKind) -> bool {
        self.should_open_window(&ManagedWindow::from(kind))
            .is_some()
    }

    pub fn handle(&self, kind: WindowKind) -> Option<&WindowHandle> {
        self.handle_for(&ManagedWindow::from(kind))
    }

    pub fn handle_for(&self, win: &ManagedWindow) -> Option<&WindowHandle> {
        self.slots.get(win).and_then(|s| s.handle.as_ref())
    }

    pub fn ready(&mut self, kind: WindowKind, handle: WindowHandle) {
        self.ready_window(&ManagedWindow::from(kind), handle);
    }

    pub fn ready_window(&mut self, win: &ManagedWindow, handle: WindowHandle) {
        let fixed = win.fixed_window_id();
        let slot = self.slots.entry(win.clone()).or_default();
        if slot.window_id.is_none() {
            slot.window_id = fixed;
        }
        if let Some(wid) = slot.window_id {
            self.by_window.insert(wid, win.clone());
        }
        slot.ready = true;
        slot.handle = Some(handle);
        slot.opening = false;
        slot.closing = false;
        slot.applied = None;
        slot.placed = false;
    }

    #[cfg(test)]
    pub(super) fn ready_for_test(&mut self, kind: WindowKind) {
        self.ready_for_test_window(&ManagedWindow::from(kind));
    }

    #[cfg(test)]
    pub(super) fn ready_for_test_window(&mut self, win: &ManagedWindow) {
        let fixed = win.fixed_window_id();
        let slot = self.slots.entry(win.clone()).or_default();
        if slot.window_id.is_none() {
            slot.window_id = fixed;
        }
        if let Some(wid) = slot.window_id {
            self.by_window.insert(wid, win.clone());
        }
        slot.ready = true;
        slot.handle = None;
        slot.opening = false;
        slot.closing = false;
        slot.applied = None;
        slot.placed = false;
    }

    pub fn closed(&mut self, kind: WindowKind) {
        self.closed_window(kind.id());
    }

    pub fn closed_window(&mut self, id: WindowId) -> Option<ManagedWindow> {
        let win = self.window_for_id(id)?;
        self.by_window.remove(&id);
        if let Some(slot) = self.slots.remove(&win)
            && let Some(wid) = slot.window_id
        {
            self.by_window.remove(&wid);
        }
        match win {
            ManagedWindow::Settings => self.settings_wanted = false,
            ManagedWindow::TrayHint => self.tray_hint_wanted = false,
            ManagedWindow::Script => self.script_wanted = false,
            _ => {}
        }
        Some(win)
    }

    pub fn frame(&self, kind: WindowKind) -> Option<Placement> {
        self.frame_for(&ManagedWindow::from(kind))
    }

    pub fn frame_for(&self, win: &ManagedWindow) -> Option<Placement> {
        self.slots.get(win).and_then(|s| s.frame)
    }

    /// Maximized and minimized input bounds must not replace its restored frame.
    #[cfg(test)]
    pub(crate) fn record_geometry(
        &mut self,
        kind: WindowKind,
        geometry: nana_ui_platform::WindowGeometry,
    ) {
        self.record_geometry_window(&ManagedWindow::from(kind), geometry);
    }

    pub(crate) fn record_geometry_window(
        &mut self,
        win: &ManagedWindow,
        geometry: nana_ui_platform::WindowGeometry,
    ) {
        if *win == ManagedWindow::Input
            && (geometry.maximized
                || geometry.logical_size.0 <= 0.0
                || geometry.logical_size.1 <= 0.0)
        {
            return;
        }
        self.moved_window(win, geometry.logical_position, geometry.logical_size);
    }

    /// The window moved or resized (logical coordinates).
    pub fn moved(&mut self, kind: WindowKind, position: Option<(f32, f32)>, size: (f32, f32)) {
        self.moved_window(&ManagedWindow::from(kind), position, size);
    }

    pub fn moved_window(
        &mut self,
        win: &ManagedWindow,
        position: Option<(f32, f32)>,
        size: (f32, f32),
    ) {
        let prev = self.slots.get(win).and_then(|s| s.frame);
        let (x, y) = position
            .map(|(x, y)| (f64::from(x), f64::from(y)))
            .or_else(|| prev.map(|p| (p.x, p.y)))
            .unwrap_or((0.0, 0.0));
        let frame = Placement {
            x,
            y,
            w: f64::from(size.0),
            h: f64::from(size.1),
        };
        let slot = self.slots.entry(win.clone()).or_default();
        if slot.window_id.is_none() {
            slot.window_id = win.fixed_window_id();
        }
        slot.frame = Some(frame);
        if slot.placed
            && prev != Some(frame)
            && !matches!(
                win,
                ManagedWindow::Settings | ManagedWindow::Quick | ManagedWindow::TrayHint
            )
            && !self.monitors.is_empty()
        {
            let key = win.key();
            self.geometry.remember(&self.monitors, key.as_ref(), frame);
            self.geometry_dirty = true;
        }
    }

    fn place_companion(&self, size: (f32, f32)) -> Option<(f32, f32)> {
        let primary = self
            .monitors
            .iter()
            .find(|m| m.primary)
            .or_else(|| self.monitors.first())?;
        let [px, py, pw, ph] = primary.work_area;
        let margin = 24.0;
        let input_rect = self
            .frame(WindowKind::Input)
            .or_else(|| {
                self.geometry
                    .restore(&self.monitors, WindowKind::Input.key())
            })
            .unwrap_or_else(|| {
                let iw = f64::from(INPUT_SIZE.0);
                let ih = f64::from(INPUT_SIZE.1);
                Placement {
                    x: px + (pw - iw) / 2.0,
                    y: py + ph - ih - margin,
                    w: iw,
                    h: ih,
                }
            });
        let mon = nanatype_settings::monitor_for(&self.monitors, input_rect).unwrap_or(primary);
        let [mx, my, mw, mh] = mon.work_area;
        let (sw, sh) = (f64::from(size.0), f64::from(size.1));
        let target_y = (input_rect.y + input_rect.h - sh).clamp(my, my + (mh - sh).max(0.0));
        let fits_clear = |cx: f64, cy: f64| -> bool {
            let candidate = Placement {
                x: cx,
                y: cy,
                w: sw,
                h: sh,
            };
            cx >= mx
                && cx + sw <= mx + mw
                && cy >= my
                && cy + sh <= my + mh
                && !overlaps(candidate, input_rect)
        };

        // Prefer right side of Input, else left side, else clear work-area edge.
        let right_x = input_rect.x + input_rect.w + COMPANION_GAP;
        if fits_clear(right_x, target_y) {
            return Some((right_x as f32, target_y as f32));
        }
        let left_x = input_rect.x - COMPANION_GAP - sw;
        if fits_clear(left_x, target_y) {
            return Some((left_x as f32, target_y as f32));
        }
        let right_edge = (mx + mw - sw - margin).max(mx);
        if fits_clear(right_edge, target_y) {
            return Some((right_edge as f32, target_y as f32));
        }
        let left_edge = (mx + margin).min(mx + (mw - sw).max(0.0));
        if fits_clear(left_edge, target_y) {
            return Some((left_edge as f32, target_y as f32));
        }
        let above_y = input_rect.y - COMPANION_GAP - sh;
        if above_y >= my {
            let above_x = right_edge.min(mx + (mw - sw).max(0.0));
            if fits_clear(above_x, above_y) {
                return Some((above_x as f32, above_y as f32));
            }
        }
        Some((right_edge as f32, target_y as f32))
    }

    #[cfg(test)]
    pub(super) fn default_place(&self, kind: WindowKind, size: (f32, f32)) -> Option<(f32, f32)> {
        self.default_place_window(&ManagedWindow::from(kind), None, size)
    }

    /// Default spot: input bottom-centre of the primary work area, display
    /// above it, history at the right edge, Script beside Input.
    pub(super) fn default_place_window(
        &self,
        win: &ManagedWindow,
        custom_index: Option<usize>,
        size: (f32, f32),
    ) -> Option<(f32, f32)> {
        if *win == ManagedWindow::Script {
            return self.place_companion(size);
        }
        if matches!(win, ManagedWindow::Overlay(OverlayId::Custom(_))) {
            return self.custom_default_place(custom_index.unwrap_or(0));
        }
        let m = self
            .monitors
            .iter()
            .find(|m| m.primary)
            .or_else(|| self.monitors.first())?;
        let [x, y, w, h] = m.work_area;
        let (sw, sh) = (f64::from(size.0), f64::from(size.1));
        let margin = 24.0;
        let display_h = if *win == ManagedWindow::Overlay(OverlayId::Display) {
            sh
        } else {
            200.0
        };
        let stack_display_top = h - f64::from(INPUT_SIZE.1) - 3.0 * margin - display_h >= 0.0;
        let compact_margin = 16.0;
        let compact_edge = if w < 1320.0 { 0.0 } else { compact_margin };
        let (px, py) = match win {
            ManagedWindow::Input => {
                if stack_display_top || f64::from(INPUT_SIZE.0) + compact_margin * 2.0 > w {
                    (x + (w - sw) / 2.0, y + h - sh - margin)
                } else {
                    // On shorter/high-DPI screens (e.g. 1080p@150%), offset Input
                    // to bottom-right while Display sits top-left so they never overlap.
                    (x + w - sw - compact_edge, y + h - sh - compact_margin)
                }
            }
            ManagedWindow::Overlay(OverlayId::Display) => {
                if stack_display_top {
                    (
                        x + (w - sw) / 2.0,
                        y + margin
                            + ((h - f64::from(INPUT_SIZE.1) - 2.0 * margin - sh) * 0.5).max(0.0),
                    )
                } else {
                    (x + compact_edge, y + compact_margin)
                }
            }
            ManagedWindow::Overlay(OverlayId::Lyrics) => (x + (w - sw) / 2.0, y + margin),
            ManagedWindow::Overlay(OverlayId::History) => (x + w - sw - margin, y + (h - sh) / 2.0),
            ManagedWindow::Overlay(OverlayId::Danmaku) => (x + margin, y + (h - sh) / 2.0),
            ManagedWindow::Settings => (x + (w - sw) / 2.0, y + (h - sh) / 2.0),
            ManagedWindow::Quick => (x + (w - sw) / 2.0, y + h * 0.25),
            ManagedWindow::TrayHint => {
                (x + w - sw - TRAY_HINT_MARGIN, y + h - sh - TRAY_HINT_MARGIN)
            }
            ManagedWindow::Script | ManagedWindow::Overlay(OverlayId::Custom(_)) => {
                unreachable!("handled above")
            }
        };
        Some((px.max(x) as f32, py.max(y) as f32))
    }

    pub fn forget(&mut self, kind: WindowKind) {
        self.forget_window(&ManagedWindow::from(kind));
    }

    pub fn forget_window(&mut self, win: &ManagedWindow) {
        let key = win.key();
        self.geometry.forget(key.as_ref());
        self.geometry_dirty = true;
        if let Some(slot) = self.slots.get_mut(win) {
            slot.placed = false;
            slot.applied = None;
            slot.frame = None;
        }
    }

    /// Take window positions from an imported file: every window is placed
    /// again from them.
    pub fn replace_geometry(&mut self, geometry: GeometryStore) {
        self.geometry = geometry;
        self.geometry_dirty = true;
        for slot in self.slots.values_mut() {
            slot.placed = false;
            slot.applied = None;
        }
    }

    fn custom_default_place(&self, index: usize) -> Option<(f32, f32)> {
        let m = self
            .monitors
            .iter()
            .find(|m| m.primary)
            .or_else(|| self.monitors.first())?;
        let [x, y, _, _] = m.work_area;
        let step = (index as f64) * 32.0;
        Some(((x + 24.0 + step) as f32, (y + 24.0 + step) as f32))
    }

    /// Declaratively reconcile every managed window: open missing windows whose
    /// `spec.open` is true (once `WindowKind::Input` is open), apply bounds /
    /// passthrough / topmost / resizable / visibility / focus, and return the
    /// resulting platform commands.
    pub fn reconcile(
        &mut self,
        skin: &Skin,
        settings: &Settings,
        locale: crate::i18n::Locale,
        system_text: Option<f32>,
        input_visible: bool,
        quick_visible: bool,
    ) -> Vec<WindowCommand> {
        self.reconcile_with_scenes(
            skin,
            skin,
            &std::collections::BTreeMap::new(),
            &HashMap::new(),
            settings,
            locale,
            system_text,
            input_visible,
            quick_visible,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn reconcile_with_scenes(
        &mut self,
        skin: &Skin,
        lyrics_skin: &Skin,
        external_templates: &std::collections::BTreeMap<String, nanatype_theme::TemplateSpec>,
        custom_skins: &crate::ui::stage::CustomOverlaySkins,
        settings: &Settings,
        locale: crate::i18n::Locale,
        system_text: Option<f32>,
        input_visible: bool,
        quick_visible: bool,
    ) -> Vec<WindowCommand> {
        let mut out = Vec::new();
        let monitors_known = !self.monitors.is_empty();
        let input_open = self.is_open(WindowKind::Input);
        let focus_requests = self.take_focus_requests();

        // Close or prune dynamic custom scene overlays no longer in `settings.overlays.custom`.
        let stale_custom: Vec<ManagedWindow> = self
            .slots
            .keys()
            .filter(|win| {
                matches!(
                    win,
                    ManagedWindow::Overlay(OverlayId::Custom(cid))
                        if !settings.overlays.custom.iter().any(|c| &c.id == cid)
                )
            })
            .cloned()
            .collect();
        for stale in stale_custom {
            let remove_now = if let Some(slot) = self.slots.get_mut(&stale) {
                if slot.ready && !slot.closing {
                    if let Some(wid) = slot.window_id {
                        slot.closing = true;
                        out.push(WindowCommand::Close(wid));
                    }
                    false
                } else {
                    !slot.opening && !slot.ready
                }
            } else {
                false
            };
            if remove_now
                && let Some(slot) = self.slots.remove(&stale)
                && let Some(wid) = slot.window_id
            {
                self.by_window.remove(&wid);
            }
        }

        let lyrics_active = super::lyrics_active(settings);
        let targets: Vec<(ManagedWindow, Option<usize>)> = WindowKind::ALL
            .into_iter()
            .map(|k| (ManagedWindow::from(k), None))
            .chain(
                settings
                    .overlays
                    .custom
                    .iter()
                    .enumerate()
                    .map(|(idx, cfg)| {
                        (
                            ManagedWindow::Overlay(OverlayId::Custom(cfg.id.clone())),
                            Some(idx),
                        )
                    }),
            )
            .collect();

        for (target, custom_idx) in targets {
            let eff_skin = if target == ManagedWindow::Overlay(OverlayId::Lyrics) {
                lyrics_skin
            } else {
                skin
            };
            let size = match &target {
                ManagedWindow::Overlay(overlay) => overlay.size_with_templates(
                    skin,
                    lyrics_skin,
                    external_templates,
                    custom_skins,
                    settings,
                ),
                _ => {
                    let kind = target.kind().expect("non-overlay has WindowKind");
                    own_size(kind, zoom(kind, settings, system_text))
                        .unwrap_or_else(|| size_of(kind, eff_skin, settings))
                }
            };
            let mut d = desired_window(&target, settings, input_visible, size);
            if target == ManagedWindow::Overlay(OverlayId::Danmaku)
                && !settings.history.chat.separate
            {
                d.visible = false;
            }
            if target == ManagedWindow::Quick {
                d.visible = quick_visible;
            }

            let close_on_inactive = match &target {
                ManagedWindow::TrayHint => !self.tray_hint_wanted,
                ManagedWindow::Script => !self.script_wanted,
                ManagedWindow::Overlay(OverlayId::Lyrics) => !lyrics_active,
                _ => false,
            };
            if close_on_inactive {
                if let Some(slot) = self.slots.get_mut(&target)
                    && slot.ready
                    && !slot.closing
                    && let Some(id) = slot.window_id.or_else(|| target.fixed_window_id())
                {
                    slot.closing = true;
                    out.push(WindowCommand::Close(id));
                }
                continue;
            }
            if target == ManagedWindow::TrayHint {
                d.visible = true;
            }

            let wants_open = match &target {
                ManagedWindow::Input => false, // Primary window opens at startup.
                ManagedWindow::Script => input_open && self.script_wanted,
                ManagedWindow::Settings => self.settings_wanted,
                ManagedWindow::Quick => {
                    input_open
                        && (settings.general.input_presence == InputPresence::Summon
                            || quick_visible)
                }
                ManagedWindow::TrayHint => input_open && monitors_known && self.tray_hint_wanted,
                ManagedWindow::Overlay(OverlayId::Danmaku) => {
                    input_open && settings.history.chat.separate
                }
                ManagedWindow::Overlay(OverlayId::Lyrics) => input_open && lyrics_active,
                ManagedWindow::Overlay(_) => input_open,
            };

            if wants_open && let Some(id) = self.should_open_window(&target) {
                let desc = descriptor_for(
                    &target,
                    &target.title(settings, locale),
                    d.size,
                    eff_skin,
                    settings,
                );
                out.push(WindowCommand::Open { id, settings: desc });
            }

            let key = target.key().into_owned();
            let placement = self.geometry.restore(&self.monitors, &key);
            let default = self.default_place_window(&target, custom_idx, d.size);
            let Some(slot) = self.slots.get_mut(&target) else {
                continue;
            };
            if !slot.ready {
                continue;
            }
            let handle = slot.handle.clone();
            let Some(id) = slot.window_id.or_else(|| target.fixed_window_id()) else {
                continue;
            };
            let prev = slot.applied.clone();
            // The quick bar opens centred each time, wherever it was left.
            if target == ManagedWindow::Quick
                && d.visible
                && !prev.as_ref().is_some_and(|p| p.visible)
            {
                slot.placed = false;
            }
            if !slot.placed && monitors_known {
                let min_size = target
                    .kind()
                    .and_then(|kind| minimum_size(kind, zoom(kind, settings, system_text)));
                let (pos, size) = match (&target, placement) {
                    // Ordinary resizable windows restore their saved width & height too.
                    (ManagedWindow::Input, Some(p)) => {
                        let (mw, mh) = min_size.unwrap_or(INPUT_MIN);
                        if p.h < mh {
                            // Legacy compact strip geometry (< 380px tall): migrate to the new
                            // IM default size while keeping it clamped inside the monitor work area.
                            let size = d.size;
                            let (mut x, mut y) = (p.x, p.y);
                            if let Some(m) = nanatype_settings::monitor_for(&self.monitors, p) {
                                let [mx, my, mw_area, mh_area] = m.work_area;
                                let (sw, sh) = (f64::from(size.0), f64::from(size.1));
                                x = x.clamp(mx, (mx + mw_area - sw).max(mx));
                                y = y.clamp(my, (my + mh_area - sh).max(my));
                            }
                            let migrated = Placement {
                                x,
                                y,
                                w: f64::from(size.0),
                                h: f64::from(size.1),
                            };
                            self.geometry.remember(&self.monitors, &key, migrated);
                            self.geometry_dirty = true;
                            ((x as f32, y as f32), size)
                        } else {
                            let size = ((p.w as f32).max(mw as f32), (p.h as f32).max(mh as f32));
                            ((p.x as f32, p.y as f32), size)
                        }
                    }
                    (ManagedWindow::Script, Some(p)) => {
                        let (mw, mh) = min_size.unwrap_or(SCRIPT_MIN);
                        let size = ((p.w as f32).max(mw as f32), (p.h as f32).max(mh as f32));
                        ((p.x as f32, p.y as f32), size)
                    }
                    (_, Some(p)) => ((p.x as f32, p.y as f32), d.size),
                    (_, None) => (default.unwrap_or((100.0, 100.0)), d.size),
                };
                out.push(WindowCommand::SetBounds {
                    id,
                    position: pos,
                    size,
                });
                if let Some(slot) = self.slots.get_mut(&target) {
                    slot.placed = true;
                    slot.frame = Some(Placement {
                        x: f64::from(pos.0),
                        y: f64::from(pos.1),
                        w: f64::from(size.0),
                        h: f64::from(size.1),
                    });
                }
            } else if prev.as_ref().is_some_and(|p| p.size != d.size)
                && prev
                    .as_ref()
                    .is_some_and(|p| pins_size_window(&target, p.resizable))
                && let Some(f) = slot.frame
            {
                out.push(WindowCommand::SetBounds {
                    id,
                    position: (f.x as f32, f.y as f32),
                    size: d.size,
                });
            }
            let Some(slot) = self.slots.get_mut(&target) else {
                continue;
            };
            if prev.as_ref().map(|p| p.passthrough) != Some(d.passthrough)
                && target != ManagedWindow::Settings
            {
                out.push(WindowCommand::SetMousePassthrough {
                    id,
                    enabled: d.passthrough,
                });
            }
            if prev.as_ref().map(|p| p.on_top) != Some(d.on_top)
                && target != ManagedWindow::Settings
            {
                out.push(WindowCommand::SetAlwaysOnTop {
                    id,
                    always_on_top: d.on_top,
                });
            }
            if target == ManagedWindow::Input
                && prev
                    .as_ref()
                    .map_or(d.shadow != WindowShadow::Auto, |p| p.shadow != d.shadow)
            {
                out.push(WindowCommand::SetShadow {
                    id,
                    shadow: d.shadow,
                });
            }
            if prev.as_ref().map(|p| p.resizable) != Some(d.resizable)
                && let Some(handle) = handle.as_ref()
            {
                drop(handle.set_resizable(d.resizable));
            }
            let visible =
                d.visible && (slot.placed || (!monitors_known && !self.waiting_for_displays));
            if prev.as_ref().map(|p| p.visible) != Some(visible) {
                nanatype_diag::event!(
                    crate::diag::WINDOW_VISIBILITY,
                    window = target.diag_code(),
                    visible = visible,
                    placed = slot.placed,
                    monitors_known = monitors_known,
                );
                if let Some(handle) = handle.as_ref() {
                    drop(handle.set_visible(visible));
                }
            }
            if focus_requests.contains(&target) {
                out.push(WindowCommand::Focus(id));
            }
            slot.applied = Some(Desired { visible, ..d });
        }

        out
    }
}
