//! The notification-area icon and its menu. Labels follow the UI language
//! and say what a click does ("Show input window" / "Hide input window");
//! the tooltip says the mode, the skin and whether overlays are locked, or
//! the latest error. The image carries the same state at a glance (see
//! [`Badge`]). Menu clicks arrive on the UI thread's message loop and are
//! forwarded as [`Msg`]s.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use crate::i18n::{I18n, Locale};
use nanatype_settings::InputMode;
use tray_icon::menu::{Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

use crate::msg::{GlobalAction, Msg, WindowMsg};
use crate::windows::{AppWindow, OverlayId};

/// Windows keeps 128 UTF-16 units of a tooltip, terminator included.
const TOOLTIP_MAX: usize = 120;

/// Typed action bound to each native menu item's [`MenuId`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MenuAction {
    ToggleWindow(AppWindow),
    ToggleLyrics,
    ToggleLock,
    QuickInput,
    OpenSettings,
    Quit,
    Overlay {
        id: crate::windows::OverlayId,
        action: super::overlay_menu::Action,
    },
}

impl MenuAction {
    pub fn into_msg(self) -> Msg {
        match self {
            Self::ToggleWindow(kind) => Msg::Window(WindowMsg::Toggle(kind)),
            Self::ToggleLyrics => Msg::Lyrics(crate::msg::LyricsMsg::ToggleEnabled),
            Self::ToggleLock => Msg::Hotkey(GlobalAction::ToggleLock),
            Self::QuickInput => Msg::Hotkey(GlobalAction::QuickInput),
            Self::OpenSettings => Msg::Window(WindowMsg::OpenSettings),
            Self::Quit => Msg::Quit,
            Self::Overlay { id, action } => Msg::Window(WindowMsg::OverlayAction(id, action)),
        }
    }
}

static MENU_ACTIONS: LazyLock<Mutex<HashMap<MenuId, MenuAction>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

#[cfg(test)]
pub(super) static MENU_ACTIONS_TEST_LOCK: Mutex<()> = Mutex::new(());

pub(super) fn register_menu_action(id: &MenuId, action: MenuAction) {
    MENU_ACTIONS.lock().unwrap().insert(id.clone(), action);
}

/// The action a native menu item was registered with, for the menu tests.
#[cfg(all(test, windows))]
pub(super) fn registered_action(id: &MenuId) -> Option<MenuAction> {
    MENU_ACTIONS.lock().unwrap().get(id).cloned()
}

#[cfg(test)]
pub(super) fn unregister_menu_action(id: &MenuId) {
    MENU_ACTIONS.lock().unwrap().remove(id);
}

pub(super) fn clear_overlay_actions() {
    MENU_ACTIONS
        .lock()
        .unwrap()
        .retain(|_, action| !matches!(action, MenuAction::Overlay { .. }));
}

fn dispatch_menu_id(id: &MenuId) -> Option<Msg> {
    MENU_ACTIONS
        .lock()
        .unwrap()
        .get(id)
        .cloned()
        .map(MenuAction::into_msg)
}

/// What the menu's labels and the tooltip were last built from.
#[derive(Debug, Clone, PartialEq)]
pub struct TrayState {
    pub locale: Locale,
    pub input: bool,
    pub display: bool,
    pub lyrics: bool,
    pub locked: bool,
    pub tooltip: String,
    /// What the icon itself shows.
    pub badge: Badge,
}

/// State drawn on the tray image: a pink dot while mirroring, the mark
/// greyed while every overlay is hidden, a small padlock while overlays are
/// locked. Composed at runtime over the app's own icon at the tray's size.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Badge {
    pub mirroring: bool,
    pub hidden: bool,
    pub locked: bool,
}

pub struct Tray {
    icon: TrayIcon,
    /// The plain tray image the badges are drawn over.
    base: image::RgbaImage,
    /// The badges the image currently shows.
    drawn: Cell<Badge>,
    input: MenuItem,
    display: MenuItem,
    lyrics: MenuItem,
    lock: MenuItem,
    quick: MenuItem,
    settings: MenuItem,
    quit: MenuItem,
    shown: RefCell<Option<TrayState>>,
}

/// The tray image: on Windows the size of a small icon at the system DPI
/// (16 at 100 %, 20 at 125 %, 24 at 150 %, 32 at 200 %), resized from the
/// app's `.ico`; on macOS the 64 px PNG, which stays sharp when the status
/// item draws it at 18 pt; elsewhere the 32 px PNG.
fn base_image() -> Result<image::RgbaImage, String> {
    if let Some(img) = sized_image() {
        return Ok(img);
    }
    decode(include_bytes!("../../assets/tray-32.png"))
}

fn decode(png: &[u8]) -> Result<image::RgbaImage, String> {
    Ok(image::load_from_memory(png)
        .map_err(|e| e.to_string())?
        .into_rgba8())
}

fn to_icon(img: image::RgbaImage) -> Result<Icon, String> {
    let (w, h) = img.dimensions();
    Icon::from_rgba(img.into_raw(), w, h).map_err(|e| e.to_string())
}

#[cfg(windows)]
fn sized_image() -> Option<image::RgbaImage> {
    use windows::Win32::UI::HiDpi::{GetDpiForSystem, GetSystemMetricsForDpi};
    use windows::Win32::UI::WindowsAndMessaging::SM_CXSMICON;
    // SAFETY: plain queries without pointers.
    let px = unsafe { GetSystemMetricsForDpi(SM_CXSMICON, GetDpiForSystem()) };
    let px = u32::try_from(px).ok().filter(|p| *p > 0).unwrap_or(16);
    image_at(px)
}

/// Menu-bar icons are drawn at 18pt. A 64px bitmap stays sharp at 2x.
#[cfg(target_os = "macos")]
fn sized_image() -> Option<image::RgbaImage> {
    decode(include_bytes!("../../assets/tray-64.png")).ok()
}

#[cfg(not(any(windows, target_os = "macos")))]
fn sized_image() -> Option<image::RgbaImage> {
    None
}

/// The app icon's image at `px × px`.
pub fn image_at(px: u32) -> Option<image::RgbaImage> {
    let entry = ico_png(include_bytes!("../../assets/nanatype.ico"), px)?;
    image::load_from_memory_with_format(entry, image::ImageFormat::Png)
        .ok()
        .map(|i| i.into_rgba8())
}

fn ico_png(ico: &[u8], px: u32) -> Option<&[u8]> {
    let u16_at = |at: usize| Some(u16::from_le_bytes(ico.get(at..at + 2)?.try_into().ok()?));
    let u32_at = |at: usize| Some(u32::from_le_bytes(ico.get(at..at + 4)?.try_into().ok()?));
    if u16_at(0)? != 0 || u16_at(2)? != 1 {
        return None;
    }
    let count = usize::from(u16_at(4)?);
    let mut entries: Vec<(u32, &[u8])> = (0..count)
        .filter_map(|i| {
            let at = 6 + i * 16;
            let size = match *ico.get(at)? {
                0 => 256,
                n => u32::from(n),
            };
            let len = usize::try_from(u32_at(at + 8)?).ok()?;
            let offset = usize::try_from(u32_at(at + 12)?).ok()?;
            let data = ico.get(offset..offset.checked_add(len)?)?;
            data.starts_with(b"\x89PNG").then_some((size, data))
        })
        .collect();
    entries.sort_by_key(|(size, _)| *size);
    entries
        .iter()
        .find(|(size, _)| *size >= px)
        .or(entries.last())
        .map(|(_, data)| *data)
}

/// The Nana highlight pink of the mirroring dot.
const DOT: [u8; 3] = [232, 106, 146];
/// The padlock's ink: the Nana text navy.
const LOCK: [u8; 3] = [27, 47, 75];

/// `base` with `badge` drawn on it. Shapes are laid out on a 16-unit grid
/// scaled to the image, each with a 1-unit white keyline so it reads on a
/// light or dark taskbar, and anti-aliased by 4×4 supersampling.
pub fn badged(base: &image::RgbaImage, badge: Badge) -> image::RgbaImage {
    let mut img = base.clone();
    if badge.hidden {
        // Hidden overlays: the mark in grey at about half strength.
        for p in img.pixels_mut() {
            let [r, g, b, a] = p.0;
            let y = (0.299 * f32::from(r) + 0.587 * f32::from(g) + 0.114 * f32::from(b))
                .round()
                .clamp(0.0, 255.0) as u8;
            p.0 = [y, y, y, (f32::from(a) * 0.55).round() as u8];
        }
    }
    let u = img.width() as f32 / 16.0;
    if badge.locked {
        // A padlock in the bottom-left corner: a body and a shackle arch.
        let (cx, cy) = (4.0 * u, 8.0 * u);
        let (outer, inner) = (2.6 * u, 1.3 * u);
        let leg = (outer + inner) / 2.0;
        let lock = move |grow: f32| {
            move |x: f32, y: f32| {
                let body = x >= 0.5 * u - grow
                    && x <= 7.5 * u + grow
                    && y >= 10.0 * u - grow
                    && y <= 15.5 * u + grow;
                let d = ((x - cx).powi(2) + (y - cy).powi(2)).sqrt();
                let arch = y <= cy && d <= outer + grow && d >= (inner - grow).max(0.0);
                let legs = y > cy
                    && y < 10.5 * u
                    && ((x - (cx - leg)).abs() <= (outer - inner) / 2.0 + grow
                        || (x - (cx + leg)).abs() <= (outer - inner) / 2.0 + grow);
                body || arch || legs
            }
        };
        paint(&mut img, lock(u), [255, 255, 255]);
        paint(&mut img, lock(0.0), LOCK);
    }
    if badge.mirroring {
        // A pink dot in the bottom-right corner.
        let (c, r) = (12.0 * u, 3.0 * u);
        let dot = move |grow: f32| {
            move |x: f32, y: f32| (x - c).powi(2) + (y - c).powi(2) <= (r + grow).powi(2)
        };
        paint(&mut img, dot(u), [255, 255, 255]);
        paint(&mut img, dot(0.0), DOT);
    }
    img
}

/// Draw `color` over `img` wherever `inside(x, y)` holds, the coverage of
/// each pixel measured at 4×4 sample points.
fn paint(img: &mut image::RgbaImage, inside: impl Fn(f32, f32) -> bool, color: [u8; 3]) {
    for (x, y, p) in img.enumerate_pixels_mut() {
        let hits = (0..16u8)
            .filter(|i| {
                let sx = x as f32 + (f32::from(i % 4) + 0.5) / 4.0;
                let sy = y as f32 + (f32::from(i / 4) + 0.5) / 4.0;
                inside(sx, sy)
            })
            .count();
        if hits == 0 {
            continue;
        }
        let a = hits as f32 / 16.0;
        let [r, g, b, da] = p.0;
        let da = f32::from(da) / 255.0;
        let out_a = a + da * (1.0 - a);
        let blend = |s: u8, d: u8| {
            ((f32::from(s) * a + f32::from(d) * da * (1.0 - a)) / out_a)
                .round()
                .clamp(0.0, 255.0) as u8
        };
        p.0 = [
            blend(color[0], r),
            blend(color[1], g),
            blend(color[2], b),
            (out_a * 255.0).round() as u8,
        ];
    }
}

impl Tray {
    /// Build on the UI thread. `post` forwards menu actions.
    pub fn build(post: impl Fn(Msg) + Send + Sync + Clone + 'static) -> Result<Self, String> {
        // One process-wide handler serves both tray and overlay native menus.
        // Install before fallible tray setup so right-click still works if the
        // notification-area icon cannot be created.
        let menu_post = post.clone();
        MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
            if let Some(message) = dispatch_menu_id(&event.id) {
                menu_post(message);
            }
        }));
        let item = |action: MenuAction| {
            let item = MenuItem::new("", true, None);
            register_menu_action(item.id(), action);
            item
        };
        let input = item(MenuAction::ToggleWindow(AppWindow::Input));
        let display = item(MenuAction::ToggleWindow(AppWindow::Overlay(
            OverlayId::Display,
        )));
        let lyrics = item(MenuAction::ToggleLyrics);
        let lock = item(MenuAction::ToggleLock);
        let quick = item(MenuAction::QuickInput);
        let settings = item(MenuAction::OpenSettings);
        let quit = item(MenuAction::Quit);
        let menu = Menu::new();
        menu.append_items(&[
            &input,
            &display,
            &lyrics,
            &lock,
            &PredefinedMenuItem::separator(),
            &quick,
            &settings,
            &PredefinedMenuItem::separator(),
            &quit,
        ])
        .map_err(|e| e.to_string())?;
        let base = base_image()?;
        let icon = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip("NanaType")
            .with_icon(to_icon(base.clone())?)
            .with_menu_on_left_click(false)
            .build()
            .map_err(|e| e.to_string())?;

        TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                post(Msg::Window(WindowMsg::Show(AppWindow::Input)));
            }
        }));
        Ok(Self {
            icon,
            base,
            drawn: Cell::new(Badge::default()),
            input,
            display,
            lyrics,
            lock,
            quick,
            settings,
            quit,
            shown: RefCell::new(None),
        })
    }

    /// Labels that do not depend on state.
    pub fn relabel(&self, i18n: &I18n, locale: Locale) {
        let t = |k: &str| i18n.t_in(locale, k);
        self.quick.set_text(t("tray-action-quick"));
        self.settings.set_text(t("tray-action-settings"));
        self.quit.set_text(t("tray-quit"));
        // State labels are in the old language until the next `show`.
        self.shown.replace(None);
    }

    /// Show/hide labels and the tooltip; only what changed is rewritten.
    pub fn show(&self, i18n: &I18n, state: TrayState) {
        let mut shown = self.shown.borrow_mut();
        let old = shown.as_ref();
        let t = |k: &str| i18n.t_in(state.locale, k);
        let changed = |f: fn(&TrayState) -> bool| old.is_none_or(|o| f(o) != f(&state));
        let label = |on: bool, show: &str, hide: &str| t(if on { hide } else { show });
        if changed(|s| s.input) {
            self.input.set_text(label(
                state.input,
                "tray-action-show-input",
                "tray-action-hide-input",
            ));
        }
        if changed(|s| s.display) {
            self.display.set_text(label(
                state.display,
                "tray-action-show-display",
                "tray-action-hide-display",
            ));
        }
        if changed(|s| s.lyrics) {
            self.lyrics.set_text(label(
                state.lyrics,
                "tray-action-enable-lyrics",
                "tray-action-disable-lyrics",
            ));
        }
        if changed(|s| s.locked) {
            self.lock.set_text(label(
                state.locked,
                "tray-action-lock",
                "tray-action-unlock",
            ));
        }
        if old.is_none_or(|o| o.tooltip != state.tooltip) {
            let _ = self.icon.set_tooltip(Some(truncate(&state.tooltip)));
        }
        // Redraw the image only when a badge changes.
        if self.drawn.get() != state.badge
            && let Ok(icon) = to_icon(badged(&self.base, state.badge))
            && self.icon.set_icon(Some(icon)).is_ok()
        {
            self.drawn.set(state.badge);
        }
        *shown = Some(state);
    }
}

/// `text` cut to what a Windows tooltip keeps, with an ellipsis.
fn truncate(text: &str) -> String {
    if text.encode_utf16().count() <= TOOLTIP_MAX {
        return text.to_owned();
    }
    let mut out = String::new();
    let mut units = 0;
    for c in text.chars() {
        units += c.len_utf16();
        if units > TOOLTIP_MAX - 1 {
            break;
        }
        out.push(c);
    }
    out.push('…');
    out
}

/// The tooltip: `NanaType — mode · skin`, with a lock when overlays are
/// locked, or `NanaType · ⚠ message` while an error is the latest notice.
pub fn tooltip(
    i18n: &I18n,
    locale: Locale,
    mode: InputMode,
    skin: &str,
    locked: bool,
    error: Option<&str>,
) -> String {
    if let Some(message) = error {
        // One line: a multi-line error reads as its first line.
        let message = message.lines().next().unwrap_or_default();
        return i18n.tr_in(locale, "tray-tooltip-error", &[("message", message.into())]);
    }
    let mode = i18n.t_in(
        locale,
        match mode {
            InputMode::Compose => "mode-compose",
            InputMode::Mirror => "mode-mirror",
            InputMode::Script => "mode-script",
        },
    );
    let mut out = i18n.tr_in(
        locale,
        "tray-tooltip",
        &[("mode", mode.as_str().into()), ("skin", skin.into())],
    );
    if locked {
        out.push_str(" · 🔒");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_handler_keeps_tray_and_overlay_targets_separate() {
        let _guard = MENU_ACTIONS_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let id_input = MenuId::new("test.input");
        let id_display = MenuId::new("test.display");
        let id_lock = MenuId::new("test.lock");
        let id_quick = MenuId::new("test.quick");
        let id_settings = MenuId::new("test.settings");
        let id_quit = MenuId::new("test.quit");
        let id_overlay = MenuId::new("test.overlay");

        register_menu_action(&id_input, MenuAction::ToggleWindow(AppWindow::Input));
        register_menu_action(
            &id_display,
            MenuAction::ToggleWindow(AppWindow::Overlay(OverlayId::Display)),
        );
        register_menu_action(&id_lock, MenuAction::ToggleLock);
        register_menu_action(&id_quick, MenuAction::QuickInput);
        register_menu_action(&id_settings, MenuAction::OpenSettings);
        register_menu_action(&id_quit, MenuAction::Quit);
        register_menu_action(
            &id_overlay,
            MenuAction::Overlay {
                id: crate::windows::OverlayId::Display,
                action: super::super::overlay_menu::Action::Close,
            },
        );

        assert!(matches!(
            dispatch_menu_id(&id_input),
            Some(Msg::Window(WindowMsg::Toggle(AppWindow::Input)))
        ));
        assert!(matches!(
            dispatch_menu_id(&id_display),
            Some(Msg::Window(WindowMsg::Toggle(AppWindow::Overlay(
                OverlayId::Display
            ))))
        ));
        assert!(matches!(
            dispatch_menu_id(&id_lock),
            Some(Msg::Hotkey(GlobalAction::ToggleLock))
        ));
        assert!(matches!(
            dispatch_menu_id(&id_quick),
            Some(Msg::Hotkey(GlobalAction::QuickInput))
        ));
        assert!(matches!(
            dispatch_menu_id(&id_settings),
            Some(Msg::Window(WindowMsg::OpenSettings))
        ));
        assert!(matches!(dispatch_menu_id(&id_quit), Some(Msg::Quit)));
        assert!(matches!(
            dispatch_menu_id(&id_overlay),
            Some(Msg::Window(WindowMsg::OverlayAction(
                crate::windows::OverlayId::Display,
                super::super::overlay_menu::Action::Close
            )))
        ));
        assert!(dispatch_menu_id(&MenuId::new("test.unknown")).is_none());

        for id in [
            &id_input,
            &id_display,
            &id_lock,
            &id_quick,
            &id_settings,
            &id_quit,
            &id_overlay,
        ] {
            unregister_menu_action(id);
        }
    }

    #[test]
    fn six_core_tray_actions_cover_expected_messages() {
        let core_actions = [
            MenuAction::ToggleWindow(AppWindow::Input),
            MenuAction::ToggleWindow(AppWindow::Overlay(OverlayId::Display)),
            MenuAction::ToggleLock,
            MenuAction::QuickInput,
            MenuAction::OpenSettings,
            MenuAction::Quit,
        ];
        assert_eq!(core_actions.len(), 6);
        for action in core_actions {
            let _ = action.into_msg();
        }
    }

    #[test]
    fn icon_sizes_come_from_the_ico() {
        for px in [16, 20, 24, 32, 48, 256] {
            let img = image_at(px).expect("ico entry");
            assert_eq!(img.dimensions(), (px, px));
        }
    }

    #[test]
    fn tooltips_name_mode_skin_lock_and_errors() {
        let i18n = I18n::new();
        let t = tooltip(&i18n, Locale::EnUs, InputMode::Mirror, "Halo", true, None);
        assert!(t.starts_with("NanaType — Live mirror · Halo"), "{t}");
        assert!(t.ends_with("🔒"), "{t}");
        let e = tooltip(
            &i18n,
            Locale::EnUs,
            InputMode::Compose,
            "Halo",
            false,
            Some("VTS refused\nmore"),
        );
        assert!(e.starts_with("NanaType · ⚠"), "{e}");
        assert!(e.contains("VTS refused") && !e.contains("more"), "{e}");
        let long = truncate(&"x".repeat(400));
        assert!(long.encode_utf16().count() <= TOOLTIP_MAX);
    }

    #[test]
    fn badges_draw_over_the_icon_at_every_size() {
        for px in [16, 20, 24, 32, 48] {
            let base = image_at(px).expect("icon");
            assert_eq!(base.width(), px);
            assert_eq!(badged(&base, Badge::default()), base, "{px}: plain");
            let at = |img: &image::RgbaImage, ux: f32, uy: f32| {
                let s = px as f32 / 16.0;
                img.get_pixel((ux * s) as u32, (uy * s) as u32).0
            };
            let dot = badged(
                &base,
                Badge {
                    mirroring: true,
                    ..Badge::default()
                },
            );
            assert_eq!(&at(&dot, 12.0, 12.0)[..3], &DOT, "{px}: dot");
            let lock = badged(
                &base,
                Badge {
                    locked: true,
                    ..Badge::default()
                },
            );
            assert_eq!(&at(&lock, 4.0, 13.0)[..3], &LOCK, "{px}: padlock");
            let grey = badged(
                &base,
                Badge {
                    hidden: true,
                    ..Badge::default()
                },
            );
            assert!(
                grey.pixels()
                    .zip(base.pixels())
                    .all(|(g, b)| g.0[0] == g.0[1] && g.0[1] == g.0[2] && g.0[3] <= b.0[3]),
                "{px}: greyed"
            );
        }
    }
}
