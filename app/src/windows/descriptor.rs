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
            let img = image::load_from_memory(include_bytes!("../../assets/tray-64.png"))
                .ok()?
                .into_rgba8();
            let (w, h) = img.dimensions();
            Some((img.into_raw(), w, h))
        })
        .clone()?;
    nana_ui_platform::WindowIcon::from_rgba(rgba, w, h).ok()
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
            d.focus_on_show = false;
            d.constrain_to_work_area = true;
            d.resizable = kind.overlay(s).is_some_and(|o| o.lock != Lock::Locked);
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

/// Native window descriptor for a dynamic custom scene overlay (`overlays.custom`).
pub fn descriptor_custom(
    cfg: &nanatype_settings::SceneOverlayConfig,
    title: &str,
    size: (f32, f32),
) -> WindowDescriptor {
    let mut d = WindowDescriptor::new(title).initial_size(f64::from(size.0), f64::from(size.1));
    d.tag = Some(format!("nt.custom.{}", cfg.id).into());
    d.icon = icon();
    d.transparent = !debug_opaque();
    d.shadow = nana_ui::WindowShadow::None;
    d.always_on_top = cfg.overlay.always_on_top;
    d.skip_taskbar = true;
    d.role = WindowRole::Tool;
    d.focus_on_show = false;
    d.constrain_to_work_area = true;
    d.resizable = cfg.overlay.lock != Lock::Locked;
    d.system_caption = false;
    d.minimum_size = OVERLAY_MIN;
    d.visible = false;
    d
}
