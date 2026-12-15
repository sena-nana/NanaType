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
    let o = kind.overlay(s);
    let visible = match kind {
        WindowKind::Input => input_visible,
        WindowKind::Settings | WindowKind::Script => true,
        // Shown by [`QuickBarState`] / [`WindowManager::tray_hint_wanted`].
        WindowKind::Quick | WindowKind::TrayHint => false,
        _ => o.is_some_and(|o| o.visible),
    };
    let lock = o.map(|o| o.lock).unwrap_or(Lock::Interactive);
    let shadow = match kind {
        WindowKind::Input => {
            if input_is_translucent(s) {
                WindowShadow::None
            } else {
                WindowShadow::Auto
            }
        }
        WindowKind::Settings | WindowKind::Script => WindowShadow::Auto,
        _ => WindowShadow::None,
    };
    Desired {
        visible,
        passthrough: kind != WindowKind::Input && lock == Lock::Locked,
        on_top: matches!(kind, WindowKind::Quick | WindowKind::TrayHint)
            || o.is_some_and(|o| o.always_on_top),
        resizable: matches!(
            kind,
            WindowKind::Input | WindowKind::Settings | WindowKind::Script
        ) || matches!(
            kind,
            WindowKind::History | WindowKind::Danmaku | WindowKind::Display | WindowKind::Lyrics
        ) && lock != Lock::Locked,
        shadow,
        size: size_of(kind, skin, s),
    }
}

/// Whether an already-open window should be forced back to `desired`'s size.
/// Ordinary windows and unlocked broadcast windows keep the user's size.
pub fn pins_size(kind: WindowKind, resizable: bool) -> bool {
    match kind {
        WindowKind::Input | WindowKind::Settings | WindowKind::Script => false,
        WindowKind::Display | WindowKind::Lyrics | WindowKind::History | WindowKind::Danmaku
            if resizable =>
        {
            false
        }
        _ => true,
    }
}

#[derive(Default)]
pub(super) struct Slot {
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

pub(super) struct CustomOverlaySlot {
    pub(super) window_id: WindowId,
    pub(super) slot: Slot,
}

pub struct WindowManager {
    pub(super) slots: HashMap<WindowKind, Slot>,
    pub(super) custom_slots: HashMap<String, CustomOverlaySlot>,
    pub(super) custom_by_window: HashMap<WindowId, String>,
    pub(super) next_custom_id: u64,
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
    focus_requests: Vec<WindowKind>,
}

impl Default for WindowManager {
    fn default() -> Self {
        Self {
            slots: HashMap::new(),
            custom_slots: HashMap::new(),
            custom_by_window: HashMap::new(),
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
    pub fn is_open(&self, kind: WindowKind) -> bool {
        self.slots.get(&kind).is_some_and(|s| s.ready)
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
        if !self.focus_requests.contains(&kind) {
            self.focus_requests.push(kind);
        }
    }

    pub fn take_focus_requests(&mut self) -> Vec<WindowKind> {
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

    /// Whether to ask for `kind`'s window: it is neither open nor asked for.
    /// Asking once more before it is ready would open it twice.
    pub fn should_open(&mut self, kind: WindowKind) -> bool {
        let slot = self.slots.entry(kind).or_default();
        let open = !slot.ready && !slot.opening;
        slot.opening = true;
        open
    }

    pub fn handle(&self, kind: WindowKind) -> Option<&WindowHandle> {
        self.slots.get(&kind).and_then(|s| s.handle.as_ref())
    }

    pub fn ready(&mut self, kind: WindowKind, handle: WindowHandle) {
        let slot = self.slots.entry(kind).or_default();
        slot.ready = true;
        slot.handle = Some(handle);
        slot.opening = false;
        slot.closing = false;
        slot.applied = None;
        slot.placed = false;
    }

    #[cfg(test)]
    pub(super) fn ready_for_test(&mut self, kind: WindowKind) {
        let slot = self.slots.entry(kind).or_default();
        slot.ready = true;
        slot.handle = None;
        slot.opening = false;
        slot.closing = false;
        slot.applied = None;
        slot.placed = false;
    }

    pub fn closed(&mut self, kind: WindowKind) {
        self.slots.remove(&kind);
        match kind {
            WindowKind::Settings => self.settings_wanted = false,
            WindowKind::TrayHint => self.tray_hint_wanted = false,
            WindowKind::Script => self.script_wanted = false,
            _ => {}
        }
    }

    pub fn frame(&self, kind: WindowKind) -> Option<Placement> {
        self.slots.get(&kind).and_then(|s| s.frame)
    }

    pub fn custom_id_for_window(&self, id: WindowId) -> Option<&str> {
        self.custom_by_window.get(&id).map(String::as_str)
    }

    pub fn window_id_for_custom(&self, custom_id: &str) -> Option<WindowId> {
        self.custom_slots.get(custom_id).map(|c| c.window_id)
    }

    pub fn custom_handle(&self, custom_id: &str) -> Option<&WindowHandle> {
        self.custom_slots
            .get(custom_id)
            .and_then(|c| c.slot.handle.as_ref())
    }

    pub fn custom_frame(&self, custom_id: &str) -> Option<Placement> {
        self.custom_slots.get(custom_id).and_then(|c| c.slot.frame)
    }

    pub fn custom_ready(&mut self, custom_id: &str, handle: WindowHandle) {
        if let Some(entry) = self.custom_slots.get_mut(custom_id) {
            entry.slot.ready = true;
            entry.slot.handle = Some(handle);
            entry.slot.opening = false;
            entry.slot.closing = false;
            entry.slot.applied = None;
            entry.slot.placed = false;
        }
    }

    #[cfg(test)]
    pub(super) fn custom_ready_for_test(&mut self, custom_id: &str) {
        if let Some(entry) = self.custom_slots.get_mut(custom_id) {
            entry.slot.ready = true;
            entry.slot.handle = None;
            entry.slot.opening = false;
            entry.slot.closing = false;
            entry.slot.applied = None;
            entry.slot.placed = false;
        }
    }

    pub fn custom_closed(&mut self, id: WindowId) {
        if let Some(custom_id) = self.custom_by_window.remove(&id) {
            self.custom_slots.remove(&custom_id);
        }
    }

    pub fn custom_moved(
        &mut self,
        custom_id: &str,
        position: Option<(f32, f32)>,
        size: (f32, f32),
    ) {
        let Some(entry) = self.custom_slots.get_mut(custom_id) else {
            return;
        };
        let prev = entry.slot.frame;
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
        entry.slot.frame = Some(frame);
        if entry.slot.placed && prev != Some(frame) && !self.monitors.is_empty() {
            let key = format!("custom.{custom_id}");
            self.geometry.remember(&self.monitors, &key, frame);
            self.geometry_dirty = true;
        }
    }

    pub(crate) fn record_custom_geometry(
        &mut self,
        custom_id: &str,
        geometry: nana_ui_platform::WindowGeometry,
    ) {
        self.custom_moved(custom_id, geometry.logical_position, geometry.logical_size);
    }

    /// Maximized and minimized input bounds must not replace its restored frame.
    pub(crate) fn record_geometry(
        &mut self,
        kind: WindowKind,
        geometry: nana_ui_platform::WindowGeometry,
    ) {
        if kind == WindowKind::Input
            && (geometry.maximized
                || geometry.logical_size.0 <= 0.0
                || geometry.logical_size.1 <= 0.0)
        {
            return;
        }
        self.moved(kind, geometry.logical_position, geometry.logical_size);
    }

    /// The window moved or resized (logical coordinates).
    pub fn moved(&mut self, kind: WindowKind, position: Option<(f32, f32)>, size: (f32, f32)) {
        let prev = self.slots.get(&kind).and_then(|s| s.frame);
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
        let slot = self.slots.entry(kind).or_default();
        slot.frame = Some(frame);
        if slot.placed
            && prev != Some(frame)
            && !matches!(
                kind,
                WindowKind::Settings | WindowKind::Quick | WindowKind::TrayHint
            )
            && !self.monitors.is_empty()
        {
            self.geometry.remember(&self.monitors, kind.key(), frame);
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

    /// Default spot: input bottom-centre of the primary work area, display
    /// above it, history at the right edge, Script beside Input.
    pub(super) fn default_place(&self, kind: WindowKind, size: (f32, f32)) -> Option<(f32, f32)> {
        if kind == WindowKind::Script {
            return self.place_companion(size);
        }
        let m = self
            .monitors
            .iter()
            .find(|m| m.primary)
            .or_else(|| self.monitors.first())?;
        let [x, y, w, h] = m.work_area;
        let (sw, sh) = (f64::from(size.0), f64::from(size.1));
        let margin = 24.0;
        let display_h = if kind == WindowKind::Display {
            sh
        } else {
            200.0
        };
        let stack_display_top = h - f64::from(INPUT_SIZE.1) - 3.0 * margin - display_h >= 0.0;
        let compact_margin = 16.0;
        let compact_edge = if w < 1320.0 { 0.0 } else { compact_margin };
        let (px, py) = match kind {
            WindowKind::Input => {
                if stack_display_top || f64::from(INPUT_SIZE.0) + compact_margin * 2.0 > w {
                    (x + (w - sw) / 2.0, y + h - sh - margin)
                } else {
                    // On shorter/high-DPI screens (e.g. 1080p@150%), offset Input
                    // to bottom-right while Display sits top-left so they never overlap.
                    (x + w - sw - compact_edge, y + h - sh - compact_margin)
                }
            }
            WindowKind::Display => {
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
            WindowKind::Lyrics => (x + (w - sw) / 2.0, y + margin),
            WindowKind::History => (x + w - sw - margin, y + (h - sh) / 2.0),
            WindowKind::Danmaku => (x + margin, y + (h - sh) / 2.0),
            WindowKind::Settings => (x + (w - sw) / 2.0, y + (h - sh) / 2.0),
            WindowKind::Quick => (x + (w - sw) / 2.0, y + h * 0.25),
            WindowKind::TrayHint => (x + w - sw - TRAY_HINT_MARGIN, y + h - sh - TRAY_HINT_MARGIN),
            WindowKind::Script => unreachable!("handled above"),
        };
        Some((px.max(x) as f32, py.max(y) as f32))
    }

    pub fn forget(&mut self, kind: WindowKind) {
        self.geometry.forget(kind.key());
        self.geometry_dirty = true;
        if let Some(slot) = self.slots.get_mut(&kind) {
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
        for entry in self.custom_slots.values_mut() {
            entry.slot.placed = false;
            entry.slot.applied = None;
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

        for kind in WindowKind::ALL {
            let eff_skin = if kind == WindowKind::Lyrics {
                lyrics_skin
            } else {
                skin
            };
            let mut d = desired(kind, eff_skin, settings, input_visible);
            d.size = own_size(kind, zoom(kind, settings, system_text)).unwrap_or_else(|| {
                kind.canvas().map_or_else(
                    || size_of(kind, eff_skin, settings),
                    |c| {
                        canvas::size_of_with_templates(
                            c,
                            eff_skin,
                            settings,
                            Some(external_templates),
                        )
                    },
                )
            });
            if kind == WindowKind::Danmaku && !settings.history.chat.separate {
                d.visible = false;
            }
            if kind == WindowKind::Quick {
                d.visible = quick_visible;
            }
            if kind == WindowKind::TrayHint {
                if !self.tray_hint_wanted {
                    if let Some(slot) = self.slots.get_mut(&kind)
                        && slot.ready
                        && !slot.closing
                    {
                        slot.closing = true;
                        out.push(WindowCommand::Close(kind.id()));
                    }
                    continue;
                }
                d.visible = true;
            }

            if kind == WindowKind::Script && !self.script_wanted {
                if let Some(slot) = self.slots.get_mut(&kind)
                    && slot.ready
                    && !slot.closing
                {
                    slot.closing = true;
                    out.push(WindowCommand::Close(kind.id()));
                }
                continue;
            }

            let lyrics_active = super::lyrics_active(settings);
            if kind == WindowKind::Lyrics && !lyrics_active {
                if let Some(slot) = self.slots.get_mut(&kind)
                    && slot.ready
                    && !slot.closing
                {
                    slot.closing = true;
                    out.push(WindowCommand::Close(kind.id()));
                }
                continue;
            }

            let wants_open = match kind {
                WindowKind::Input => false, // Primary window opens at startup.
                WindowKind::Display | WindowKind::History => input_open,
                WindowKind::Lyrics => input_open && lyrics_active,
                WindowKind::Danmaku => input_open && settings.history.chat.separate,
                WindowKind::Script => input_open && self.script_wanted,
                WindowKind::Quick => {
                    input_open
                        && (settings.general.input_presence == InputPresence::Summon
                            || quick_visible)
                }
                WindowKind::Settings => self.settings_wanted,
                WindowKind::TrayHint => input_open && monitors_known && self.tray_hint_wanted,
            };

            if wants_open && self.should_open(kind) {
                let desc = descriptor(kind, &kind.title(locale), skin, settings);
                out.push(WindowCommand::Open {
                    id: kind.id(),
                    settings: desc,
                });
            }

            let placement = self.geometry.restore(&self.monitors, kind.key());
            let default = self.default_place(kind, d.size);
            let Some(slot) = self.slots.get_mut(&kind) else {
                continue;
            };
            if !slot.ready {
                continue;
            }
            let handle = slot.handle.clone();
            let id = kind.id();
            let prev = slot.applied.clone();
            // The quick bar opens centred each time, wherever it was left.
            if kind == WindowKind::Quick && d.visible && !prev.as_ref().is_some_and(|p| p.visible) {
                slot.placed = false;
            }
            if !slot.placed && monitors_known {
                let min_size = minimum_size(kind, zoom(kind, settings, system_text));
                let (pos, size) = match (kind, placement) {
                    // Ordinary resizable windows restore their saved width & height too.
                    (WindowKind::Input, Some(p)) => {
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
                            self.geometry.remember(&self.monitors, kind.key(), migrated);
                            self.geometry_dirty = true;
                            ((x as f32, y as f32), size)
                        } else {
                            let size = ((p.w as f32).max(mw as f32), (p.h as f32).max(mh as f32));
                            ((p.x as f32, p.y as f32), size)
                        }
                    }
                    (WindowKind::Script, Some(p)) => {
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
                if let Some(slot) = self.slots.get_mut(&kind) {
                    slot.placed = true;
                    slot.frame = Some(Placement {
                        x: f64::from(pos.0),
                        y: f64::from(pos.1),
                        w: f64::from(size.0),
                        h: f64::from(size.1),
                    });
                }
            } else if prev.as_ref().is_some_and(|p| p.size != d.size)
                && prev.as_ref().is_some_and(|p| pins_size(kind, p.resizable))
                && let Some(f) = slot.frame
            {
                out.push(WindowCommand::SetBounds {
                    id,
                    position: (f.x as f32, f.y as f32),
                    size: d.size,
                });
            }
            let Some(slot) = self.slots.get_mut(&kind) else {
                continue;
            };
            if prev.as_ref().map(|p| p.passthrough) != Some(d.passthrough)
                && kind != WindowKind::Settings
            {
                out.push(WindowCommand::SetMousePassthrough {
                    id,
                    enabled: d.passthrough,
                });
            }
            if prev.as_ref().map(|p| p.on_top) != Some(d.on_top) && kind != WindowKind::Settings {
                out.push(WindowCommand::SetAlwaysOnTop {
                    id,
                    always_on_top: d.on_top,
                });
            }
            if kind == WindowKind::Input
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
                    window = kind.diag_code(),
                    visible = visible,
                    placed = slot.placed,
                    monitors_known = monitors_known,
                );
                if let Some(handle) = handle.as_ref() {
                    drop(handle.set_visible(visible));
                }
            }
            if focus_requests.contains(&kind) {
                out.push(WindowCommand::Focus(id));
            }
            slot.applied = Some(Desired { visible, ..d });
        }

        // Reconcile dynamic custom scene overlays (`overlays.custom`).
        let stale_custom: Vec<String> = self
            .custom_slots
            .keys()
            .filter(|id| !settings.overlays.custom.iter().any(|c| &c.id == *id))
            .cloned()
            .collect();
        for stale_id in stale_custom {
            let remove_now = if let Some(entry) = self.custom_slots.get_mut(&stale_id) {
                if entry.slot.ready && !entry.slot.closing {
                    entry.slot.closing = true;
                    out.push(WindowCommand::Close(entry.window_id));
                    false
                } else {
                    !entry.slot.opening && !entry.slot.ready
                }
            } else {
                false
            };
            if remove_now && let Some(entry) = self.custom_slots.remove(&stale_id) {
                self.custom_by_window.remove(&entry.window_id);
            }
        }

        for (idx, cfg) in settings.overlays.custom.iter().enumerate() {
            let eff_skin = custom_skins
                .get(&cfg.id)
                .map(|(s, _)| s.as_ref())
                .unwrap_or(skin);
            let default_size = cfg.overlay.size.map(|[w, h]| (w, h)).unwrap_or_else(|| {
                crate::canvas::resolve_overlay_template(
                    &cfg.template,
                    eff_skin,
                    Some(external_templates),
                    cfg.overlay.force_universal_template,
                )
                .map(|r| {
                    let pad = r.spec.overscan * 2.0;
                    (r.spec.default_size[0] + pad, r.spec.default_size[1] + pad)
                })
                .unwrap_or((420.0, 140.0))
            });
            let d = Desired {
                visible: cfg.overlay.visible,
                passthrough: cfg.overlay.lock == Lock::Locked,
                on_top: cfg.overlay.always_on_top,
                resizable: cfg.overlay.lock != Lock::Locked,
                shadow: WindowShadow::None,
                size: default_size,
            };

            if input_open && !self.custom_slots.contains_key(&cfg.id) {
                let window_id = WindowId(self.next_custom_id);
                self.next_custom_id = self.next_custom_id.wrapping_add(1);
                self.custom_by_window.insert(window_id, cfg.id.clone());
                self.custom_slots.insert(
                    cfg.id.clone(),
                    CustomOverlaySlot {
                        window_id,
                        slot: Slot {
                            opening: true,
                            ..Slot::default()
                        },
                    },
                );
                let title = if cfg.label.trim().is_empty() {
                    cfg.id.as_str()
                } else {
                    cfg.label.as_str()
                };
                out.push(WindowCommand::Open {
                    id: window_id,
                    settings: descriptor_custom(cfg, title, d.size),
                });
            }

            let geo_key = format!("custom.{}", cfg.id);
            let placement = self.geometry.restore(&self.monitors, &geo_key);
            let default_pos = self.custom_default_place(idx);
            let Some(entry) = self.custom_slots.get_mut(&cfg.id) else {
                continue;
            };
            if !entry.slot.ready {
                continue;
            }
            let window_id = entry.window_id;
            let handle = entry.slot.handle.clone();
            let prev = entry.slot.applied.clone();

            if !entry.slot.placed && monitors_known {
                let (pos, size) = match placement {
                    Some(p) => ((p.x as f32, p.y as f32), d.size),
                    None => (default_pos.unwrap_or((100.0, 100.0)), d.size),
                };
                out.push(WindowCommand::SetBounds {
                    id: window_id,
                    position: pos,
                    size,
                });
                entry.slot.placed = true;
                entry.slot.frame = Some(Placement {
                    x: f64::from(pos.0),
                    y: f64::from(pos.1),
                    w: f64::from(size.0),
                    h: f64::from(size.1),
                });
            } else if prev
                .as_ref()
                .is_some_and(|p| p.size != d.size && !p.resizable)
                && let Some(f) = entry.slot.frame
            {
                out.push(WindowCommand::SetBounds {
                    id: window_id,
                    position: (f.x as f32, f.y as f32),
                    size: d.size,
                });
            }

            if prev.as_ref().map(|p| p.passthrough) != Some(d.passthrough) {
                out.push(WindowCommand::SetMousePassthrough {
                    id: window_id,
                    enabled: d.passthrough,
                });
            }
            if prev.as_ref().map(|p| p.on_top) != Some(d.on_top) {
                out.push(WindowCommand::SetAlwaysOnTop {
                    id: window_id,
                    always_on_top: d.on_top,
                });
            }
            if prev.as_ref().map(|p| p.resizable) != Some(d.resizable)
                && let Some(handle) = handle.as_ref()
            {
                drop(handle.set_resizable(d.resizable));
            }
            let visible =
                d.visible && (entry.slot.placed || (!monitors_known && !self.waiting_for_displays));
            if prev.as_ref().map(|p| p.visible) != Some(visible)
                && let Some(handle) = handle.as_ref()
            {
                drop(handle.set_visible(visible));
            }
            entry.slot.applied = Some(Desired { visible, ..d });
        }

        out
    }
}
