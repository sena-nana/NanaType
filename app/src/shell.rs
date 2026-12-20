//! Handing things to the system: the file manager, the browser and the
//! native title bar.

use nana_ui::DesktopWindowHandleExt as _;

/// Open a folder (or file) in the system file manager.
pub fn reveal(path: &std::path::Path) {
    let _ = std::fs::create_dir_all(path);
    #[cfg(windows)]
    let _ = std::process::Command::new("explorer").arg(path).spawn();
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(path).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let _ = std::process::Command::new("xdg-open").arg(path).spawn();
}

/// Open a web page in the default browser.
pub fn open_url(url: &str) {
    #[cfg(windows)]
    let _ = std::process::Command::new("explorer").arg(url).spawn();
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(url).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let _ = std::process::Command::new("xdg-open").arg(url).spawn();
}

/// Start a downloaded installer or elevation-requiring helper.
pub fn launch_installer(path: &std::path::Path) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        use windows::Win32::UI::Shell::ShellExecuteW;
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
        use windows::core::{HSTRING, PCWSTR, w};
        let file = HSTRING::from(path.as_os_str());
        // SAFETY: every string outlives the ShellExecuteW call.
        let code = unsafe {
            ShellExecuteW(
                None,
                w!("open"),
                &file,
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            )
        };
        let code = code.0 as isize;
        if code <= 32 {
            let last = std::io::Error::last_os_error();
            if last.raw_os_error() == Some(1223) || code == 5 {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::Interrupted,
                    "UAC cancelled",
                ));
            }
            return Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                format!("ShellExecuteW failed ({code})"),
            ));
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        std::process::Command::new(path).spawn()?;
        Ok(())
    }
}

/// Paint a window's system title bar with `theme`'s background and text,
/// in dark mode when the background is dark (Windows 11; Windows 10 takes
/// only the dark mode). macOS takes the background and the dark mode, which
/// also picks the title's ink. Other systems keep their own title bar.
pub fn tint_caption(handle: &nana_ui::WindowHandle, theme: &nana_ui::CompiledTheme) {
    let p = theme.palette();
    let rgb = |c: nana_ui_core::SemanticColor| {
        let b = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        [b(c.r), b(c.g), b(c.b)]
    };
    let (bg, text) = (rgb(p.background), rgb(p.text));
    let luma = 0.2126 * f32::from(bg[0]) + 0.7152 * f32::from(bg[1]) + 0.0722 * f32::from(bg[2]);
    let dark = luma < 128.0;
    drop(handle.with_native_handle(move |h| {
        #[cfg(windows)]
        if let raw_window_handle::RawWindowHandle::Win32(w) = h.as_raw() {
            caption_colors(w.hwnd.get(), bg, text, dark);
        }
        #[cfg(target_os = "macos")]
        if let raw_window_handle::RawWindowHandle::AppKit(w) = h.as_raw() {
            // SAFETY: the platform hands over its live content NSView on the
            // main thread.
            let view = unsafe { w.ns_view.cast::<objc2_app_kit::NSView>().as_ref() };
            // AppKit takes the title's ink from the dark mode.
            let _ = text;
            caption_colors(view, bg, dark);
        }
        #[cfg(not(any(windows, target_os = "macos")))]
        let _ = (h, bg, text, dark);
    }));
}

#[cfg(target_os = "macos")]
fn caption_colors(view: &objc2_app_kit::NSView, bg: [u8; 3], dark: bool) {
    use objc2_app_kit::{
        NSAppearance, NSAppearanceCustomization, NSAppearanceNameAqua, NSAppearanceNameDarkAqua,
        NSColor,
    };
    let Some(window) = view.window() else {
        return;
    };
    let channel = |v: u8| f64::from(v) / 255.0;
    // A transparent title bar shows the window's background behind it.
    window.setTitlebarAppearsTransparent(true);
    window.setBackgroundColor(Some(&NSColor::colorWithSRGBRed_green_blue_alpha(
        channel(bg[0]),
        channel(bg[1]),
        channel(bg[2]),
        1.0,
    )));
    // The frame view draws the title and the traffic lights. The window's
    // own appearance stays unset: winit reports the system's light and dark
    // changes only while nothing overrides it.
    // SAFETY: the content view's superview is the window's frame view, an
    // ordinary NSView that the window keeps alive.
    if let Some(frame) = unsafe { view.superview() } {
        // SAFETY: AppKit exports both names as constant NSStrings.
        let name = unsafe {
            if dark {
                NSAppearanceNameDarkAqua
            } else {
                NSAppearanceNameAqua
            }
        };
        frame.setAppearance(NSAppearance::appearanceNamed(name).as_deref());
    }
}

#[cfg(windows)]
fn caption_colors(hwnd: isize, bg: [u8; 3], text: [u8; 3], dark: bool) {
    use windows::Win32::Foundation::{COLORREF, HWND};
    use windows::Win32::Graphics::Dwm::{
        DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute,
    };
    let hwnd = HWND(hwnd as *mut core::ffi::c_void);
    let colorref =
        |[r, g, b]: [u8; 3]| COLORREF(u32::from(r) | u32::from(g) << 8 | u32::from(b) << 16);
    // A Win32 `BOOL`.
    let dark = i32::from(dark);
    let caption = colorref(bg);
    let text = colorref(text);
    // SAFETY: `hwnd` is the live window the platform handed us on its own
    // thread; each attribute is read from a local of the documented size.
    // Failures (older Windows) leave the default title bar.
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            std::ptr::from_ref(&dark).cast(),
            std::mem::size_of_val(&dark) as u32,
        );
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_CAPTION_COLOR,
            std::ptr::from_ref(&caption).cast(),
            std::mem::size_of_val(&caption) as u32,
        );
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_TEXT_COLOR,
            std::ptr::from_ref(&text).cast(),
            std::mem::size_of_val(&text) as u32,
        );
    }
}

/// Snap distance from a monitor work-area edge in logical pixels.
pub const EDGE_SNAP_DISTANCE: f64 = 16.0;

/// Snap `rect` (`[x, y, w, h]`) to `work_area` (`[wx, wy, ww, wh]`) edges
/// when within `threshold`. `insets` (`[left, top, right, bottom]`) accounts
/// for invisible OS frame borders so visible edges align flush.
/// Returns the snapped `[x, y]`.
pub fn snap_rect_edges(
    rect: [f64; 4],
    work_area: [f64; 4],
    insets: [f64; 4],
    threshold: f64,
) -> [f64; 2] {
    let [mut x, mut y, w, h] = rect;
    let [wx, wy, ww, wh] = work_area;
    if !threshold.is_finite() || threshold <= 0.0 || ww <= 0.0 || wh <= 0.0 {
        return [x, y];
    }
    let [il, it, ir, ib] = insets;
    if ((x + il) - wx).abs() <= threshold {
        x = wx - il;
    } else if ((x + w - ir) - (wx + ww)).abs() <= threshold {
        x = wx + ww + ir - w;
    }
    if ((y + it) - wy).abs() <= threshold {
        y = wy - it;
    } else if ((y + h - ib) - (wy + wh)).abs() <= threshold {
        y = wy + wh + ib - h;
    }
    [x, y]
}

/// Install or remove live screen-edge magnetic snapping on `handle`.
pub fn configure_edge_snap(handle: &nana_ui::WindowHandle, enabled: bool) {
    #[cfg(windows)]
    drop(handle.with_native_handle(move |h| {
        if let raw_window_handle::RawWindowHandle::Win32(w) = h.as_raw() {
            win32_edge_snap::configure(w.hwnd.get(), enabled);
        }
    }));
    #[cfg(not(windows))]
    let _ = (handle, enabled);
}

#[cfg(windows)]
mod win32_edge_snap {
    use std::cell::Cell;

    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
    use windows::Win32::Graphics::Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromRect,
    };
    use windows::Win32::UI::HiDpi::GetDpiForWindow;
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_MENU};
    use windows::Win32::UI::Shell::{
        DefSubclassProc, GetWindowSubclass, RemoveWindowSubclass, SetWindowSubclass,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GetWindowRect, WM_DPICHANGED, WM_ENTERSIZEMOVE, WM_MOVING, WM_NCDESTROY, WM_STYLECHANGED,
        WM_THEMECHANGED,
    };

    use super::{EDGE_SNAP_DISTANCE, snap_rect_edges};

    const EDGE_SNAP_SUBCLASS_ID: usize = 0x4E54_534E;

    #[derive(Default)]
    pub(super) struct EdgeSnapState {
        // `(dpi, insets)` cached per HWND across `WM_MOVING` ticks so
        // `DwmGetWindowAttribute` + `GetWindowRect` run at most once per drag/DPI session.
        cached_insets: Cell<Option<(u32, [f64; 4])>>,
    }

    impl EdgeSnapState {
        pub(super) fn invalidate(&self) {
            self.cached_insets.set(None);
        }

        pub(super) fn resolve_insets(
            &self,
            dpi: u32,
            compute: impl FnOnce() -> [f64; 4],
        ) -> [f64; 4] {
            if let Some((cached_dpi, insets)) = self.cached_insets.get()
                && cached_dpi == dpi
            {
                return insets;
            }
            let insets = compute();
            self.cached_insets.set(Some((dpi, insets)));
            insets
        }
    }

    pub(super) fn configure(hwnd: isize, enabled: bool) {
        let hwnd = HWND(hwnd as *mut core::ffi::c_void);
        // SAFETY: `hwnd` is a live window handle handed to us on its UI thread,
        // and any state pointer stored under `EDGE_SNAP_SUBCLASS_ID` is owned by
        // this subclass until `RemoveWindowSubclass` succeeds here or in `WM_NCDESTROY`.
        unsafe {
            let mut existing_ref = 0usize;
            let installed = GetWindowSubclass(
                hwnd,
                Some(edge_snap_proc),
                EDGE_SNAP_SUBCLASS_ID,
                Some(&mut existing_ref),
            )
            .as_bool();
            if enabled {
                if !installed {
                    let state = Box::into_raw(Box::new(EdgeSnapState::default()));
                    if !SetWindowSubclass(
                        hwnd,
                        Some(edge_snap_proc),
                        EDGE_SNAP_SUBCLASS_ID,
                        state as usize,
                    )
                    .as_bool()
                    {
                        drop(Box::from_raw(state));
                    }
                }
            } else if installed
                && RemoveWindowSubclass(hwnd, Some(edge_snap_proc), EDGE_SNAP_SUBCLASS_ID).as_bool()
                && existing_ref != 0
            {
                drop(Box::from_raw(existing_ref as *mut EdgeSnapState));
            }
        }
    }

    fn invisible_insets(hwnd: HWND, scale: f64) -> [f64; 4] {
        let max_inset = (32.0 * scale).round() as i32;
        let (mut outer, mut frame) = (RECT::default(), RECT::default());
        // SAFETY: plain queries on a live window with local output structs.
        let ok = unsafe {
            GetWindowRect(hwnd, &mut outer).is_ok()
                && DwmGetWindowAttribute(
                    hwnd,
                    DWMWA_EXTENDED_FRAME_BOUNDS,
                    std::ptr::from_mut(&mut frame).cast(),
                    std::mem::size_of_val(&frame) as u32,
                )
                .is_ok()
        };
        if !ok {
            return [0.0; 4];
        }
        let clamp = |delta: i32| {
            if (0..=max_inset).contains(&delta) {
                f64::from(delta)
            } else {
                0.0
            }
        };
        [
            clamp(frame.left - outer.left),
            clamp(frame.top - outer.top),
            clamp(outer.right - frame.right),
            clamp(outer.bottom - frame.bottom),
        ]
    }

    unsafe extern "system" fn edge_snap_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        uid: usize,
        _ref_data: usize,
    ) -> LRESULT {
        let ref_data = _ref_data;
        if msg == WM_NCDESTROY {
            // SAFETY: removing our own subclass during window teardown; once
            // removed no further callback can observe `ref_data`.
            let removed =
                unsafe { RemoveWindowSubclass(hwnd, Some(edge_snap_proc), uid) }.as_bool();
            let result = unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) };
            if removed && ref_data != 0 {
                // SAFETY: `ref_data` came from `Box::into_raw(Box::new(EdgeSnapState::default()))`.
                unsafe { drop(Box::from_raw(ref_data as *mut EdgeSnapState)) };
            }
            return result;
        }
        // SAFETY: while installed and prior to `WM_NCDESTROY`, `ref_data` points
        // to the live `EdgeSnapState` allocated on the UI thread for this HWND.
        let state = (ref_data != 0).then(|| unsafe { &*(ref_data as *const EdgeSnapState) });
        if matches!(
            msg,
            WM_ENTERSIZEMOVE | WM_DPICHANGED | WM_STYLECHANGED | WM_THEMECHANGED
        ) && let Some(state) = state
        {
            state.invalidate();
        }
        if msg == WM_MOVING && lparam.0 != 0 {
            // Holding Alt temporarily bypasses magnetic snapping.
            // SAFETY: `GetKeyState` reads virtual key state with no pointers.
            let alt_down = (unsafe { GetKeyState(i32::from(VK_MENU.0)) } as u16 & 0x8000) != 0;
            if !alt_down {
                // SAFETY: for `WM_MOVING`, `lparam` points to a mutable `RECT` owned by the move loop.
                let rect = unsafe { &mut *(lparam.0 as *mut RECT) };
                // SAFETY: `rect` is valid and `mi` is initialized with `cbSize`.
                let monitor = unsafe { MonitorFromRect(rect, MONITOR_DEFAULTTONEAREST) };
                let mut mi = MONITORINFO {
                    cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                    ..Default::default()
                };
                if !monitor.is_invalid() && unsafe { GetMonitorInfoW(monitor, &mut mi) }.as_bool() {
                    // SAFETY: plain query on a live HWND.
                    let dpi = unsafe { GetDpiForWindow(hwnd) };
                    let scale = if dpi > 0 { f64::from(dpi) / 96.0 } else { 1.0 };
                    let threshold = EDGE_SNAP_DISTANCE * scale;
                    let insets = state.map_or_else(
                        || invisible_insets(hwnd, scale),
                        |s| s.resolve_insets(dpi, || invisible_insets(hwnd, scale)),
                    );
                    let w = f64::from(rect.right - rect.left);
                    let h = f64::from(rect.bottom - rect.top);
                    let work = mi.rcWork;
                    let work_area = [
                        f64::from(work.left),
                        f64::from(work.top),
                        f64::from(work.right - work.left),
                        f64::from(work.bottom - work.top),
                    ];
                    let [sx, sy] = snap_rect_edges(
                        [f64::from(rect.left), f64::from(rect.top), w, h],
                        work_area,
                        insets,
                        threshold,
                    );
                    let iw = rect.right - rect.left;
                    let ih = rect.bottom - rect.top;
                    rect.left = sx.round() as i32;
                    rect.top = sy.round() as i32;
                    rect.right = rect.left + iw;
                    rect.bottom = rect.top + ih;
                }
            }
        }
        // SAFETY: forward to next subclass / original wndproc.
        unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snap_rect_edges_aligns_near_edges_and_corners() {
        let work = [0.0, 0.0, 1920.0, 1032.0];
        let threshold = EDGE_SNAP_DISTANCE;

        // Left & top within threshold -> snaps to (0, 0).
        assert_eq!(
            snap_rect_edges([12.0, -10.0, 440.0, 520.0], work, [0.0; 4], threshold),
            [0.0, 0.0]
        );
        // Right & bottom within threshold -> snaps flush to (1920 - 440, 1032 - 520).
        assert_eq!(
            snap_rect_edges([1470.0, 524.0, 440.0, 520.0], work, [0.0; 4], threshold),
            [1480.0, 512.0]
        );
        // Outside threshold -> unchanged.
        assert_eq!(
            snap_rect_edges([40.0, 40.0, 440.0, 520.0], work, [0.0; 4], threshold),
            [40.0, 40.0]
        );
    }

    #[test]
    fn snap_rect_edges_respects_secondary_monitors_insets_and_invalid_thresholds() {
        // Secondary monitor with negative x origin and top offset.
        let work = [-1920.0, 40.0, 1920.0, 1040.0];
        assert_eq!(
            snap_rect_edges([-1910.0, 50.0, 440.0, 520.0], work, [0.0; 4], 16.0),
            [-1920.0, 40.0]
        );
        assert_eq!(
            snap_rect_edges([-450.0, 550.0, 440.0, 520.0], work, [0.0; 4], 16.0),
            [-440.0, 560.0]
        );

        // Non-zero invisible OS border insets align the visible edge flush.
        let insets = [7.0, 0.0, 7.0, 7.0];
        assert_eq!(
            snap_rect_edges(
                [3.0, 100.0, 440.0, 520.0],
                [0.0, 0.0, 1920.0, 1032.0],
                insets,
                16.0
            ),
            [-7.0, 100.0]
        );
        assert_eq!(
            snap_rect_edges(
                [1480.0, 520.0, 440.0, 520.0],
                [0.0, 0.0, 1920.0, 1032.0],
                insets,
                16.0
            ),
            [1487.0, 519.0]
        );

        // Zero, negative, or NaN thresholds are no-ops.
        for bad in [0.0, -5.0, f64::NAN, f64::INFINITY] {
            assert_eq!(
                snap_rect_edges(
                    [5.0, 5.0, 440.0, 520.0],
                    [0.0, 0.0, 1920.0, 1032.0],
                    [0.0; 4],
                    bad
                ),
                [5.0, 5.0]
            );
        }
    }

    #[cfg(windows)]
    #[test]
    fn edge_snap_state_reuses_same_dpi_and_invalidates_cleanly() {
        let state = win32_edge_snap::EdgeSnapState::default();
        let mut calls = 0usize;
        let first = state.resolve_insets(96, || {
            calls += 1;
            [7.0, 0.0, 7.0, 7.0]
        });
        let second = state.resolve_insets(96, || {
            calls += 1;
            [0.0; 4]
        });
        assert_eq!(first, [7.0, 0.0, 7.0, 7.0]);
        assert_eq!(second, first);
        assert_eq!(calls, 1);

        // DPI change misses cache and recomputes.
        let scaled = state.resolve_insets(144, || {
            calls += 1;
            [11.0, 0.0, 11.0, 11.0]
        });
        assert_eq!(scaled, [11.0, 0.0, 11.0, 11.0]);
        assert_eq!(calls, 2);

        state.invalidate();
        let recomputed = state.resolve_insets(144, || {
            calls += 1;
            [12.0, 0.0, 12.0, 12.0]
        });
        assert_eq!(recomputed, [12.0, 0.0, 12.0, 12.0]);
        assert_eq!(calls, 3);
    }
}
