//! The windows and how settings map onto them.
//!
//! Each frame of state changes computes the *desired* native state of every
//! window from the settings and the skin, then [`WindowManager::reconcile`]
//! issues only the commands that differ from what was last applied.

use std::collections::HashMap;

use nana_ui::runtime::{PopoverAlignment, PopoverPlacement};
use nana_ui::{
    MaterialEffect, PopupAnchor, PopupLightDismiss, WindowDescriptor, WindowHandle, WindowShadow,
};
use nana_ui_platform::host::WindowCommand;
use nana_ui_platform::{WindowId, WindowRole, WindowSurfacePreference};
use nanatype_frame::canvas::{self, Canvas};
pub use nanatype_frame::shell::{
    EDGE_SNAP_DISTANCE, configure_edge_snap, snap_rect_edges, tint_caption,
};
use nanatype_settings::{
    GeometryStore, InputPresence, Lock, MonitorInfo, OverlaySettings, Placement, Settings,
};
use nanatype_theme::Skin;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WindowKind {
    Input,
    Display,
    History,
    /// Viewer danmaku & events log shown when `history.chat.separate` is on.
    Danmaku,
    /// Independent frameless popup floating above/below Input.
    InputPopup,
    /// Companion script outline window.
    Script,
    Settings,
    /// The summon hotkey's one-line plain-text bar.
    Quick,
    /// System-tray guide in the bottom-right corner.
    TrayHint,
}

/// Height of the input window's compact authoring toolbar inside the composer card.
pub const TOOLBAR_H: f32 = 34.0;
pub const INPUT_SIZE: (f32, f32) = (440.0, 520.0);
pub const INPUT_ACTIONS_H: f32 = 36.0;
pub const INPUT_MIN: (f64, f64) = (360.0, 380.0);
/// Default logical size for `WindowKind::InputPopup` (tailored per panel on open/reconcile).
pub const INPUT_POPUP_SIZE: (f32, f32) = (460.0, 320.0);
/// Companion script outline window default and minimum size.
pub const SCRIPT_SIZE: (f32, f32) = (400.0, 520.0);
pub const SCRIPT_MIN: (f64, f64) = (320.0, 360.0);
/// The quick input bar: one line, no chrome.
pub const QUICK_SIZE: (f32, f32) = (640.0, 56.0);
/// The tray guide popup.
pub const TRAY_HINT_SIZE: (f32, f32) = (460.0, 164.0);
const TRAY_HINT_MARGIN: f64 = 16.0;
const COMPANION_GAP: f64 = 12.0;
/// Vertical gap between a trigger button and its anchored `InputPopup` window.
pub const POPUP_BUTTON_GAP: f64 = 6.0;
/// Smallest a broadcast window may be dragged to.
pub const OVERLAY_MIN: (f64, f64) = (160.0, 96.0);

/// Static metadata describing a [`WindowKind`] in one table.
#[derive(Debug, Clone, Copy)]
pub struct WindowMeta {
    pub id: WindowId,
    pub tag: &'static str,
    pub key: &'static str,
    pub title_key: &'static str,
    pub diag_code: u64,
    pub canvas: Option<Canvas>,
}

const INPUT_META: WindowMeta = WindowMeta {
    id: WindowId::PRIMARY,
    tag: "nt.input",
    key: "input",
    title_key: "window-input",
    diag_code: 0,
    canvas: None,
};
const DISPLAY_META: WindowMeta = WindowMeta {
    id: WindowId(2),
    tag: "nt.display",
    key: "display",
    title_key: "window-display",
    diag_code: 1,
    canvas: Some(Canvas::Display),
};
const HISTORY_META: WindowMeta = WindowMeta {
    id: WindowId(3),
    tag: "nt.history",
    key: "history",
    title_key: "window-history",
    diag_code: 3,
    canvas: Some(Canvas::History),
};
const DANMAKU_META: WindowMeta = WindowMeta {
    id: WindowId(14),
    tag: "nt.danmaku",
    key: "danmaku",
    title_key: "window-danmaku",
    diag_code: 12,
    canvas: Some(Canvas::Danmaku),
};
const INPUT_POPUP_META: WindowMeta = WindowMeta {
    id: WindowId(18),
    tag: "nt.input_popup",
    key: "input_popup",
    title_key: "window-input-popup",
    diag_code: 16,
    canvas: None,
};
const SCRIPT_META: WindowMeta = WindowMeta {
    id: WindowId(17),
    tag: "nt.script",
    key: "script",
    title_key: "window-script",
    diag_code: 15,
    canvas: None,
};
const SETTINGS_META: WindowMeta = WindowMeta {
    id: WindowId(4),
    tag: "nt.settings",
    key: "settings",
    title_key: "window-settings",
    diag_code: 4,
    canvas: None,
};
const QUICK_META: WindowMeta = WindowMeta {
    id: WindowId(7),
    tag: "nt.quick",
    key: "quick",
    title_key: "window-quick",
    diag_code: 5,
    canvas: None,
};
const TRAY_HINT_META: WindowMeta = WindowMeta {
    id: WindowId(15),
    tag: "nt.tray_hint",
    key: "tray_hint",
    title_key: "window-tray-hint",
    diag_code: 13,
    canvas: None,
};

impl WindowKind {
    pub const OVERLAYS: [Self; 4] = [Self::Input, Self::Display, Self::History, Self::Danmaku];

    pub const fn meta(self) -> WindowMeta {
        match self {
            Self::Input => INPUT_META,
            Self::Display => DISPLAY_META,
            Self::History => HISTORY_META,
            Self::Danmaku => DANMAKU_META,
            Self::InputPopup => INPUT_POPUP_META,
            Self::Script => SCRIPT_META,
            Self::Settings => SETTINGS_META,
            Self::Quick => QUICK_META,
            Self::TrayHint => TRAY_HINT_META,
        }
    }

    pub const fn id(self) -> WindowId {
        self.meta().id
    }

    /// Windows the app manages, in reconcile order.
    pub const ALL: [Self; 9] = [
        Self::Input,
        Self::Display,
        Self::History,
        Self::Danmaku,
        Self::InputPopup,
        Self::Script,
        Self::Settings,
        Self::Quick,
        Self::TrayHint,
    ];

    pub fn from_id(id: WindowId) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.id() == id)
    }

    pub const fn tag(self) -> &'static str {
        self.meta().tag
    }

    pub const fn key(self) -> &'static str {
        self.meta().key
    }

    pub const fn title_key(self) -> &'static str {
        self.meta().title_key
    }

    pub const fn diag_code(self) -> u64 {
        self.meta().diag_code
    }

    pub fn title(self, locale: nanatype_i18n::Locale) -> String {
        crate::ui::I18N.t_in(locale, self.title_key())
    }

    /// The canvas this window shows, for the broadcast windows the skin draws.
    pub const fn canvas(self) -> Option<Canvas> {
        self.meta().canvas
    }

    pub fn overlay(self, s: &Settings) -> Option<&OverlaySettings> {
        match self {
            Self::Input => Some(&s.overlays.input),
            Self::InputPopup | Self::Script | Self::Settings | Self::Quick | Self::TrayHint => {
                None
            }
            _ => self.canvas().map(|c| c.overlay(s)),
        }
    }

    pub fn overlay_mut(self, s: &mut Settings) -> Option<&mut OverlaySettings> {
        match self {
            Self::Input => Some(&mut s.overlays.input),
            Self::Display => Some(&mut s.overlays.display),
            Self::History => Some(&mut s.overlays.history),
            Self::Danmaku => Some(&mut s.overlays.danmaku),
            Self::InputPopup | Self::Script | Self::Settings | Self::Quick | Self::TrayHint => {
                None
            }
        }
    }

    pub fn saved_size(self, s: &Settings) -> Option<[f32; 2]> {
        match (self, s.skin.personalizations.get(&s.skin.id)) {
            (Self::Display, Some(p)) => p.display.size,
            (Self::History, Some(p)) => p.history.size,
            _ => self.overlay(s).and_then(|o| o.size),
        }
    }

    /// Dragging a personalized window must not change the legacy baseline of other skins.
    pub(crate) fn remember_size(
        self,
        s: &mut Settings,
        size: [f32; 2],
        legacy: Option<nanatype_settings::SkinPersonalization>,
    ) {
        if matches!(self, Self::Display | Self::History) {
            if let Some(legacy) = legacy {
                s.skin
                    .personalizations
                    .entry(s.skin.id.clone())
                    .or_insert(legacy);
            }
            if let Some(p) = s.skin.personalizations.get_mut(&s.skin.id) {
                match self {
                    Self::Display => p.display.size = Some(size),
                    _ => p.history.size = Some(size),
                }
                return;
            }
        }
        if let Some(o) = self.overlay_mut(s) {
            o.size = Some(size);
        }
    }

    pub(crate) fn clear_saved_size(self, s: &mut Settings) {
        if matches!(self, Self::Display | Self::History)
            && let Some(p) = s.skin.personalizations.get_mut(&s.skin.id)
        {
            match self {
                Self::Display => p.display.size = None,
                _ => p.history.size = None,
            }
            return;
        }
        if let Some(o) = self.overlay_mut(s) {
            o.size = None;
        }
    }

    pub fn material(self) -> MaterialEffect {
        match self {
            Self::Input | Self::Settings | Self::Script => MaterialEffect::Solid,
            Self::Quick | Self::TrayHint | Self::InputPopup if debug_opaque() => {
                MaterialEffect::Solid
            }
            Self::Quick | Self::TrayHint | Self::InputPopup => MaterialEffect::Transparent,
            _ if debug_opaque() => MaterialEffect::Solid,
            _ => MaterialEffect::Transparent,
        }
    }

    /// Dynamic surface material taking settings (e.g. Input window opacity) into account.
    pub fn material_for(self, s: &Settings) -> MaterialEffect {
        if self == Self::Input && input_is_translucent(s) {
            MaterialEffect::Transparent
        } else {
            self.material()
        }
    }
}

/// Whether the main Input window should use a translucent composition surface.
pub fn input_is_translucent(s: &Settings) -> bool {
    !debug_opaque() && s.general.input_opacity < 1.0 - 1e-4
}

/// Development aid: `NANATYPE_OPAQUE=1` paints overlays on a solid
/// background so a screen grab of their rectangle shows only NanaType.
pub fn debug_opaque() -> bool {
    cfg!(debug_assertions) && std::env::var_os("NANATYPE_OPAQUE").is_some()
}

/// The settings window's size as designed, and the smallest it may be.
const SETTINGS_SIZE: (f32, f32) = (920.0, 660.0);
const SETTINGS_MIN: (f64, f64) = (720.0, 480.0);

/// How much `kind` zooms its whole content: the UI scale for the app's own
/// windows (`system_text` is the system's text size, where it has one),
/// none for the broadcast windows, whose picture is the skin's.
pub fn zoom(kind: WindowKind, s: &Settings, system_text: Option<f32>) -> f32 {
    match kind.canvas() {
        Some(_) => 1.0,
        None => s.accessibility.zoom(system_text),
    }
}

/// The smallest the app's own windows may be at `zoom`: as designed, zoomed,
/// so their content is never laid out smaller than it was made for.
/// Broadcast windows have no minimum here.
pub fn minimum_size(kind: WindowKind, zoom: f32) -> Option<(f64, f64)> {
    let base = match kind {
        WindowKind::Input => INPUT_MIN,
        WindowKind::InputPopup => OVERLAY_MIN,
        WindowKind::Script => SCRIPT_MIN,
        WindowKind::Settings => SETTINGS_MIN,
        WindowKind::Quick => (f64::from(QUICK_SIZE.0), f64::from(QUICK_SIZE.1)),
        WindowKind::TrayHint => (f64::from(TRAY_HINT_SIZE.0), f64::from(TRAY_HINT_SIZE.1)),
        _ => return None,
    };
    let zoom = f64::from(zoom);
    Some(((base.0 * zoom).round(), (base.1 * zoom).round()))
}

/// The size an app's own window opens at, at `zoom`; `None` for broadcast
/// windows.
pub fn own_size(kind: WindowKind, zoom: f32) -> Option<(f32, f32)> {
    let size = match kind {
        WindowKind::Input => INPUT_SIZE,
        WindowKind::InputPopup => (
            (f64::from(INPUT_POPUP_SIZE.0) * f64::from(zoom)).round() as f32,
            (f64::from(INPUT_POPUP_SIZE.1) * f64::from(zoom)).round() as f32,
        ),
        WindowKind::Script => SCRIPT_SIZE,
        WindowKind::Settings => SETTINGS_SIZE,
        WindowKind::Quick => QUICK_SIZE,
        WindowKind::TrayHint => TRAY_HINT_SIZE,
        _ => return None,
    };
    let (w, h) = minimum_size(kind, zoom)?;
    Some((size.0.max(w as f32), size.1.max(h as f32)))
}

/// Logical size of a window for the current skin and settings.
pub fn size_of(kind: WindowKind, skin: &Skin, s: &Settings) -> (f32, f32) {
    own_size(kind, zoom(kind, s, None))
        .unwrap_or_else(|| canvas::size_of(kind.canvas().expect("broadcast window"), skin, s))
}

/// The app icon for window title bars and the taskbar.
pub fn icon() -> Option<nana_ui_platform::WindowIcon> {
    static ICON: std::sync::OnceLock<Option<(Vec<u8>, u32, u32)>> = std::sync::OnceLock::new();
    let (rgba, w, h) = ICON
        .get_or_init(|| {
            let img = image::load_from_memory(include_bytes!("../assets/tray-64.png"))
                .ok()?
                .into_rgba8();
            let (w, h) = img.dimensions();
            Some((img.into_raw(), w, h))
        })
        .clone()?;
    nana_ui_platform::WindowIcon::from_rgba(rgba, w, h).ok()
}

fn is_top_bar_panel(panel: crate::ui::InputPopupPanel) -> bool {
    use crate::ui::InputPopupPanel as P;
    matches!(panel, P::Output | P::Appearance | P::QuickSettings | P::Playbook)
}

/// Where the popup hangs from Input: directly above (composer card triggers) or
/// below (top title-bar triggers) the trigger button, clamped horizontally inside
/// Input's bounds; the host flips it when there is no room on that side and
/// keeps it within the monitor work area. Falls back to anchoring against Input
/// itself if the button rect is unavailable.
pub fn popup_anchor(
    panel: crate::ui::InputPopupPanel,
    button: Option<([f32; 4], f32)>,
) -> PopupAnchor {
    let side = if is_top_bar_panel(panel) {
        PopoverPlacement::Bottom
    } else {
        PopoverPlacement::Top
    };
    if let Some(([bx, by, bw, bh], input_w)) = button
        && input_w > 0.0
        && bw > 0.0
        && bh > 0.0
    {
        let popup_w = panel.size().0.min(input_w).max(1.0);
        let x = (bx + (bw - popup_w) * 0.5).clamp(0.0, (input_w - popup_w).max(0.0));
        return PopupAnchor::owner_content(x, by, popup_w, bh)
            .side(side)
            .align(PopoverAlignment::Start)
            .gap(POPUP_BUTTON_GAP)
            .margin(0.0)
            .light_dismiss(PopupLightDismiss::Close);
    }
    use crate::ui::InputPopupPanel as P;
    let align = match panel {
        P::Output | P::Appearance | P::QuickSettings | P::Playbook | P::Mode | P::Character => {
            PopoverAlignment::End
        }
        P::Color
        | P::Size
        | P::Font
        | P::Align
        | P::Stroke
        | P::Ruby
        | P::MoreTools
        | P::CheatSheet => PopoverAlignment::Center,
        _ => PopoverAlignment::Start,
    };
    PopupAnchor::owner()
        .side(side)
        .align(align)
        .light_dismiss(PopupLightDismiss::Close)
}

pub fn descriptor(kind: WindowKind, title: &str, skin: &Skin, s: &Settings) -> WindowDescriptor {
    let (w, h) = size_of(kind, skin, s);
    let mut d = WindowDescriptor::new(title).initial_size(f64::from(w), f64::from(h));
    d.tag = Some(kind.tag().into());
    d.icon = icon();
    match kind {
        WindowKind::Input => {
            d.minimum_size = minimum_size(kind, zoom(kind, s, None)).unwrap_or(INPUT_MIN);
            d.system_caption = false;
            d.resizable = true;
            d.focus_on_show = true;
            d.always_on_top = s.overlays.input.always_on_top;
            d.constrain_to_work_area = true;
            d.role = WindowRole::Main;
            // Composition target keeps live switching between Solid (100% opacity)
            // and Transparent (<100% opacity) smooth without recreating the window.
            d.surface = WindowSurfacePreference::Composition;
            // Restore the frame before showing it, like the chat panel.
            d.visible = false;
        }
        WindowKind::Script => {
            d.minimum_size = minimum_size(kind, zoom(kind, s, None)).unwrap_or(SCRIPT_MIN);
            d.constrain_to_work_area = true;
            d.system_caption = false;
            d.resizable = true;
            d.visible = false;
            d.focus_on_show = true;
            d.role = WindowRole::Main;
        }
        WindowKind::InputPopup => {
            // Hung from Input by the anchor `reconcile` gives it: the host
            // places it, moves it with Input and closes it when the focus
            // leaves the two of them.
            d.parent = Some(WindowKind::Input.id());
            d.minimum_size = OVERLAY_MIN;
            d.system_caption = false;
            d.resizable = false;
            d.skip_taskbar = true;
            d.always_on_top = true;
            d.focus_on_show = false;
            d.role = WindowRole::Tool;
            d.visible = false;
            d.transparent = !debug_opaque();
            d.shadow = nana_ui::WindowShadow::None;
        }
        WindowKind::Settings => {
            d.minimum_size = minimum_size(kind, zoom(kind, s, None)).unwrap_or(SETTINGS_MIN);
            // A large UI scale can ask for more than a small screen has.
            d.constrain_to_work_area = true;
            d.system_caption = true;
            d.resizable = true;
            d.visible = true;
            d.focus_on_show = true;
            d.role = WindowRole::Main;
        }
        WindowKind::Quick => {
            d.system_caption = false;
            d.resizable = false;
            d.minimum_size = (f64::from(w), f64::from(h));
            d.skip_taskbar = true;
            d.always_on_top = true;
            d.focus_on_show = true;
            d.role = WindowRole::Tool;
            // Centred before it is shown, on every summon.
            d.visible = false;
            d.transparent = !debug_opaque();
            // Transparent windows otherwise get a dark companion shadow.
            d.shadow = nana_ui::WindowShadow::None;
        }
        WindowKind::TrayHint => {
            d.system_caption = false;
            d.resizable = false;
            d.minimum_size = (f64::from(w), f64::from(h));
            d.skip_taskbar = true;
            d.always_on_top = true;
            d.focus_on_show = false;
            d.role = WindowRole::Tool;
            d.visible = false;
            d.transparent = !debug_opaque();
            d.shadow = nana_ui::WindowShadow::None;
        }
        _ => {
            d.transparent = !debug_opaque();
            d.shadow = nana_ui::WindowShadow::None;
            d.always_on_top = kind.overlay(s).is_some_and(|o| o.always_on_top);
            d.skip_taskbar = true;
            d.role = WindowRole::Tool;
            d.focus_on_show = kind == WindowKind::Input;
            d.constrain_to_work_area = true;
            d.resizable = kind.overlay(s).is_some_and(|o| o.lock != Lock::Locked);
            d.system_caption = false;
            // The descriptor default (760×520) is clamped down to whatever
            // size the window opens at, which freezes a broadcast window
            // there. A small floor still stops a resize from collapsing it.
            if matches!(
                kind,
                WindowKind::Display | WindowKind::History | WindowKind::Danmaku
            ) {
                d.minimum_size = OVERLAY_MIN;
            }
            // Shown once placed, so nothing flashes at the default origin.
            d.visible = false;
        }
    }
    d
}

/// Quick input bar visibility, focus request, and native handle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuickBarState {
    Hidden { hwnd: isize },
    Visible { focus: bool, hwnd: isize },
}

impl Default for QuickBarState {
    fn default() -> Self {
        Self::Hidden { hwnd: 0 }
    }
}

impl QuickBarState {
    pub fn is_visible(self) -> bool {
        matches!(self, Self::Visible { .. })
    }

    pub fn hwnd(self) -> isize {
        match self {
            Self::Hidden { hwnd } | Self::Visible { hwnd, .. } => hwnd,
        }
    }

    pub fn set_hwnd(&mut self, next: isize) {
        match self {
            Self::Hidden { hwnd } | Self::Visible { hwnd, .. } => *hwnd = next,
        }
    }

    pub fn show(&mut self) {
        *self = Self::Visible {
            focus: true,
            hwnd: self.hwnd(),
        };
    }

    pub fn hide(&mut self) {
        *self = Self::Hidden { hwnd: self.hwnd() };
    }

    pub fn take_focus(&mut self) -> bool {
        if let Self::Visible { focus, .. } = self
            && *focus
        {
            *focus = false;
            true
        } else {
            false
        }
    }

    pub fn closed(&mut self) {
        *self = Self::Hidden { hwnd: 0 };
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Desired {
    pub visible: bool,
    pub passthrough: bool,
    pub on_top: bool,
    pub resizable: bool,
    pub shadow: WindowShadow,
    pub size: (f32, f32),
}

/// Declarative per-window target state for [`WindowManager::reconcile`].
pub struct WindowSpec {
    pub open: bool,
    pub focus: bool,
    pub desired: Desired,
}

/// Apply an explicit show/hide action while preserving summon-mode preference.
pub(crate) fn set_input_visibility(s: &mut Settings, summoned: &mut bool, visible: bool) {
    *summoned = visible;
    if visible || s.general.input_presence == InputPresence::Resident {
        s.overlays.input.visible = visible;
    }
}

pub fn desired(kind: WindowKind, skin: &Skin, s: &Settings, input_summoned: bool) -> Desired {
    let o = kind.overlay(s);
    let visible = match kind {
        WindowKind::Input => {
            s.overlays.input.visible
                && (s.general.input_presence == InputPresence::Resident || input_summoned)
        }
        WindowKind::Settings | WindowKind::Script | WindowKind::InputPopup => true,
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
        on_top: matches!(
            kind,
            WindowKind::Quick | WindowKind::TrayHint | WindowKind::InputPopup
        ) || o.is_some_and(|o| o.always_on_top),
        resizable: matches!(
            kind,
            WindowKind::Input | WindowKind::Settings | WindowKind::Script
        ) || matches!(
            kind,
            WindowKind::History | WindowKind::Danmaku | WindowKind::Display
        ) && lock != Lock::Locked,
        shadow,
        size: size_of(kind, skin, s),
    }
}

/// Whether an already-open window should be forced back to `desired`'s size.
/// Ordinary windows and unlocked broadcast windows keep the user's size.
pub fn pins_size(kind: WindowKind, resizable: bool) -> bool {
    match kind {
        WindowKind::Input | WindowKind::Settings | WindowKind::Script | WindowKind::InputPopup => {
            false
        }
        WindowKind::Display | WindowKind::History | WindowKind::Danmaku if resizable => false,
        _ => true,
    }
}

#[derive(Default)]
struct Slot {
    /// An open was asked for and the window is not ready yet.
    opening: bool,
    ready: bool,
    closing: bool,
    handle: Option<WindowHandle>,
    applied: Option<Desired>,
    /// Logical top-left and size last reported by the window.
    frame: Option<Placement>,
    placed: bool,
}

#[derive(Default)]
pub struct WindowManager {
    slots: HashMap<WindowKind, Slot>,
    pub monitors: Vec<MonitorInfo>,
    pub geometry: GeometryStore,
    pub geometry_dirty: bool,
    /// Declarative open/focus intent for windows opened on demand (`Settings`).
    settings_wanted: bool,
    /// Active floating panel requested for `WindowKind::InputPopup`.
    input_popup: crate::ui::InputPopupPanel,
    /// Trigger `(button_rect, input_width)` used to anchor `WindowKind::InputPopup` inside `Input`.
    input_popup_anchor: Option<([f32; 4], f32)>,
    /// The panel, size and anchor `WindowKind::InputPopup` was last applied with.
    applied_popup: Option<(crate::ui::InputPopupPanel, (f32, f32), PopupAnchor)>,
    /// Companion script outline window open intent.
    pub script_wanted: bool,
    /// System-tray guide popup visibility.
    tray_hint_wanted: bool,
    /// Temporary extra height requested for `WindowKind::Input` upper live chat pane.
    input_extra_height: f32,
    /// Extra height currently applied to `WindowKind::Input`.
    applied_input_extra: f32,
    /// Saved compact frame of `WindowKind::Input` before upward chat expansion.
    input_base_frame: Option<Placement>,
    /// Last expanded bounds emitted for `WindowKind::Input` to filter echo moves/resizes.
    applied_input_bounds: Option<Placement>,
    /// Monotonic counter for debounced non-Windows edge-snap timers.
    input_snap_epoch: u64,
    /// Last snapped `(x, y)` position to avoid re-triggering on echo `Moved` events.
    last_snapped_input: Option<(f64, f64)>,
    focus_requests: Vec<WindowKind>,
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

fn approx_eq_frame(a: Placement, b: Placement) -> bool {
    (a.x - b.x).abs() <= 1.5
        && (a.y - b.y).abs() <= 1.5
        && (a.w - b.w).abs() <= 1.5
        && (a.h - b.h).abs() <= 1.5
}

fn overlaps(a: Placement, b: Placement) -> bool {
    a.x < b.x + b.w && a.x + a.w > b.x && a.y < b.y + b.h && a.y + a.h > b.y
}

fn expanded_input_frame(base: Placement, extra: f32, monitors: &[MonitorInfo]) -> Placement {
    let mut target_h = base.h + f64::from(extra);
    let mut target_y = base.y - f64::from(extra);
    if let Some(m) = nanatype_settings::monitor_for(monitors, base)
        .or_else(|| monitors.iter().find(|m| m.primary))
        .or_else(|| monitors.first())
    {
        let [_, my, _, mh] = m.work_area;
        target_h = target_h.min(mh.max(1.0));
        let bottom = (base.y + base.h).min(my + mh);
        target_y = (bottom - target_h).max(my);
    }
    Placement {
        x: base.x,
        y: target_y,
        w: base.w,
        h: target_h,
    }
}

impl WindowManager {
    pub fn is_open(&self, kind: WindowKind) -> bool {
        self.slots.get(&kind).is_some_and(|s| s.ready)
    }

    pub fn set_input_popup(&mut self, panel: crate::ui::InputPopupPanel) {
        self.input_popup = panel;
        if !panel.is_open() {
            self.input_popup_anchor = None;
        }
    }

    pub fn input_popup(&self) -> crate::ui::InputPopupPanel {
        self.input_popup
    }

    pub fn set_input_popup_anchor(&mut self, anchor: Option<([f32; 4], f32)>) {
        self.input_popup_anchor = anchor;
    }

    pub fn input_popup_anchor(&self) -> Option<([f32; 4], f32)> {
        self.input_popup_anchor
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

    pub fn is_script_open(&self) -> bool {
        self.is_open(WindowKind::Script)
    }

    pub fn set_input_extra_height(&mut self, extra: f32) {
        self.input_extra_height = if extra.is_finite() && extra > 0.0 {
            extra
        } else {
            0.0
        };
    }

    pub fn input_extra_height(&self) -> f32 {
        self.input_extra_height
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

    pub fn tray_hint_wanted(&self) -> bool {
        self.tray_hint_wanted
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
    fn ready_for_test(&mut self, kind: WindowKind) {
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
            WindowKind::InputPopup => self.applied_popup = None,
            WindowKind::Script => self.script_wanted = false,
            WindowKind::Input => {
                self.applied_input_extra = 0.0;
                self.applied_input_bounds = None;
                self.input_base_frame = None;
            }
            _ => {}
        }
    }

    pub fn frame(&self, kind: WindowKind) -> Option<Placement> {
        self.slots.get(&kind).and_then(|s| s.frame)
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
        if kind == WindowKind::Input && self.applied_input_extra > 0.0 {
            let slot = self.slots.entry(kind).or_default();
            slot.frame = Some(frame);
            if self
                .applied_input_bounds
                .is_some_and(|exp| approx_eq_frame(exp, frame))
            {
                return;
            }
            if let (Some(base), Some(exp)) =
                (self.input_base_frame.as_mut(), self.applied_input_bounds)
            {
                let dx = frame.x - exp.x;
                let dy_bottom = (frame.y + frame.h) - (exp.y + exp.h);
                let dw = frame.w - exp.w;
                if dx.abs() <= 0.5 && dy_bottom.abs() <= 0.5 && dw.abs() <= 0.5 {
                    return;
                }
                base.x += dx;
                base.y += dy_bottom;
                base.w = (base.w + dw).max(INPUT_MIN.0);
                self.applied_input_bounds = Some(frame);
                if slot.placed && !self.monitors.is_empty() {
                    let compact = *base;
                    self.geometry.remember(&self.monitors, kind.key(), compact);
                    self.geometry_dirty = true;
                }
            }
            return;
        }
        let slot = self.slots.entry(kind).or_default();
        slot.frame = Some(frame);
        if kind == WindowKind::Input && slot.placed {
            self.input_base_frame = Some(frame);
        }
        if slot.placed
            && prev != Some(frame)
            && !matches!(
                kind,
                WindowKind::Settings
                    | WindowKind::Quick
                    | WindowKind::TrayHint
                    | WindowKind::InputPopup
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
            .input_base_frame
            .or_else(|| self.frame(WindowKind::Input))
            .or_else(|| self.geometry.restore(&self.monitors, WindowKind::Input.key()))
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
    fn default_place(&self, kind: WindowKind, size: (f32, f32)) -> Option<(f32, f32)> {
        if kind == WindowKind::Script {
            return self.place_companion(size);
        }
        // The host places the popup, against Input.
        if kind == WindowKind::InputPopup {
            return None;
        }
        let m = self
            .monitors
            .iter()
            .find(|m| m.primary)
            .or_else(|| self.monitors.first())?;
        let [x, y, w, h] = m.work_area;
        let (sw, sh) = (f64::from(size.0), f64::from(size.1));
        let margin = 24.0;
        let (px, py) = match kind {
            WindowKind::Input => (x + (w - sw) / 2.0, y + h - sh - margin),
            WindowKind::Display => (x + (w - sw) / 2.0, y + h * 0.55 - sh / 2.0),
            WindowKind::History => (x + w - sw - margin, y + (h - sh) / 2.0),
            WindowKind::Danmaku => (x + margin, y + (h - sh) / 2.0),
            WindowKind::Settings => (x + (w - sw) / 2.0, y + (h - sh) / 2.0),
            WindowKind::Quick => (x + (w - sw) / 2.0, y + h * 0.25),
            WindowKind::TrayHint => (x + w - sw - TRAY_HINT_MARGIN, y + h - sh - TRAY_HINT_MARGIN),
            WindowKind::InputPopup | WindowKind::Script => unreachable!("handled above"),
        };
        Some((px.max(x) as f32, py.max(y) as f32))
    }

    pub fn forget(&mut self, kind: WindowKind) {
        self.geometry.forget(kind.key());
        self.geometry_dirty = true;
        if kind == WindowKind::Input {
            self.input_base_frame = None;
            self.applied_input_extra = 0.0;
            self.applied_input_bounds = None;
        }
        if let Some(slot) = self.slots.get_mut(&kind) {
            slot.placed = false;
            slot.applied = None;
        }
    }

    /// Take window positions from an imported file: every window is placed
    /// again from them.
    pub fn replace_geometry(&mut self, geometry: GeometryStore) {
        self.geometry = geometry;
        self.geometry_dirty = true;
        self.input_base_frame = None;
        self.applied_input_extra = 0.0;
        self.applied_input_bounds = None;
        for slot in self.slots.values_mut() {
            slot.placed = false;
            slot.applied = None;
        }
    }

    /// Declaratively reconcile every managed window: open missing windows whose
    /// `spec.open` is true (once `WindowKind::Input` is open), apply bounds /
    /// passthrough / topmost / resizable / visibility / focus, and return the
    /// resulting platform commands.
    pub fn reconcile(
        &mut self,
        skin: &Skin,
        settings: &Settings,
        locale: nanatype_i18n::Locale,
        system_text: Option<f32>,
        input_summoned: bool,
        quick_visible: bool,
    ) -> Vec<WindowCommand> {
        let mut out = Vec::new();
        let monitors_known = !self.monitors.is_empty();
        let input_open = self.is_open(WindowKind::Input);
        let input_visible =
            input_open && desired(WindowKind::Input, skin, settings, input_summoned).visible;
        let focus_requests = self.take_focus_requests();

        for kind in WindowKind::ALL {
            let mut d = desired(kind, skin, settings, input_summoned);
            d.size = if kind == WindowKind::InputPopup {
                let (w, h) = self.input_popup.size();
                let w = self.input_popup_anchor.map_or(w, |(_, iw)| w.min(iw).max(1.0));
                let z = zoom(kind, settings, system_text);
                ((w * z).floor().max(1.0), (h * z).round().max(1.0))
            } else {
                own_size(kind, zoom(kind, settings, system_text))
                    .unwrap_or_else(|| size_of(kind, skin, settings))
            };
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

            if (kind == WindowKind::InputPopup && (!input_visible || !self.input_popup.is_open()))
                || (kind == WindowKind::Script && !self.script_wanted)
            {
                if kind == WindowKind::InputPopup {
                    self.applied_popup = None;
                }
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
                WindowKind::Danmaku => input_open && settings.history.chat.separate,
                WindowKind::InputPopup => {
                    input_visible && monitors_known && self.input_popup.is_open()
                }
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
                let mut desc = descriptor(kind, &kind.title(locale), skin, settings);
                if kind == WindowKind::InputPopup {
                    let anchor = popup_anchor(self.input_popup, self.input_popup_anchor);
                    desc = desc.initial_size(f64::from(d.size.0), f64::from(d.size.1));
                    desc.anchor = Some(anchor);
                    self.applied_popup = Some((self.input_popup, d.size, anchor));
                }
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
            if kind == WindowKind::InputPopup {
                // The host places the popup against the trigger button (or Input)
                // and keeps it there.
                slot.placed = true;
                let anchor = popup_anchor(self.input_popup, self.input_popup_anchor);
                let wanted = (self.input_popup, d.size, anchor);
                if self.applied_popup != Some(wanted) {
                    out.push(WindowCommand::SetPopupAnchor {
                        id,
                        anchor: Some(anchor),
                    });
                    if let Some(handle) = handle.as_ref() {
                        drop(handle.set_size((f64::from(d.size.0), f64::from(d.size.1))));
                    }
                    self.applied_popup = Some(wanted);
                }
            } else if !slot.placed && monitors_known {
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
                            let size = (
                                (p.w as f32).max(mw as f32),
                                (p.h as f32).max(mh as f32),
                            );
                            ((p.x as f32, p.y as f32), size)
                        }
                    }
                    (WindowKind::Script, Some(p)) => {
                        let (mw, mh) = min_size.unwrap_or(SCRIPT_MIN);
                        let size = (
                            (p.w as f32).max(mw as f32),
                            (p.h as f32).max(mh as f32),
                        );
                        ((p.x as f32, p.y as f32), size)
                    }
                    (_, Some(p)) => ((p.x as f32, p.y as f32), d.size),
                    (_, None) => (default.unwrap_or((100.0, 100.0)), d.size),
                };
                if kind == WindowKind::Input {
                    let base = Placement {
                        x: f64::from(pos.0),
                        y: f64::from(pos.1),
                        w: f64::from(size.0),
                        h: f64::from(size.1),
                    };
                    self.input_base_frame = Some(base);
                    if self.input_extra_height > 0.0 {
                        let expanded =
                            expanded_input_frame(base, self.input_extra_height, &self.monitors);
                        self.applied_input_extra = self.input_extra_height;
                        self.applied_input_bounds = Some(expanded);
                        out.push(WindowCommand::SetBounds {
                            id,
                            position: (expanded.x as f32, expanded.y as f32),
                            size: (expanded.w as f32, expanded.h as f32),
                        });
                    } else {
                        self.applied_input_extra = 0.0;
                        self.applied_input_bounds = None;
                        out.push(WindowCommand::SetBounds {
                            id,
                            position: pos,
                            size,
                        });
                    }
                } else {
                    out.push(WindowCommand::SetBounds {
                        id,
                        position: pos,
                        size,
                    });
                }
                if let Some(slot) = self.slots.get_mut(&kind) {
                    slot.placed = true;
                }
            } else if kind == WindowKind::Input
                && (self.input_extra_height - self.applied_input_extra).abs() > 0.5
            {
                let base = self.input_base_frame.or(slot.frame);
                if let Some(base) = base {
                    if self.input_base_frame.is_none() {
                        self.input_base_frame = Some(base);
                    }
                    if self.input_extra_height > 0.0 {
                        let expanded =
                            expanded_input_frame(base, self.input_extra_height, &self.monitors);
                        self.applied_input_extra = self.input_extra_height;
                        self.applied_input_bounds = Some(expanded);
                        out.push(WindowCommand::SetBounds {
                            id,
                            position: (expanded.x as f32, expanded.y as f32),
                            size: (expanded.w as f32, expanded.h as f32),
                        });
                    } else {
                        self.applied_input_extra = 0.0;
                        self.applied_input_bounds = None;
                        out.push(WindowCommand::SetBounds {
                            id,
                            position: (base.x as f32, base.y as f32),
                            size: (base.w as f32, base.h as f32),
                        });
                    }
                }
            } else if prev.as_ref().is_some_and(|p| p.size != d.size)
                && prev.as_ref().is_some_and(|p| pins_size(kind, p.resizable))
                && let Some(f) = slot.frame
            {
                out.push(WindowCommand::SetBounds {
                    id,
                    position: (
                        f.x as f32,
                        if kind == WindowKind::Input {
                            f.y as f32 + f.h as f32 - d.size.1
                        } else {
                            f.y as f32
                        },
                    ),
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
            let visible = d.visible && (slot.placed || !monitors_known);
            if prev.as_ref().map(|p| p.visible) != Some(visible) {
                nanatype_diag::event!(
                    crate::diag::WINDOW_VISIBILITY,
                    window = crate::diag::window(kind),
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
        out
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn dragging_and_resetting_one_skin_preserve_other_skins_legacy_geometry() {
        let skin = skin();
        let mut settings = Settings::default();
        settings.overlays.display.size = Some([900.0, 200.0]);
        let active = settings.skin.id.clone();
        WindowKind::Display.remember_size(&mut settings, [300.0, 160.0], Some(Default::default()));
        assert_eq!(
            size_of(WindowKind::Display, &skin, &settings),
            (300.0, 160.0)
        );
        assert_eq!(settings.overlays.display.size, Some([900.0, 200.0]));
        settings.skin.id = "other".into();
        assert_eq!(
            size_of(WindowKind::Display, &skin, &settings),
            (900.0, 200.0)
        );
        settings.skin.id = active;
        WindowKind::Display.clear_saved_size(&mut settings);
        assert_eq!(
            settings.skin.personalizations[&settings.skin.id]
                .display
                .size,
            None
        );
        assert_eq!(settings.overlays.display.size, Some([900.0, 200.0]));
    }

    #[test]
    fn saved_sizes_follow_the_selected_skin() {
        let skin = skin();
        let mut s = Settings::default();
        s.overlays.display.size = Some([900.0, 200.0]);
        let mut p = nanatype_settings::SkinPersonalization::default();
        p.display.size = Some([160.0, 96.0]);
        p.history.size = Some([300.0, 500.0]);
        s.skin.personalizations.insert(s.skin.id.clone(), p);
        assert_eq!(size_of(WindowKind::Display, &skin, &s), (160.0, 96.0));
        assert_eq!(size_of(WindowKind::History, &skin, &s), (300.0, 500.0));
        s.skin.id = "other".into();
        assert_eq!(size_of(WindowKind::Display, &skin, &s), (900.0, 200.0));
    }

    use super::*;

    fn skin() -> Skin {
        nanatype_theme::SkinRegistry::new(None, "1.0.0")
            .load("nanatype.halo")
            .unwrap()
            .skin
            .as_ref()
            .clone()
    }

    #[test]
    fn only_the_apps_own_windows_zoom_and_their_minimum_grows_with_it() {
        let mut s = Settings::default();
        s.accessibility.ui_scale = 150;
        for kind in [
            WindowKind::Input,
            WindowKind::InputPopup,
            WindowKind::Script,
            WindowKind::Settings,
            WindowKind::Quick,
            WindowKind::TrayHint,
        ] {
            assert_eq!(zoom(kind, &s, None), 1.5);
        }
        for kind in [
            WindowKind::Display,
            WindowKind::History,
            WindowKind::Danmaku,
        ] {
            assert_eq!(zoom(kind, &s, Some(2.0)), 1.0);
            assert_eq!(minimum_size(kind, 1.5), None);
        }
        assert_eq!(minimum_size(WindowKind::Input, 1.5), Some((540.0, 570.0)));
        assert_eq!(
            minimum_size(WindowKind::InputPopup, 1.5),
            Some((240.0, 144.0))
        );
        assert_eq!(minimum_size(WindowKind::Script, 1.5), Some((480.0, 540.0)));
        assert_eq!(own_size(WindowKind::Settings, 1.0), Some(SETTINGS_SIZE));
        assert_eq!(own_size(WindowKind::Settings, 2.0), Some((1440.0, 960.0)));
        // Following the system takes its text size where it has one.
        s.accessibility.ui_scale_follows_system = true;
        assert_eq!(zoom(WindowKind::Settings, &s, Some(1.25)), 1.25);
        assert_eq!(zoom(WindowKind::Settings, &s, None), 1.5);
    }

    #[test]
    fn input_is_an_ordinary_window_independent_of_the_broadcast_canvas() {
        let skin = skin();
        let s = Settings::default();
        let (dw, _) = size_of(WindowKind::Display, &skin, &s);
        assert_eq!(dw, skin.dialogue.region[0] + skin.dialogue.overscan * 2.0);
        assert_eq!(size_of(WindowKind::Input, &skin, &s), INPUT_SIZE);
        let descriptor = descriptor(WindowKind::Input, "input", &skin, &s);
        assert!(!descriptor.system_caption && descriptor.resizable && !descriptor.transparent);
        assert!(!descriptor.skip_taskbar);
        assert_eq!(descriptor.role, WindowRole::Main);
        assert_eq!(descriptor.minimum_size, INPUT_MIN);
        assert_eq!(WindowKind::Input.material(), MaterialEffect::Solid);
        let script_desc = super::descriptor(WindowKind::Script, "script", &skin, &s);
        assert!(!script_desc.system_caption && script_desc.resizable);
        let settings_desc = super::descriptor(WindowKind::Settings, "settings", &skin, &s);
        assert!(settings_desc.system_caption && settings_desc.resizable);
        let mut resized = s;
        resized.skin.overrides.region = Some([1400.0, 600.0]);
        assert_eq!(size_of(WindowKind::Input, &skin, &resized), INPUT_SIZE);
        assert!(desired(WindowKind::Input, &skin, &resized, false).resizable);
        let d = desired(WindowKind::Settings, &skin, &resized, false);
        assert!(
            d.resizable
                && super::descriptor(WindowKind::Settings, "settings", &skin, &resized).resizable
        );
        assert!(!pins_size(WindowKind::Settings, d.resizable));
    }

    #[test]
    fn input_geometry_keeps_the_restored_frame_through_maximize_and_minimize() {
        use nana_ui_platform::WindowGeometry;
        use nanatype_settings::MonitorKey;
        let mut manager = WindowManager::default();
        manager.monitors.push(MonitorInfo {
            key: MonitorKey("test".into()),
            work_area: [0.0, 0.0, 1920.0, 1080.0],
            primary: true,
        });
        manager.slots.entry(WindowKind::Input).or_default().placed = true;
        let normal = WindowGeometry {
            logical_position: Some((100.0, 200.0)),
            logical_size: (1000.0, 500.0),
            ..Default::default()
        };
        manager.record_geometry(WindowKind::Input, normal);
        let saved = manager
            .geometry
            .restore(&manager.monitors, "input")
            .unwrap();
        manager.geometry_dirty = false;
        for transient in [
            WindowGeometry {
                maximized: true,
                logical_size: (1920.0, 1080.0),
                ..normal
            },
            WindowGeometry {
                logical_size: (0.0, 0.0),
                ..normal
            },
        ] {
            manager.record_geometry(WindowKind::Input, transient);
            assert_eq!(manager.frame(WindowKind::Input), Some(saved));
            assert_eq!(
                manager.geometry.restore(&manager.monitors, "input"),
                Some(saved)
            );
            assert!(!manager.geometry_dirty);
        }
    }

    #[test]
    fn explicit_input_hide_and_summon_work_in_both_presence_modes() {
        let skin = skin();
        for mode in [InputPresence::Resident, InputPresence::Summon] {
            let mut s = Settings::default();
            s.general.input_presence = mode;
            let mut summoned = true;
            set_input_visibility(&mut s, &mut summoned, false);
            assert!(!desired(WindowKind::Input, &skin, &s, summoned).visible);
            assert_eq!(s.overlays.input.visible, mode == InputPresence::Summon);
            set_input_visibility(&mut s, &mut summoned, true);
            assert!(desired(WindowKind::Input, &skin, &s, summoned).visible);
            assert_eq!(s.general.input_presence, mode);
        }
    }

    #[test]
    fn default_overlays_receive_gestures_and_keep_user_sizes() {
        let skin = skin();
        let s = Settings::default();
        assert!(desired(WindowKind::Input, &skin, &s, false).visible);
        for kind in [
            WindowKind::Display,
            WindowKind::History,
            WindowKind::Danmaku,
        ] {
            assert_eq!(kind.overlay(&s).unwrap().lock, Lock::Interactive);
            let d = desired(kind, &skin, &s, false);
            assert!(!d.visible);
            assert!(!d.passthrough);
            assert!(d.resizable);
            assert!(!pins_size(kind, d.resizable));
            assert!(descriptor(kind, kind.key(), &skin, &s).resizable);
        }
    }

    #[test]
    fn lock_modes_map_to_passthrough() {
        let skin = skin();
        let mut s = Settings::default();
        s.overlays.display.lock = Lock::Locked;
        assert!(desired(WindowKind::Display, &skin, &s, false).passthrough);
        s.overlays.display.lock = Lock::Interactive;
        let d = desired(WindowKind::Display, &skin, &s, false);
        assert!(!d.passthrough);
        assert!(d.resizable);
        assert!(!desired(WindowKind::Input, &skin, &s, false).passthrough);
    }

    #[test]
    fn summon_presence_hides_the_input_until_summoned() {
        let skin = skin();
        let mut s = Settings::default();
        s.general.input_presence = InputPresence::Summon;
        assert!(!desired(WindowKind::Input, &skin, &s, false).visible);
        assert!(desired(WindowKind::Input, &skin, &s, true).visible);
    }

    #[test]
    fn the_quick_bar_is_a_frameless_topmost_line_the_app_shows() {
        let skin = skin();
        for mode in [InputPresence::Resident, InputPresence::Summon] {
            let mut s = Settings::default();
            s.general.input_presence = mode;
            let d = descriptor(WindowKind::Quick, "quick", &skin, &s);
            assert!(!d.system_caption && !d.resizable && !d.visible);
            assert_eq!(d.transparent, !debug_opaque());
            assert_eq!(d.shadow, nana_ui::WindowShadow::None);
            assert_eq!(
                WindowKind::Quick.material(),
                if debug_opaque() {
                    MaterialEffect::Solid
                } else {
                    MaterialEffect::Transparent
                }
            );
            assert!(d.skip_taskbar && d.always_on_top && d.focus_on_show);
            assert_eq!(d.role, WindowRole::Tool);
            let want = desired(WindowKind::Quick, &skin, &s, true);
            assert!(!want.visible && want.on_top && !want.resizable && !want.passthrough);
            assert_eq!(want.size, QUICK_SIZE);
            assert!(pins_size(WindowKind::Quick, want.resizable));
        }
        assert!(!WindowKind::OVERLAYS.contains(&WindowKind::Quick));
        assert_eq!(
            WindowKind::from_id(WindowKind::Quick.id()),
            Some(WindowKind::Quick)
        );
    }

    #[test]
    fn the_quick_bar_opens_centred_and_is_never_remembered() {
        use nanatype_settings::MonitorKey;
        let mut manager = WindowManager::default();
        manager.monitors.push(MonitorInfo {
            key: MonitorKey("test".into()),
            work_area: [0.0, 0.0, 1920.0, 1080.0],
            primary: true,
        });
        let (x, y) = manager
            .default_place(WindowKind::Quick, QUICK_SIZE)
            .unwrap();
        assert_eq!(x + QUICK_SIZE.0 / 2.0, 960.0);
        assert!(y < 1080.0 / 2.0);
        manager.slots.entry(WindowKind::Quick).or_default().placed = true;
        manager.moved(WindowKind::Quick, Some((10.0, 10.0)), QUICK_SIZE);
        assert!(!manager.geometry_dirty);
        assert_eq!(manager.geometry.restore(&manager.monitors, "quick"), None);
    }

    #[test]
    fn a_size_override_wins_over_the_skin() {
        let skin = skin();
        let mut s = Settings::default();
        s.overlays.history.size = Some([300.0, 900.0]);
        assert_eq!(size_of(WindowKind::History, &skin, &s), (300.0, 900.0));
    }

    #[test]
    fn every_window_has_its_own_id_tag_and_key() {
        let mut ids = std::collections::HashSet::new();
        let mut tags = std::collections::HashSet::new();
        let mut keys = std::collections::HashSet::new();
        for kind in WindowKind::ALL {
            assert!(ids.insert(kind.id()), "{kind:?}");
            assert!(tags.insert(kind.tag()), "{kind:?}");
            assert!(keys.insert(kind.key()), "{kind:?}");
            assert_eq!(WindowKind::from_id(kind.id()), Some(kind));
        }
    }

    #[test]
    fn a_live_resize_is_not_overwritten() {
        assert!(!pins_size(WindowKind::Display, true));
        assert!(!pins_size(WindowKind::History, true));
        assert!(!pins_size(WindowKind::Danmaku, true));
        assert!(pins_size(WindowKind::Display, false));
        assert!(pins_size(WindowKind::History, false));
        assert!(pins_size(WindowKind::Danmaku, false));
        assert!(!pins_size(WindowKind::Input, false));
        assert!(!pins_size(WindowKind::Input, true));
    }

    #[test]
    fn broadcast_windows_can_shrink_below_the_descriptor_default() {
        let skin = skin();
        let mut s = Settings::default();
        s.overlays.danmaku.size = Some([320.0, 540.0]);
        assert_eq!(size_of(WindowKind::Danmaku, &skin, &s), (320.0, 540.0));
        for kind in [
            WindowKind::Display,
            WindowKind::History,
            WindowKind::Danmaku,
        ] {
            assert_eq!(
                descriptor(kind, kind.key(), &skin, &s).minimum_size,
                OVERLAY_MIN
            );
        }
    }

    #[test]
    fn tray_hint_is_bottom_right_non_focusing_and_closes_when_dismissed() {
        use nanatype_settings::MonitorKey;

        let skin = skin();
        let s = Settings::default();
        let d = descriptor(WindowKind::TrayHint, "tray_hint", &skin, &s);
        assert!(!d.system_caption && !d.resizable && !d.visible);
        assert!(d.skip_taskbar && d.always_on_top && !d.focus_on_show);
        assert_eq!(d.role, WindowRole::Tool);
        assert_eq!(d.transparent, !debug_opaque());
        assert_eq!(d.shadow, nana_ui::WindowShadow::None);
        assert_eq!(
            WindowKind::TrayHint.material(),
            if debug_opaque() {
                MaterialEffect::Solid
            } else {
                MaterialEffect::Transparent
            }
        );
        let want = desired(WindowKind::TrayHint, &skin, &s, true);
        assert!(!want.visible && want.on_top && !want.resizable && !want.passthrough);
        assert_eq!(want.size, TRAY_HINT_SIZE);
        assert!(!WindowKind::OVERLAYS.contains(&WindowKind::TrayHint));

        let mut manager = WindowManager::default();
        manager.show_tray_hint();
        // Does not open before Input is ready and monitors are known.
        let before = manager.reconcile(
            &skin,
            &s,
            nanatype_i18n::Locale::ZhCn,
            None,
            false,
            false,
        );
        assert!(before.is_empty());

        manager.monitors.push(MonitorInfo {
            key: MonitorKey("test".into()),
            work_area: [0.0, 0.0, 1920.0, 1032.0],
            primary: true,
        });
        let (x, y) = manager
            .default_place(WindowKind::TrayHint, TRAY_HINT_SIZE)
            .unwrap();
        assert_eq!(
            (x, y),
            (
                (1920.0 - f64::from(TRAY_HINT_SIZE.0) - TRAY_HINT_MARGIN) as f32,
                (1032.0 - f64::from(TRAY_HINT_SIZE.1) - TRAY_HINT_MARGIN) as f32,
            )
        );
        manager.slots.entry(WindowKind::TrayHint).or_default().placed = true;
        manager.moved(WindowKind::TrayHint, Some((x, y)), TRAY_HINT_SIZE);
        assert!(!manager.geometry_dirty);
        assert_eq!(
            manager.geometry.restore(&manager.monitors, "tray_hint"),
            None
        );

        let mut ready_manager = WindowManager {
            monitors: manager.monitors.clone(),
            ..Default::default()
        };
        ready_manager.ready_for_test(WindowKind::Input);
        ready_manager.show_tray_hint();
        let opened = ready_manager.reconcile(
            &skin,
            &s,
            nanatype_i18n::Locale::ZhCn,
            None,
            false,
            false,
        );
        assert!(opened.iter().any(|cmd| matches!(
            cmd,
            WindowCommand::Open { id, .. } if *id == WindowKind::TrayHint.id()
        )));

        // Dismissing before Ready arrives still closes the window once Ready runs.
        ready_manager.dismiss_tray_hint();
        let pending = ready_manager.reconcile(
            &skin,
            &s,
            nanatype_i18n::Locale::ZhCn,
            None,
            false,
            false,
        );
        assert!(
            !pending
                .iter()
                .any(|cmd| matches!(cmd, WindowCommand::Close(id) if *id == WindowKind::TrayHint.id()))
        );
        ready_manager.ready_for_test(WindowKind::TrayHint);
        let closed_once = ready_manager.reconcile(
            &skin,
            &s,
            nanatype_i18n::Locale::ZhCn,
            None,
            false,
            false,
        );
        assert_eq!(
            closed_once
                .iter()
                .filter(|cmd| matches!(cmd, WindowCommand::Close(id) if *id == WindowKind::TrayHint.id()))
                .count(),
            1
        );
        let closed_again = ready_manager.reconcile(
            &skin,
            &s,
            nanatype_i18n::Locale::ZhCn,
            None,
            false,
            false,
        );
        assert!(
            !closed_again
                .iter()
                .any(|cmd| matches!(cmd, WindowCommand::Close(id) if *id == WindowKind::TrayHint.id()))
        );
    }

    #[test]
    fn script_companion_and_input_popup_place_cleanly_around_input() {
        use nanatype_settings::MonitorKey;
        let skin = skin();
        let s = Settings::default();

        let script_d = descriptor(WindowKind::Script, WindowKind::Script.key(), &skin, &s);
        assert!(!script_d.system_caption && script_d.resizable && !script_d.transparent);
        assert!(script_d.constrain_to_work_area && !script_d.skip_taskbar);
        assert_eq!(script_d.role, WindowRole::Main);
        assert_eq!(script_d.minimum_size, SCRIPT_MIN);
        assert_eq!(WindowKind::Script.material(), MaterialEffect::Solid);
        assert!(!pins_size(WindowKind::Script, true));
        assert!(!WindowKind::OVERLAYS.contains(&WindowKind::Script));

        let popup_d = descriptor(
            WindowKind::InputPopup,
            WindowKind::InputPopup.key(),
            &skin,
            &s,
        );
        assert!(!popup_d.system_caption && !popup_d.resizable && popup_d.skip_taskbar);
        assert!(popup_d.always_on_top && !popup_d.focus_on_show && !popup_d.visible);
        assert_eq!(popup_d.role, WindowRole::Tool);
        assert_eq!(
            WindowKind::InputPopup.material(),
            if debug_opaque() {
                MaterialEffect::Solid
            } else {
                MaterialEffect::Transparent
            }
        );

        let mut manager = WindowManager::default();
        manager.monitors.push(MonitorInfo {
            key: MonitorKey("test".into()),
            work_area: [0.0, 0.0, 1920.0, 1032.0],
            primary: true,
        });
        manager.ready_for_test(WindowKind::Input);
        manager.open_script();
        assert!(manager.script_wanted());
        manager.set_input_popup(crate::ui::InputPopupPanel::Stickers);

        let cmds = manager.reconcile(
            &skin,
            &s,
            nanatype_i18n::Locale::ZhCn,
            None,
            false,
            false,
        );
        assert!(cmds.iter().any(|cmd| matches!(
            cmd,
            WindowCommand::Open { id, .. } if *id == WindowKind::Script.id()
        )));
        assert!(cmds.iter().any(|cmd| matches!(
            cmd,
            WindowCommand::Open { id, .. } if *id == WindowKind::InputPopup.id()
        )));

        manager.ready_for_test(WindowKind::Script);
        manager.ready_for_test(WindowKind::InputPopup);
        let _ = manager.reconcile(
            &skin,
            &s,
            nanatype_i18n::Locale::ZhCn,
            None,
            false,
            false,
        );

        let input_frame = manager.input_base_frame.unwrap();
        let (script_x, script_y) = manager
            .default_place(WindowKind::Script, SCRIPT_SIZE)
            .unwrap();
        assert!((f64::from(script_x) - (input_frame.x + input_frame.w + COMPANION_GAP)).abs() < 1.0);
        assert!(!overlaps(
            input_frame,
            Placement {
                x: f64::from(script_x),
                y: f64::from(script_y),
                w: f64::from(SCRIPT_SIZE.0),
                h: f64::from(SCRIPT_SIZE.1),
            }
        ));

        // The popup opens hung above Input, on the side of Input its trigger
        // sits on; the host flips it below and keeps it on the screen.
        let opened = cmds.iter().find_map(|c| match c {
            WindowCommand::Open { id, settings } if *id == WindowKind::InputPopup.id() => {
                Some(settings)
            }
            _ => None,
        });
        let opened = opened.expect("the popup opens with its first panel");
        assert_eq!(opened.parent, Some(WindowKind::Input.id()));
        assert_eq!(
            opened.anchor,
            Some(popup_anchor(crate::ui::InputPopupPanel::Stickers, None))
        );
        {
            use crate::ui::InputPopupPanel as P;
            for (panel, side, align) in [
                (P::Stickers, PopoverPlacement::Top, PopoverAlignment::Start),
                (P::QuickSettings, PopoverPlacement::Bottom, PopoverAlignment::End),
                (P::Color, PopoverPlacement::Top, PopoverAlignment::Center),
                (P::Mode, PopoverPlacement::Top, PopoverAlignment::End),
                (P::Character, PopoverPlacement::Top, PopoverAlignment::End),
            ] {
                let anchor = popup_anchor(panel, None);
                assert_eq!(anchor.rect, nana_ui::PopupAnchorRect::Owner);
                assert_eq!(anchor.side, side, "{panel:?}");
                assert_eq!(anchor.align, align, "{panel:?}");
                assert_eq!(anchor.light_dismiss, PopupLightDismiss::Close);
            }
        }

        // Another panel re-anchors the open popup instead of moving it.
        manager.set_input_popup(crate::ui::InputPopupPanel::Mode);
        let cmds = manager.reconcile(&skin, &s, nanatype_i18n::Locale::ZhCn, None, false, false);
        assert!(cmds.iter().any(|c| matches!(
            c,
            WindowCommand::SetPopupAnchor { id, anchor }
                if *id == WindowKind::InputPopup.id()
                    && *anchor == Some(popup_anchor(crate::ui::InputPopupPanel::Mode, None))
        )));
        assert!(!cmds.iter().any(|c| matches!(
            c,
            WindowCommand::SetBounds { id, .. } if *id == WindowKind::InputPopup.id()
        )));

        // InputPopup moves never write to GeometryStore.
        manager.geometry_dirty = false;
        manager.slots.get_mut(&WindowKind::InputPopup).unwrap().placed = true;
        manager.moved(WindowKind::InputPopup, Some((100.0, 100.0)), INPUT_POPUP_SIZE);
        assert!(!manager.geometry_dirty);
        assert_eq!(
            manager.geometry.restore(&manager.monitors, WindowKind::InputPopup.key()),
            None
        );

        // Closing InputPopup emits Close; toggling Script off emits Close.
        manager.set_input_popup(crate::ui::InputPopupPanel::None);
        manager.toggle_script();
        let close_cmds = manager.reconcile(
            &skin,
            &s,
            nanatype_i18n::Locale::ZhCn,
            None,
            false,
            false,
        );
        assert!(close_cmds.iter().any(|cmd| matches!(
            cmd,
            WindowCommand::Close(id) if *id == WindowKind::InputPopup.id()
        )));
        assert!(close_cmds.iter().any(|cmd| matches!(
            cmd,
            WindowCommand::Close(id) if *id == WindowKind::Script.id()
        )));
    }

    #[test]
    fn legacy_compact_input_geometry_migrates_to_im_default_size() {
        use nanatype_settings::MonitorKey;
        let skin = skin();
        let s = Settings::default();
        let mut manager = WindowManager::default();
        manager.monitors.push(MonitorInfo {
            key: MonitorKey("test".into()),
            work_area: [0.0, 0.0, 1920.0, 1032.0],
            primary: true,
        });

        // Legacy 640x180 compact strip saved near the bottom edge migrates to
        // the new 440x520 IM size, clamped inside the monitor work area.
        manager.geometry.remember(
            &manager.monitors,
            WindowKind::Input.key(),
            Placement {
                x: 200.0,
                y: 900.0,
                w: 640.0,
                h: 180.0,
            },
        );
        manager.geometry_dirty = false;
        manager.ready_for_test(WindowKind::Input);
        let cmds = manager.reconcile(
            &skin,
            &s,
            nanatype_i18n::Locale::ZhCn,
            None,
            false,
            false,
        );
        assert!(cmds.iter().any(|cmd| matches!(
            cmd,
            WindowCommand::SetBounds { id, position, size }
                if *id == WindowKind::Input.id()
                    && *position == (200.0, 512.0)
                    && *size == INPUT_SIZE
        )));
        assert!(manager.geometry_dirty);
        let migrated = manager
            .geometry
            .restore(&manager.monitors, WindowKind::Input.key())
            .unwrap();
        assert_eq!(
            (migrated.x, migrated.y, migrated.w, migrated.h),
            (200.0, 512.0, f64::from(INPUT_SIZE.0), f64::from(INPUT_SIZE.1))
        );

        // An existing IM-sized frame (>= INPUT_MIN) is preserved as-is.
        let mut im_manager = WindowManager::default();
        im_manager.monitors = manager.monitors.clone();
        im_manager.geometry.remember(
            &im_manager.monitors,
            WindowKind::Input.key(),
            Placement {
                x: 120.0,
                y: 240.0,
                w: 480.0,
                h: 560.0,
            },
        );
        im_manager.geometry_dirty = false;
        im_manager.ready_for_test(WindowKind::Input);
        let im_cmds = im_manager.reconcile(
            &skin,
            &s,
            nanatype_i18n::Locale::ZhCn,
            None,
            false,
            false,
        );
        assert!(im_cmds.iter().any(|cmd| matches!(
            cmd,
            WindowCommand::SetBounds { id, position, size }
                if *id == WindowKind::Input.id()
                    && *position == (120.0, 240.0)
                    && *size == (480.0, 560.0)
        )));
        assert!(!im_manager.geometry_dirty);
    }

    #[test]
    fn input_popup_anchors_above_button_and_stays_within_input_width() {
        use crate::ui::InputPopupPanel as P;
        use nana_ui::PopupAnchorRect;
        use nanatype_settings::MonitorKey;

        let mid = ([300.0, 420.0, 28.0, 28.0], 640.0);
        let a_mid = popup_anchor(P::Color, Some(mid));
        assert_eq!(a_mid.side, PopoverPlacement::Top);
        assert_eq!(a_mid.gap, POPUP_BUTTON_GAP);
        assert_eq!(a_mid.margin, 0.0);
        let PopupAnchorRect::OwnerContent { x, y, width, height } = a_mid.rect else {
            panic!("expected OwnerContent");
        };
        assert!((x - (300.0 + (28.0 - P::Color.size().0) * 0.5)).abs() < 0.01);
        assert_eq!((y, width, height), (420.0, P::Color.size().0, 28.0));

        // Top-bar panels open downward below the titlebar.
        for panel in [P::Output, P::Appearance, P::QuickSettings, P::Playbook] {
            let a = popup_anchor(panel, Some(([260.0, 4.0, 24.0, 24.0], 440.0)));
            assert_eq!(a.side, PopoverPlacement::Bottom, "{panel:?}");
            assert_eq!(popup_anchor(panel, None).side, PopoverPlacement::Bottom, "{panel:?}");
        }
        // Composer-card panels open upward above the trigger.
        for panel in [P::Stickers, P::Mode, P::Character] {
            assert_eq!(popup_anchor(panel, None).side, PopoverPlacement::Top, "{panel:?}");
        }

        // Left & right edges clamp inside [0, input_width].
        let PopupAnchorRect::OwnerContent { x, width, .. } =
            popup_anchor(P::Stickers, Some(([6.0, 6.0, 28.0, 28.0], 640.0))).rect
        else {
            panic!("expected OwnerContent");
        };
        assert_eq!((x, width), (0.0, P::Stickers.size().0));

        let PopupAnchorRect::OwnerContent { x, width, .. } =
            popup_anchor(P::Character, Some(([580.0, 144.0, 28.0, 28.0], 640.0))).rect
        else {
            panic!("expected OwnerContent");
        };
        assert!((x + width - 640.0).abs() < 0.01);

        // Wide panel caps width to input_width and sits at x = 0.0.
        let PopupAnchorRect::OwnerContent { x, width, .. } = popup_anchor(P::CheatSheet, Some(mid)).rect
        else {
            panic!("expected OwnerContent");
        };
        assert_eq!((x, width), (0.0, 640.0));

        // Updating button anchor while open emits SetPopupAnchor.
        let skin = skin();
        let s = Settings::default();
        let mut manager = WindowManager::default();
        manager.monitors.push(MonitorInfo {
            key: MonitorKey("test".into()),
            work_area: [0.0, 0.0, 1920.0, 1032.0],
            primary: true,
        });
        manager.ready_for_test(WindowKind::Input);
        manager.set_input_popup(P::Color);
        manager.set_input_popup_anchor(Some(mid));
        let _ = manager.reconcile(&skin, &s, nanatype_i18n::Locale::ZhCn, None, false, false);
        manager.ready_for_test(WindowKind::InputPopup);
        let _ = manager.reconcile(&skin, &s, nanatype_i18n::Locale::ZhCn, None, false, false);

        let shifted = ([300.0, 326.0, 28.0, 28.0], 640.0);
        manager.set_input_popup_anchor(Some(shifted));
        let cmds = manager.reconcile(&skin, &s, nanatype_i18n::Locale::ZhCn, None, false, false);
        assert!(cmds.iter().any(|c| matches!(
            c,
            WindowCommand::SetPopupAnchor { id, anchor }
                if *id == WindowKind::InputPopup.id()
                    && *anchor == Some(popup_anchor(P::Color, Some(shifted)))
        )));
    }

    #[test]
    fn input_opacity_switches_material_and_shadow_cleanly() {
        let skin = skin();
        let mut s = Settings::default();
        let desc = descriptor(WindowKind::Input, "input", &skin, &s);
        assert_eq!(desc.surface, WindowSurfacePreference::Composition);
        assert_eq!(WindowKind::Input.material_for(&s), MaterialEffect::Solid);
        assert_eq!(
            desired(WindowKind::Input, &skin, &s, false).shadow,
            WindowShadow::Auto
        );

        let mut manager = WindowManager::default();
        manager.ready_for_test(WindowKind::Input);
        let initial = manager.reconcile(
            &skin,
            &s,
            nanatype_i18n::Locale::ZhCn,
            None,
            false,
            false,
        );
        assert!(!initial.iter().any(|c| matches!(
            c,
            WindowCommand::SetShadow { id, .. } if *id == WindowKind::Input.id()
        )));

        s.general.input_opacity = 0.7;
        assert_eq!(
            WindowKind::Input.material_for(&s),
            MaterialEffect::Transparent
        );
        assert_eq!(
            desired(WindowKind::Input, &skin, &s, false).shadow,
            WindowShadow::None
        );
        let translucent = manager.reconcile(
            &skin,
            &s,
            nanatype_i18n::Locale::ZhCn,
            None,
            false,
            false,
        );
        assert!(translucent.iter().any(|c| matches!(
            c,
            WindowCommand::SetShadow { id, shadow }
                if *id == WindowKind::Input.id() && *shadow == WindowShadow::None
        )));

        s.general.input_opacity = 1.0;
        let opaque = manager.reconcile(
            &skin,
            &s,
            nanatype_i18n::Locale::ZhCn,
            None,
            false,
            false,
        );
        assert!(opaque.iter().any(|c| matches!(
            c,
            WindowCommand::SetShadow { id, shadow }
                if *id == WindowKind::Input.id() && *shadow == WindowShadow::Auto
        )));
    }

    #[test]
    fn input_edge_snap_and_debounce_epoch_work() {
        use nanatype_settings::MonitorKey;
        let mut manager = WindowManager::default();
        manager.monitors.push(MonitorInfo {
            key: MonitorKey("test".into()),
            work_area: [0.0, 0.0, 1920.0, 1032.0],
            primary: true,
        });
        manager.slots.entry(WindowKind::Input).or_default().placed = true;
        manager.moved(WindowKind::Input, Some((10.0, 12.0)), INPUT_SIZE);

        let e1 = manager.note_input_moved((10.0, 12.0)).unwrap();
        let e2 = manager.note_input_moved((10.0, 12.0)).unwrap();
        // Stale epoch is ignored.
        assert_eq!(manager.try_snap_input(e1), None);
        // Latest epoch snaps to (0.0, 0.0).
        assert_eq!(manager.try_snap_input(e2), Some((0.0, 0.0)));
        // Echo move at snapped coordinates does not schedule another snap.
        assert_eq!(manager.note_input_moved((0.0, 0.0)), None);
        // Moving away clears the echo guard.
        assert!(manager.note_input_moved((80.0, 80.0)).is_some());
    }
}
