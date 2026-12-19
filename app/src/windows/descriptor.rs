use super::*;
pub(super) const SETTINGS_SIZE: (f32, f32) = (920.0, 660.0);
const SETTINGS_MIN: (f64, f64) = (720.0, 480.0);

pub fn input_is_translucent(s: &Settings) -> bool {
    !debug_opaque() && s.general.input_opacity < 1.0 - 1e-4
}

/// Development aid: `NANATYPE_OPAQUE=1` paints overlays on a solid
/// background so a screen grab of their rectangle shows only NanaType.
pub fn debug_opaque() -> bool {
    cfg!(debug_assertions) && std::env::var_os("NANATYPE_OPAQUE").is_some()
}

pub fn zoom(win: &AppWindow, s: &Settings, system_text: Option<f32>) -> f32 {
    match win {
        AppWindow::Overlay(_) => 1.0,
        _ => s.accessibility.zoom(system_text),
    }
}

/// The smallest the app's own windows may be at `zoom`: as designed, zoomed,
/// so their content is never laid out smaller than it was made for.
/// Broadcast windows have no minimum here.
pub fn minimum_size(win: &AppWindow, zoom: f32) -> Option<(f64, f64)> {
    let base = match win {
        AppWindow::Input => INPUT_MIN,
        AppWindow::Script => SCRIPT_MIN,
        AppWindow::Settings => SETTINGS_MIN,
        AppWindow::Quick => (f64::from(QUICK_SIZE.0), f64::from(QUICK_SIZE.1)),
        AppWindow::TrayHint => (f64::from(TRAY_HINT_SIZE.0), f64::from(TRAY_HINT_SIZE.1)),
        AppWindow::Overlay(_) => return None,
    };
    let zoom = f64::from(zoom);
    Some(((base.0 * zoom).round(), (base.1 * zoom).round()))
}

/// The size an app's own window opens at, at `zoom`; `None` for broadcast
/// windows.
pub fn own_size(win: &AppWindow, zoom: f32) -> Option<(f32, f32)> {
    let size = match win {
        AppWindow::Input => INPUT_SIZE,
        AppWindow::Script => SCRIPT_SIZE,
        AppWindow::Settings => SETTINGS_SIZE,
        AppWindow::Quick => QUICK_SIZE,
        AppWindow::TrayHint => TRAY_HINT_SIZE,
        AppWindow::Overlay(_) => return None,
    };
    let (w, h) = minimum_size(win, zoom)?;
    Some((size.0.max(w as f32), size.1.max(h as f32)))
}

/// Logical size of a window for the current skin and settings.
pub fn size_of(win: &AppWindow, skin: &PreparedSkin, s: &Settings) -> (f32, f32) {
    match win {
        AppWindow::Overlay(overlay) => canvas::size_of(overlay, skin, s),
        _ => own_size(win, zoom(win, s, None)).expect("non-overlay has own size"),
    }
}

/// The app icon for window title bars and the taskbar.
pub fn icon() -> Option<nana_ui_platform::WindowIcon> {
    static ICON: std::sync::OnceLock<Option<(Vec<u8>, u32, u32)>> = std::sync::OnceLock::new();
    let (rgba, w, h) = ICON
        .get_or_init(|| {
            let img = image::load_from_memory(include_bytes!("../../assets/tray-64.png"))
                .ok()?
                .into_rgba8();
            let (w, h) = img.dimensions();
            Some((img.into_raw(), w, h))
        })
        .clone()?;
    nana_ui_platform::WindowIcon::from_rgba(rgba, w, h).ok()
}

pub fn descriptor(
    win: &AppWindow,
    title: &str,
    skin: &PreparedSkin,
    s: &Settings,
) -> WindowDescriptor {
    let size = size_of(win, skin, s);
    descriptor_for(win, title, size, skin, s)
}

/// The primary window is created before the asynchronous display service starts.
#[cfg(windows)]
pub(crate) fn place_startup_input(
    d: &mut WindowDescriptor,
    paths: &crate::paths::Paths,
    s: &Settings,
) {
    use windows::Win32::Foundation::{LPARAM, RECT};
    use windows::Win32::Graphics::Gdi::{
        EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO, MONITORINFOEXW,
    };
    use windows::Win32::UI::HiDpi::{
        DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForMonitor, MDT_EFFECTIVE_DPI,
        SetThreadDpiAwarenessContext,
    };
    use windows::core::BOOL;

    unsafe extern "system" fn collect(
        monitor: HMONITOR,
        _dc: HDC,
        _rect: *mut RECT,
        data: LPARAM,
    ) -> BOOL {
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        // SAFETY: info is a writable MONITORINFOEXW with its size initialized.
        if unsafe { GetMonitorInfoW(monitor, &mut info as *mut _ as *mut MONITORINFO) }.as_bool() {
            // SAFETY: EnumDisplayMonitors calls this synchronously with our vector.
            let monitors = unsafe { &mut *(data.0 as *mut Vec<(HMONITOR, MONITORINFOEXW)>) };
            monitors.push((monitor, info));
        }
        BOOL(1)
    }

    // SAFETY: temporarily use physical desktop coordinates before winit sets DPI awareness.
    let previous_dpi =
        unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let mut native = Vec::<(HMONITOR, MONITORINFOEXW)>::new();
    // SAFETY: the callback only borrows native during this synchronous call.
    let _ = unsafe {
        EnumDisplayMonitors(
            None,
            None,
            Some(collect),
            LPARAM(&mut native as *mut _ as isize),
        )
    };
    let Some((primary, _)) = native
        .iter()
        .find(|(_, info)| info.monitorInfo.dwFlags & 1 != 0)
        .or_else(|| native.first())
    else {
        // SAFETY: restore the calling thread's previous DPI context.
        unsafe { SetThreadDpiAwarenessContext(previous_dpi) };
        return;
    };
    let (mut dpi_x, mut dpi_y) = (96, 96);
    // SAFETY: the monitor is from enumeration and both output pointers are valid.
    let scale = if unsafe { GetDpiForMonitor(*primary, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) }
        .is_ok()
    {
        f64::from(dpi_x) / 96.0
    } else {
        1.0
    };
    // SAFETY: restore the calling thread's previous DPI context.
    unsafe { SetThreadDpiAwarenessContext(previous_dpi) };
    let mut manager = WindowManager::default();
    manager.monitors = native
        .iter()
        .map(|(_, info)| {
            let rect = info.monitorInfo.rcMonitor;
            let width = rect.right - rect.left;
            let height = rect.bottom - rect.top;
            let end = info
                .szDevice
                .iter()
                .position(|c| *c == 0)
                .unwrap_or(info.szDevice.len());
            MonitorInfo {
                key: nanatype_settings::MonitorKey(format!(
                    "{}|{width}x{height}",
                    String::from_utf16_lossy(&info.szDevice[..end])
                )),
                // Match the logical desktop coordinates used by request_displays.
                work_area: [
                    f64::from(rect.left) / scale,
                    f64::from(rect.top) / scale,
                    f64::from(width) / scale,
                    (f64::from(height) - 48.0) / scale,
                ],
                primary: info.monitorInfo.dwFlags & 1 != 0,
            }
        })
        .collect();
    manager.geometry = std::fs::read(paths.geometry())
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    if let Some(frame) = manager.initial_frame(
        &AppWindow::Input,
        (d.initial_size.0 as f32, d.initial_size.1 as f32),
        s,
        None,
        None,
    ) {
        d.initial_position = Some((frame.x, frame.y));
        d.initial_size = (frame.w, frame.h);
    }
}

/// Native window descriptor for any [`AppWindow`] (built-in or custom overlay).
pub fn descriptor_for(
    win: &AppWindow,
    title: &str,
    size: (f32, f32),
    _skin: &PreparedSkin,
    s: &Settings,
) -> WindowDescriptor {
    let (w, h) = size;
    let mut d = WindowDescriptor::new(title).initial_size(f64::from(w), f64::from(h));
    d.tag = Some(win.tag().into_owned().into());
    d.icon = icon();
    match win {
        AppWindow::Input => {
            d.minimum_size = minimum_size(&AppWindow::Input, zoom(&AppWindow::Input, s, None))
                .unwrap_or(INPUT_MIN);
            d.system_caption = false;
            d.resizable = true;
            d.focus_on_show = true;
            d.always_on_top = s.input.always_on_top;
            d.constrain_to_work_area = true;
            d.role = WindowRole::Main;
            // Composition target keeps live switching between Solid (100% opacity)
            // and Transparent (<100% opacity) smooth without recreating the window.
            d.surface = WindowSurfacePreference::Composition;
            // Restore the frame before showing it, like the chat panel.
            d.visible = false;
        }
        AppWindow::Script => {
            d.minimum_size = minimum_size(&AppWindow::Script, zoom(&AppWindow::Script, s, None))
                .unwrap_or(SCRIPT_MIN);
            d.constrain_to_work_area = true;
            d.system_caption = false;
            d.resizable = true;
            d.visible = false;
            d.focus_on_show = true;
            d.role = WindowRole::Main;
        }
        AppWindow::Settings => {
            d.minimum_size =
                minimum_size(&AppWindow::Settings, zoom(&AppWindow::Settings, s, None))
                    .unwrap_or(SETTINGS_MIN);
            // A large UI scale can ask for more than a small screen has.
            d.constrain_to_work_area = true;
            d.system_caption = true;
            d.resizable = true;
            d.visible = true;
            d.focus_on_show = true;
            d.role = WindowRole::Main;
        }
        AppWindow::Quick => {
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
        AppWindow::TrayHint => {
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
        AppWindow::Overlay(overlay) => {
            let cfg = overlay.window_config(s);
            d.transparent = !debug_opaque();
            d.shadow = nana_ui::WindowShadow::None;
            d.always_on_top = cfg.is_some_and(|o| o.always_on_top);
            d.skip_taskbar = true;
            d.role = WindowRole::Tool;
            d.focus_on_show = false;
            d.constrain_to_work_area = true;
            d.resizable = cfg.is_some_and(|o| o.lock != Lock::Locked);
            d.system_caption = false;
            // The descriptor default (760×520) is clamped down to whatever
            // size the window opens at, which freezes a broadcast window
            // there. A small floor still stops a resize from collapsing it.
            d.minimum_size = OVERLAY_MIN;
            // Shown once placed, so nothing flashes at the default origin.
            d.visible = false;
        }
    }
    d
}
