//! The windows and how settings map onto them.
//!
//! Each frame of state changes computes the *desired* native state of every
//! window from the settings and the skin, then [`WindowManager::reconcile`]
//! issues only the commands that differ from what was last applied.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};

use crate::canvas;
use nana_ui::{MaterialEffect, WindowDescriptor, WindowHandle, WindowShadow};
use nana_ui_platform::host::WindowCommand;
use nana_ui_platform::{WindowId, WindowRole, WindowSurfacePreference};
use nanatype_settings::{
    CaptureBackground, GeometryStore, InputPresence, Lock, MonitorInfo, NameSide, OverlaySettings,
    OverlayWindowConfig, Placement, Settings, SpoutOutput,
};
use nanatype_skin::{PreparedSkin, Skin};
use nanatype_template::{
    ResolvedTemplate, TEMPLATE_DANMAKU, TEMPLATE_DIALOGUE, TEMPLATE_HISTORY, TemplateSpec,
};

mod descriptor;
mod manager;
mod quick;

pub use descriptor::*;
pub(crate) use manager::set_input_visibility;
pub use manager::*;
pub use quick::*;

/// Base WindowId reserved for dynamically created custom scene overlays.
pub const CUSTOM_OVERLAY_WINDOW_ID_BASE: u64 = 1000;

/// Height of the input window's compact authoring toolbar inside the composer card.
pub const TOOLBAR_H: f32 = 34.0;
pub const INPUT_SIZE: (f32, f32) = (480.0, 560.0);
pub const INPUT_ACTIONS_H: f32 = 36.0;
pub const INPUT_MIN: (f64, f64) = (360.0, 380.0);
/// Companion script outline window default and minimum size.
pub const SCRIPT_SIZE: (f32, f32) = (400.0, 520.0);
pub const SCRIPT_MIN: (f64, f64) = (320.0, 360.0);
/// The quick input bar: one line, no chrome, plus transparent outer drop-shadow margin.
pub const QUICK_SIZE: (f32, f32) = (
    640.0 + 2.0 * crate::ui::kit::float_shadow::PAD_X,
    56.0 + crate::ui::kit::float_shadow::PAD_TOP + crate::ui::kit::float_shadow::PAD_BOTTOM,
);
/// The tray guide popup, plus transparent outer drop-shadow margin.
pub const TRAY_HINT_SIZE: (f32, f32) = (
    460.0 + 2.0 * crate::ui::kit::float_shadow::PAD_X,
    164.0 + crate::ui::kit::float_shadow::PAD_TOP + crate::ui::kit::float_shadow::PAD_BOTTOM,
);
/// Smallest a broadcast window may be dragged to.
pub const OVERLAY_MIN: (f64, f64) = (160.0, 96.0);

/// Static metadata describing a fixed [`AppWindow`] in one table.
#[derive(Debug, Clone, Copy)]
pub struct WindowMeta {
    pub id: WindowId,
    pub tag: &'static str,
    pub key: &'static str,
    pub title_key: &'static str,
    pub diag_code: u64,
}

const INPUT_META: WindowMeta = WindowMeta {
    id: WindowId::PRIMARY,
    tag: "nt.input",
    key: "input",
    title_key: "window-input",
    diag_code: 0,
};
const DISPLAY_META: WindowMeta = WindowMeta {
    id: WindowId(2),
    tag: "nt.display",
    key: "display",
    title_key: "window-display",
    diag_code: 1,
};
const LYRICS_META: WindowMeta = WindowMeta {
    id: WindowId(18),
    tag: "nt.lyrics",
    key: "lyrics",
    title_key: "window-lyrics",
    diag_code: 16,
};
const HISTORY_META: WindowMeta = WindowMeta {
    id: WindowId(3),
    tag: "nt.history",
    key: "history",
    title_key: "window-history",
    diag_code: 3,
};
const DANMAKU_META: WindowMeta = WindowMeta {
    id: WindowId(14),
    tag: "nt.danmaku",
    key: "danmaku",
    title_key: "window-danmaku",
    diag_code: 12,
};
const SCRIPT_META: WindowMeta = WindowMeta {
    id: WindowId(17),
    tag: "nt.script",
    key: "script",
    title_key: "window-script",
    diag_code: 15,
};
const SETTINGS_META: WindowMeta = WindowMeta {
    id: WindowId(4),
    tag: "nt.settings",
    key: "settings",
    title_key: "window-settings",
    diag_code: 4,
};
const QUICK_META: WindowMeta = WindowMeta {
    id: WindowId(7),
    tag: "nt.quick",
    key: "quick",
    title_key: "window-quick",
    diag_code: 5,
};
const TRAY_HINT_META: WindowMeta = WindowMeta {
    id: WindowId(15),
    tag: "nt.tray_hint",
    key: "tray_hint",
    title_key: "window-tray-hint",
    diag_code: 13,
};

/// Canonical overlay identifier shared across window management, scene rendering,
/// host, output, and OBS.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum OverlayId {
    Display,
    History,
    Danmaku,
    Lyrics,
    Custom(String),
}

impl OverlayId {
    pub const BUILTINS: [Self; 4] = [Self::Display, Self::History, Self::Danmaku, Self::Lyrics];

    pub const fn fixed_id(&self) -> Option<WindowId> {
        match self.fixed_meta() {
            Some(meta) => Some(meta.id),
            None => None,
        }
    }

    pub const fn from_fixed_id(id: WindowId) -> Option<Self> {
        const DISPLAY_ID: u64 = DISPLAY_META.id.0;
        const LYRICS_ID: u64 = LYRICS_META.id.0;
        const HISTORY_ID: u64 = HISTORY_META.id.0;
        const DANMAKU_ID: u64 = DANMAKU_META.id.0;
        match id.0 {
            DISPLAY_ID => Some(Self::Display),
            LYRICS_ID => Some(Self::Lyrics),
            HISTORY_ID => Some(Self::History),
            DANMAKU_ID => Some(Self::Danmaku),
            _ => None,
        }
    }

    const fn fixed_meta(&self) -> Option<WindowMeta> {
        match self {
            Self::Display => Some(DISPLAY_META),
            Self::History => Some(HISTORY_META),
            Self::Danmaku => Some(DANMAKU_META),
            Self::Lyrics => Some(LYRICS_META),
            Self::Custom(_) => None,
        }
    }

    pub const fn is_builtin(&self) -> bool {
        !matches!(self, Self::Custom(_))
    }

    pub fn all_in(s: &Settings) -> Vec<Self> {
        let mut all = Self::BUILTINS.to_vec();
        all.extend(s.overlays.custom.iter().map(|c| Self::Custom(c.id.clone())));
        all
    }

    pub fn key(&self) -> Cow<'_, str> {
        match self.fixed_meta() {
            Some(meta) => Cow::Borrowed(meta.key),
            None => match self {
                Self::Custom(id) => Cow::Owned(format!("custom.{id}")),
                _ => unreachable!(),
            },
        }
    }

    /// The skin profile key of this window's own text
    /// ([`nanatype_settings::SkinPersonalization::surfaces`]).
    pub fn surface_key(&self) -> Cow<'_, str> {
        self.key()
    }

    pub fn tag(&self) -> Cow<'_, str> {
        match self.fixed_meta() {
            Some(meta) => Cow::Borrowed(meta.tag),
            None => match self {
                Self::Custom(id) => Cow::Owned(format!("nt.custom.{id}")),
                _ => unreachable!(),
            },
        }
    }

    pub const fn diag_code(&self) -> u64 {
        match self.fixed_meta() {
            Some(meta) => meta.diag_code,
            None => 100,
        }
    }

    pub fn title(&self, s: &Settings, locale: crate::i18n::Locale) -> String {
        if let Some(meta) = self.fixed_meta() {
            return crate::ui::I18N.t_in(locale, meta.title_key);
        }
        let Self::Custom(id) = self else {
            unreachable!();
        };
        s.overlays
            .custom
            .iter()
            .find(|c| c.id == *id)
            .map(|c| {
                let trimmed = c.label.trim();
                if trimmed.is_empty() {
                    c.id.clone()
                } else {
                    c.label.clone()
                }
            })
            .unwrap_or_else(|| id.clone())
    }

    pub fn overlay_settings<'a>(&self, s: &'a Settings) -> Option<&'a OverlaySettings> {
        match self {
            Self::Display => Some(&s.overlays.display),
            Self::History => Some(&s.overlays.history),
            Self::Danmaku => Some(&s.overlays.danmaku),
            Self::Lyrics => Some(&s.overlays.lyrics),
            Self::Custom(_) => None,
        }
    }

    pub fn overlay_settings_mut<'a>(&self, s: &'a mut Settings) -> Option<&'a mut OverlaySettings> {
        match self {
            Self::Display => Some(&mut s.overlays.display),
            Self::History => Some(&mut s.overlays.history),
            Self::Danmaku => Some(&mut s.overlays.danmaku),
            Self::Lyrics => Some(&mut s.overlays.lyrics),
            Self::Custom(_) => None,
        }
    }

    pub fn window_config<'a>(&self, s: &'a Settings) -> Option<&'a OverlayWindowConfig> {
        match self {
            Self::Display => Some(&s.overlays.display.window),
            Self::History => Some(&s.overlays.history.window),
            Self::Danmaku => Some(&s.overlays.danmaku.window),
            Self::Lyrics => Some(&s.overlays.lyrics.window),
            Self::Custom(id) => s
                .overlays
                .custom
                .iter()
                .find(|c| c.id == *id)
                .map(|c| &c.overlay),
        }
    }

    pub fn window_config_mut<'a>(
        &self,
        s: &'a mut Settings,
    ) -> Option<&'a mut OverlayWindowConfig> {
        match self {
            Self::Display => Some(&mut s.overlays.display.window),
            Self::History => Some(&mut s.overlays.history.window),
            Self::Danmaku => Some(&mut s.overlays.danmaku.window),
            Self::Lyrics => Some(&mut s.overlays.lyrics.window),
            Self::Custom(id) => s
                .overlays
                .custom
                .iter_mut()
                .find(|c| c.id == *id)
                .map(|c| &mut c.overlay),
        }
    }

    pub fn skin_override<'a>(&self, s: &'a Settings) -> Option<&'a str> {
        self.window_config(s).and_then(|o| o.skin.as_deref())
    }

    pub fn template_id<'a>(&self, s: &'a Settings) -> Option<&'a str> {
        match self {
            Self::Custom(id) => s
                .overlays
                .custom
                .iter()
                .find(|c| c.id == *id)
                .map(|c| c.template.as_str()),
            _ => self.overlay_settings(s).and_then(|o| o.template.as_deref()),
        }
    }

    pub const fn standard_template(&self) -> Option<&'static str> {
        match self {
            Self::Display | Self::Lyrics => Some(TEMPLATE_DIALOGUE),
            Self::History => Some(TEMPLATE_HISTORY),
            Self::Danmaku => Some(TEMPLATE_DANMAKU),
            Self::Custom(_) => None,
        }
    }

    pub fn template<'a>(
        &self,
        s: &Settings,
        skin: &'a PreparedSkin,
        external: Option<&'a BTreeMap<String, TemplateSpec>>,
    ) -> Option<ResolvedTemplate<'a>> {
        self.template_with_owners(s, skin, external, None)
    }

    pub fn template_with_owners<'a>(
        &self,
        s: &Settings,
        skin: &'a PreparedSkin,
        external: Option<&'a BTreeMap<String, TemplateSpec>>,
        external_owners: Option<&'a BTreeMap<String, String>>,
    ) -> Option<ResolvedTemplate<'a>> {
        let force_universal = self
            .window_config(s)
            .is_some_and(|w| w.force_universal_template);
        match self.standard_template() {
            Some(standard) => Some(canvas::resolve_window_template_with_owners(
                self.template_id(s),
                standard,
                skin,
                external,
                external_owners,
                force_universal,
            )),
            None => {
                let id = self.template_id(s)?;
                canvas::resolve_overlay_template_with_owners(
                    id,
                    skin,
                    external,
                    external_owners,
                    force_universal,
                )
            }
        }
    }

    /// Whether this window's template draws the dialogue as a single-line
    /// subtitle bar (`<DisplayTrack single-line>`, as `nanatype.subtitle_line` does).
    pub fn single_line(
        &self,
        s: &Settings,
        skin: &PreparedSkin,
        external: Option<&BTreeMap<String, TemplateSpec>>,
    ) -> bool {
        self.template(s, skin, external)
            .is_some_and(|t| t.spec.single_line_display())
    }

    /// Vertical writing is the overlay's own switch; the skin only has to support it.
    pub fn vertical_text(&self, s: &Settings, skin: &Skin) -> bool {
        skin.dialogue.responsive.is_some() && self.window_config(s).is_some_and(|w| w.vertical_text)
    }

    /// Whether the name plate closes vertical text on the left instead of heading it on the right.
    pub fn name_on_left(&self, s: &Settings, skin: &Skin) -> bool {
        self.vertical_text(s, skin)
            && self
                .window_config(s)
                .is_some_and(|w| w.vertical_name_side == NameSide::Left)
    }

    pub fn output<'a>(&self, s: &'a Settings) -> Option<&'a SpoutOutput> {
        match self {
            Self::Display => Some(&s.output.display),
            Self::History => Some(&s.output.history),
            Self::Danmaku => Some(&s.output.danmaku),
            Self::Lyrics => Some(&s.output.lyrics),
            Self::Custom(id) => s.output.custom.get(id),
        }
    }

    pub fn output_mut<'a>(&self, s: &'a mut Settings) -> Option<&'a mut SpoutOutput> {
        match self {
            Self::Display => Some(&mut s.output.display),
            Self::History => Some(&mut s.output.history),
            Self::Danmaku => Some(&mut s.output.danmaku),
            Self::Lyrics => Some(&mut s.output.lyrics),
            Self::Custom(id) => s
                .overlays
                .custom
                .iter()
                .any(|c| c.id == *id)
                .then(|| s.output.custom.entry(id.clone()).or_default()),
        }
    }

    pub fn active_in(&self, s: &Settings) -> bool {
        match self {
            Self::Display | Self::History => true,
            Self::Danmaku => s.history.chat.separate,
            Self::Lyrics => lyrics_active(s),
            Self::Custom(id) => s.overlays.custom.iter().any(|c| c.id == *id),
        }
    }

    pub fn saved_size(&self, s: &Settings) -> Option<[f32; 2]> {
        self.window_config(s).and_then(|o| o.size)
    }

    #[cfg(test)]
    pub(crate) fn remember_size(&self, s: &mut Settings, size: [f32; 2]) {
        if let Some(o) = self.window_config_mut(s) {
            o.size = Some(size);
        }
    }

    #[cfg(test)]
    pub(crate) fn clear_saved_size(&self, s: &mut Settings) {
        if let Some(o) = self.window_config_mut(s) {
            o.size = None;
        }
    }

    pub fn material_for(&self, s: &Settings) -> MaterialEffect {
        let chroma = self
            .window_config(s)
            .is_some_and(|w| matches!(w.background, CaptureBackground::Chroma { .. }));
        if debug_opaque() || chroma {
            MaterialEffect::Solid
        } else {
            MaterialEffect::Transparent
        }
    }

    pub fn size_with_templates(
        &self,
        skin: &PreparedSkin,
        overlay_skins: &crate::ui::stage::OverlaySkins,
        external_templates: &BTreeMap<String, TemplateSpec>,
        s: &Settings,
    ) -> (f32, f32) {
        let eff_skin = overlay_skins
            .get(self)
            .map(|(sk, _)| sk.as_ref())
            .unwrap_or(skin);
        canvas::size_of_with_templates(self, eff_skin, s, Some(external_templates))
    }
}

/// Whether the display window shows the built-in single-line subtitle bar
/// (`nanatype.subtitle_line`): what the single-line switches show and set.
pub fn display_single_line(s: &Settings) -> bool {
    s.overlays.display.template.as_deref() == Some(nanatype_template::TEMPLATE_SUBTITLE_LINE)
}

/// Every window managed by [`WindowManager`]: app chrome plus any [`OverlayId`].
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum AppWindow {
    Input,
    Script,
    Settings,
    Quick,
    TrayHint,
    Overlay(OverlayId),
}

impl From<OverlayId> for AppWindow {
    fn from(id: OverlayId) -> Self {
        Self::Overlay(id)
    }
}

impl From<&OverlayId> for AppWindow {
    fn from(id: &OverlayId) -> Self {
        Self::Overlay(id.clone())
    }
}

impl From<&AppWindow> for AppWindow {
    fn from(win: &AppWindow) -> Self {
        win.clone()
    }
}

impl AppWindow {
    pub const INPUT_ID: WindowId = INPUT_META.id;
    pub const DISPLAY_ID: WindowId = DISPLAY_META.id;
    pub const HISTORY_ID: WindowId = HISTORY_META.id;
    pub const SETTINGS_ID: WindowId = SETTINGS_META.id;
    pub const QUICK_ID: WindowId = QUICK_META.id;
    pub const DANMAKU_ID: WindowId = DANMAKU_META.id;
    pub const TRAY_HINT_ID: WindowId = TRAY_HINT_META.id;
    pub const SCRIPT_ID: WindowId = SCRIPT_META.id;
    pub const LYRICS_ID: WindowId = LYRICS_META.id;

    /// All fixed windows in reconcile order (app chrome + built-in overlays).
    pub const FIXED: [Self; 9] = [
        Self::Input,
        Self::Overlay(OverlayId::Display),
        Self::Overlay(OverlayId::Lyrics),
        Self::Overlay(OverlayId::History),
        Self::Overlay(OverlayId::Danmaku),
        Self::Script,
        Self::Settings,
        Self::Quick,
        Self::TrayHint,
    ];

    const fn fixed_meta(&self) -> Option<WindowMeta> {
        match self {
            Self::Input => Some(INPUT_META),
            Self::Script => Some(SCRIPT_META),
            Self::Settings => Some(SETTINGS_META),
            Self::Quick => Some(QUICK_META),
            Self::TrayHint => Some(TRAY_HINT_META),
            Self::Overlay(id) => id.fixed_meta(),
        }
    }

    pub fn from_fixed_id(id: WindowId) -> Option<Self> {
        const INPUT_ID: u64 = INPUT_META.id.0;
        const SCRIPT_ID: u64 = SCRIPT_META.id.0;
        const SETTINGS_ID: u64 = SETTINGS_META.id.0;
        const QUICK_ID: u64 = QUICK_META.id.0;
        const TRAY_HINT_ID: u64 = TRAY_HINT_META.id.0;
        match id.0 {
            INPUT_ID => Some(Self::Input),
            SCRIPT_ID => Some(Self::Script),
            SETTINGS_ID => Some(Self::Settings),
            QUICK_ID => Some(Self::Quick),
            TRAY_HINT_ID => Some(Self::TrayHint),
            _ => OverlayId::from_fixed_id(id).map(Self::Overlay),
        }
    }

    pub const fn overlay(&self) -> Option<&OverlayId> {
        match self {
            Self::Overlay(id) => Some(id),
            _ => None,
        }
    }

    pub const fn fixed_id(&self) -> Option<WindowId> {
        match self.fixed_meta() {
            Some(meta) => Some(meta.id),
            None => None,
        }
    }

    pub fn key(&self) -> Cow<'_, str> {
        match self {
            Self::Overlay(id) => id.key(),
            _ => Cow::Borrowed(self.fixed_meta().expect("non-overlay has fixed meta").key),
        }
    }

    pub fn tag(&self) -> Cow<'_, str> {
        match self {
            Self::Overlay(id) => id.tag(),
            _ => Cow::Borrowed(self.fixed_meta().expect("non-overlay has fixed meta").tag),
        }
    }

    pub const fn diag_code(&self) -> u64 {
        match self.fixed_meta() {
            Some(meta) => meta.diag_code,
            None => 100,
        }
    }

    pub fn title(&self, s: &Settings, locale: crate::i18n::Locale) -> String {
        match self {
            Self::Overlay(id) => id.title(s, locale),
            _ => crate::ui::I18N.t_in(
                locale,
                self.fixed_meta()
                    .expect("non-overlay has fixed meta")
                    .title_key,
            ),
        }
    }

    pub fn window_config<'a>(&self, s: &'a Settings) -> Option<&'a OverlayWindowConfig> {
        match self {
            Self::Overlay(id) => id.window_config(s),
            Self::Input | Self::Script | Self::Settings | Self::Quick | Self::TrayHint => None,
        }
    }

    pub fn material(&self) -> MaterialEffect {
        match self {
            Self::Input | Self::Settings | Self::Script => MaterialEffect::Solid,
            Self::Quick | Self::TrayHint | Self::Overlay(_) if debug_opaque() => {
                MaterialEffect::Solid
            }
            Self::Quick | Self::TrayHint | Self::Overlay(_) => MaterialEffect::Transparent,
        }
    }

    pub fn material_for(&self, s: &Settings) -> MaterialEffect {
        match self {
            Self::Overlay(id) => id.material_for(s),
            Self::Input if input_is_translucent(s) => MaterialEffect::Transparent,
            _ => self.material(),
        }
    }

    pub const fn is_overlay(&self) -> bool {
        matches!(self, Self::Overlay(_))
    }
}

/// Whether the independent lyrics window or its Spout/Syphon output is active.
pub(crate) fn lyrics_active(s: &Settings) -> bool {
    s.lyrics.enabled || s.overlays.lyrics.visible || s.output.lyrics.enabled
}

#[cfg(test)]
mod tests {
    use super::manager::{COMPANION_GAP, TRAY_HINT_MARGIN};
    #[test]
    fn dragging_and_resetting_overlay_size_uses_single_window_config_source() {
        let skin = skin();
        let mut settings = Settings::default();
        OverlayId::Display.remember_size(&mut settings, [300.0, 160.0]);
        assert_eq!(
            size_of(&AppWindow::Overlay(OverlayId::Display), &skin, &settings),
            (300.0, 160.0)
        );
        assert_eq!(settings.overlays.display.size, Some([300.0, 160.0]));
        settings.skin.id = "other".into();
        assert_eq!(
            size_of(&AppWindow::Overlay(OverlayId::Display), &skin, &settings),
            (300.0, 160.0)
        );
        OverlayId::Display.clear_saved_size(&mut settings);
        assert_eq!(settings.overlays.display.size, None);
    }

    #[test]
    fn saved_sizes_persist_across_skins_without_skin_personalization_sizes() {
        let skin = skin();
        let mut s = Settings::default();
        s.overlays.display.size = Some([160.0, 96.0]);
        s.overlays.history.size = Some([300.0, 500.0]);
        assert_eq!(
            size_of(&AppWindow::Overlay(OverlayId::Display), &skin, &s),
            (160.0, 96.0)
        );
        assert_eq!(
            size_of(&AppWindow::Overlay(OverlayId::History), &skin, &s),
            (300.0, 500.0)
        );
        s.skin.id = "other".into();
        assert_eq!(
            size_of(&AppWindow::Overlay(OverlayId::Display), &skin, &s),
            (160.0, 96.0)
        );
        assert_eq!(
            size_of(&AppWindow::Overlay(OverlayId::History), &skin, &s),
            (300.0, 500.0)
        );
    }

    use super::*;

    fn skin() -> PreparedSkin {
        nanatype_skin::SkinRegistry::new(None, "1.0.0")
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
        for win in [
            AppWindow::Input,
            AppWindow::Script,
            AppWindow::Settings,
            AppWindow::Quick,
            AppWindow::TrayHint,
        ] {
            assert_eq!(zoom(&win, &s, None), 1.5);
        }
        for win in [
            AppWindow::Overlay(OverlayId::Display),
            AppWindow::Overlay(OverlayId::History),
            AppWindow::Overlay(OverlayId::Danmaku),
        ] {
            assert_eq!(zoom(&win, &s, Some(2.0)), 1.0);
            assert_eq!(minimum_size(&win, 1.5), None);
        }
        assert_eq!(minimum_size(&AppWindow::Input, 1.5), Some((540.0, 570.0)));
        assert_eq!(minimum_size(&AppWindow::Script, 1.5), Some((480.0, 540.0)));
        assert_eq!(own_size(&AppWindow::Settings, 1.0), Some(SETTINGS_SIZE));
        assert_eq!(own_size(&AppWindow::Settings, 2.0), Some((1440.0, 960.0)));
        // Following the system takes its text size where it has one.
        s.accessibility.ui_scale_follows_system = true;
        assert_eq!(zoom(&AppWindow::Settings, &s, Some(1.25)), 1.25);
        assert_eq!(zoom(&AppWindow::Settings, &s, None), 1.5);
    }

    #[test]
    fn input_is_an_ordinary_window_independent_of_the_broadcast_canvas() {
        let skin = skin();
        let s = Settings::default();
        let (dw, _) = size_of(&AppWindow::Overlay(OverlayId::Display), &skin, &s);
        assert_eq!(dw, skin.dialogue.region[0] + skin.dialogue.overscan * 2.0);
        assert_eq!(size_of(&AppWindow::Input, &skin, &s), INPUT_SIZE);
        let descriptor = super::descriptor(&AppWindow::Input, "input", &skin, &s);
        assert!(!descriptor.system_caption && descriptor.resizable && !descriptor.transparent);
        assert!(!descriptor.skip_taskbar);
        assert_eq!(descriptor.role, WindowRole::Main);
        assert_eq!(descriptor.minimum_size, INPUT_MIN);
        assert_eq!(AppWindow::Input.material(), MaterialEffect::Solid);
        let script_desc = super::descriptor(&AppWindow::Script, "script", &skin, &s);
        assert!(!script_desc.system_caption && script_desc.resizable);
        let settings_desc = super::descriptor(&AppWindow::Settings, "settings", &skin, &s);
        assert!(settings_desc.system_caption && settings_desc.resizable);
        let mut resized = s;
        resized.overlays.display.size = Some([1400.0, 600.0]);
        assert_eq!(size_of(&AppWindow::Input, &skin, &resized), INPUT_SIZE);
        assert!(desired(&AppWindow::Input, &skin, &resized, false).resizable);
        let d = desired(&AppWindow::Settings, &skin, &resized, false);
        assert!(
            d.resizable
                && super::descriptor(&AppWindow::Settings, "settings", &skin, &resized).resizable
        );
        assert!(!pins_size(AppWindow::Settings, d.resizable));
    }

    #[test]
    fn secondary_windows_receive_their_frame_before_creation() {
        use nanatype_settings::MonitorKey;
        let skin = skin();
        let mut s = Settings::default();
        s.history.chat.separate = true;
        let mut manager = WindowManager::default();
        manager.monitors.push(MonitorInfo {
            key: MonitorKey("test".into()),
            work_area: [-1920.0, 0.0, 1920.0, 1080.0],
            primary: true,
        });
        manager.ready_for_test(AppWindow::Input);
        manager.request_settings();
        manager.open_script();
        manager.show_tray_hint();
        manager.geometry.remember(
            &manager.monitors,
            AppWindow::Script.key().as_ref(),
            Placement {
                x: -800.0,
                y: 120.0,
                w: 600.0,
                h: 700.0,
            },
        );
        let commands = manager.reconcile(&skin, &s, crate::i18n::Locale::ZhCn, None, true, true);
        let opened: Vec<_> = commands
            .iter()
            .filter_map(|command| {
                let WindowCommand::Open { id, settings } = command else {
                    return None;
                };
                assert!(settings.initial_position.is_some());
                assert!(settings.initial_size.0 > 0.0 && settings.initial_size.1 > 0.0);
                if *id == AppWindow::SCRIPT_ID {
                    assert_eq!(settings.initial_position, Some((-800.0, 120.0)));
                    assert_eq!(settings.initial_size, (600.0, 700.0));
                }
                Some(*id)
            })
            .collect();
        for expected in [
            AppWindow::SETTINGS_ID,
            AppWindow::SCRIPT_ID,
            AppWindow::QUICK_ID,
            AppWindow::TRAY_HINT_ID,
            AppWindow::DISPLAY_ID,
            AppWindow::HISTORY_ID,
            AppWindow::DANMAKU_ID,
        ] {
            assert!(opened.contains(&expected), "window {expected:?} must open");
        }
        for id in &opened {
            manager.ready_for_test(manager.window_for_id(*id).unwrap());
        }
        let commands = manager.reconcile(&skin, &s, crate::i18n::Locale::ZhCn, None, true, true);
        assert!(!commands.iter().any(|command| matches!(command,
            WindowCommand::SetBounds { id, .. } if opened.contains(id))));

        // A later summon still recentres the existing quick bar.
        manager.reconcile(&skin, &s, crate::i18n::Locale::ZhCn, None, true, false);
        manager.moved(AppWindow::Quick, Some((-1800.0, 20.0)), QUICK_SIZE);
        let commands = manager.reconcile(&skin, &s, crate::i18n::Locale::ZhCn, None, true, true);
        assert!(commands.iter().any(|command| matches!(command,
            WindowCommand::SetBounds { id, .. } if *id == AppWindow::QUICK_ID)));
    }

    #[cfg(windows)]
    #[test]
    fn input_startup_descriptor_has_a_native_frame() {
        let directory = tempfile::tempdir().unwrap();
        let paths = crate::paths::Paths {
            config: directory.path().to_owned(),
            data: directory.path().to_owned(),
            cache: directory.path().to_owned(),
            logs: directory.path().to_owned(),
        };
        let s = Settings::default();
        let mut descriptor = descriptor(&AppWindow::Input, "input", &skin(), &s);
        place_startup_input(&mut descriptor, &paths, &s);
        assert!(descriptor.initial_position.is_some());
        assert_eq!(
            descriptor.initial_size,
            (f64::from(INPUT_SIZE.0), f64::from(INPUT_SIZE.1))
        );
    }

    #[test]
    fn settings_window_opens_with_its_position_and_size() {
        use nanatype_settings::MonitorKey;
        let skin = skin();
        let s = Settings::default();
        for saved_position in [None, Some((120.0, 200.0))] {
            let mut manager = WindowManager::default();
            manager.monitors.push(MonitorInfo {
                key: MonitorKey("test".into()),
                work_area: [0.0, 0.0, 1920.0, 1080.0],
                primary: true,
            });
            if let Some((x, y)) = saved_position {
                manager.geometry.remember(
                    &manager.monitors,
                    AppWindow::Settings.key().as_ref(),
                    Placement {
                        x,
                        y,
                        w: f64::from(SETTINGS_SIZE.0),
                        h: f64::from(SETTINGS_SIZE.1),
                    },
                );
            }
            manager.request_settings();
            let commands =
                manager.reconcile(&skin, &s, crate::i18n::Locale::ZhCn, None, true, false);
            let settings = commands
                .iter()
                .find_map(|command| match command {
                    WindowCommand::Open { id, settings } if *id == AppWindow::SETTINGS_ID => {
                        Some(settings)
                    }
                    _ => None,
                })
                .expect("settings window opens");
            assert_eq!(
                settings.initial_position,
                Some(saved_position.unwrap_or((500.0, 210.0)))
            );
            assert_eq!(settings.initial_size, (920.0, 660.0));
            assert!(settings.visible);

            manager.ready_for_test(AppWindow::Settings);
            let commands =
                manager.reconcile(&skin, &s, crate::i18n::Locale::ZhCn, None, true, false);
            assert!(!commands.iter().any(|command| matches!(
                command,
                WindowCommand::SetBounds { id, .. } if *id == AppWindow::SETTINGS_ID
            )));
        }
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
        manager.slots.entry(AppWindow::Input).or_default().placed = true;
        let normal = WindowGeometry {
            logical_position: Some((100.0, 200.0)),
            logical_size: (1000.0, 500.0),
            ..Default::default()
        };
        manager.record_geometry(AppWindow::Input, normal);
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
            manager.record_geometry(AppWindow::Input, transient);
            assert_eq!(manager.frame(AppWindow::Input), Some(saved));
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
            let mut input_visible = true;
            set_input_visibility(&mut s, &mut input_visible, false);
            assert!(!desired(&AppWindow::Input, &skin, &s, input_visible).visible);
            assert!(s.input.visible, "hiding must not persist false");
            set_input_visibility(&mut s, &mut input_visible, true);
            assert!(desired(&AppWindow::Input, &skin, &s, input_visible).visible);
            assert_eq!(s.general.input_presence, mode);
        }
    }

    #[test]
    fn default_overlays_receive_gestures_and_keep_user_sizes() {
        let skin = skin();
        let s = Settings::default();
        assert!(desired(&AppWindow::Input, &skin, &s, true).visible);
        for overlay in [OverlayId::Display, OverlayId::History, OverlayId::Danmaku] {
            let win = AppWindow::Overlay(overlay.clone());
            assert_eq!(overlay.window_config(&s).unwrap().lock, Lock::Interactive);
            let d = desired(&win, &skin, &s, true);
            assert_eq!(d.visible, overlay == OverlayId::Display);
            assert!(!d.passthrough);
            assert!(d.resizable);
            assert!(!pins_size(&win, d.resizable));
            assert!(descriptor(&win, overlay.key().as_ref(), &skin, &s).resizable);
        }
    }

    #[test]
    fn lock_modes_map_to_passthrough() {
        let skin = skin();
        let mut s = Settings::default();
        s.overlays.display.lock = Lock::Locked;
        let disp = AppWindow::Overlay(OverlayId::Display);
        assert!(desired(&disp, &skin, &s, false).passthrough);
        s.overlays.display.lock = Lock::Interactive;
        let d = desired(&disp, &skin, &s, false);
        assert!(!d.passthrough);
        assert!(d.resizable);
        assert!(!desired(&AppWindow::Input, &skin, &s, false).passthrough);
    }

    #[test]
    fn summon_presence_hides_the_input_until_summoned() {
        let skin = skin();
        let mut s = Settings::default();
        s.general.input_presence = InputPresence::Summon;
        assert!(!desired(&AppWindow::Input, &skin, &s, false).visible);
        assert!(desired(&AppWindow::Input, &skin, &s, true).visible);
    }

    #[test]
    fn the_quick_bar_is_a_frameless_topmost_line_the_app_shows() {
        let skin = skin();
        for mode in [InputPresence::Resident, InputPresence::Summon] {
            let mut s = Settings::default();
            s.general.input_presence = mode;
            let d = descriptor(&AppWindow::Quick, "quick", &skin, &s);
            assert!(!d.system_caption && !d.resizable && !d.visible);
            assert_eq!(d.transparent, !debug_opaque());
            assert_eq!(d.shadow, nana_ui::WindowShadow::None);
            assert_eq!(
                AppWindow::Quick.material(),
                if debug_opaque() {
                    MaterialEffect::Solid
                } else {
                    MaterialEffect::Transparent
                }
            );
            assert!(d.skip_taskbar && d.always_on_top && d.focus_on_show);
            assert_eq!(d.role, WindowRole::Tool);
            let want = desired(&AppWindow::Quick, &skin, &s, true);
            assert!(!want.visible && want.on_top && !want.resizable && !want.passthrough);
            assert_eq!(want.size, QUICK_SIZE);
            assert!(pins_size(AppWindow::Quick, want.resizable));
        }
        assert!(!AppWindow::Quick.is_overlay());
        assert_eq!(
            AppWindow::from_fixed_id(AppWindow::QUICK_ID),
            Some(AppWindow::Quick)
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
            .default_place(&AppWindow::Quick, QUICK_SIZE)
            .unwrap();
        assert_eq!(x + QUICK_SIZE.0 / 2.0, 960.0);
        assert!(y < 1080.0 / 2.0);
        manager.slots.entry(AppWindow::Quick).or_default().placed = true;
        manager.moved(AppWindow::Quick, Some((10.0, 10.0)), QUICK_SIZE);
        assert!(!manager.geometry_dirty);
        assert_eq!(manager.geometry.restore(&manager.monitors, "quick"), None);
    }

    #[test]
    fn a_size_override_wins_over_the_skin() {
        let skin = skin();
        let mut s = Settings::default();
        s.overlays.history.size = Some([300.0, 900.0]);
        assert_eq!(
            size_of(&AppWindow::Overlay(OverlayId::History), &skin, &s),
            (300.0, 900.0)
        );
    }

    #[test]
    fn every_window_has_its_own_id_tag_and_key() {
        let s = Settings::default();
        let mut ids = std::collections::HashSet::new();
        let mut tags = std::collections::HashSet::new();
        let mut keys = std::collections::HashSet::new();
        for win in AppWindow::FIXED {
            let id = win.fixed_id().expect("fixed window has id");
            assert!(ids.insert(id), "{win:?}");
            assert!(tags.insert(win.tag().into_owned()), "{win:?}");
            assert!(keys.insert(win.key().into_owned()), "{win:?}");
            assert_eq!(AppWindow::from_fixed_id(id).as_ref(), Some(&win));
            let _ = win.title(&s, crate::i18n::Locale::EnUs);
        }
    }

    #[test]
    fn a_live_resize_is_not_overwritten() {
        assert!(!pins_size(OverlayId::Display, true));
        assert!(!pins_size(OverlayId::History, true));
        assert!(!pins_size(OverlayId::Danmaku, true));
        assert!(pins_size(OverlayId::Display, false));
        assert!(pins_size(OverlayId::History, false));
        assert!(pins_size(OverlayId::Danmaku, false));
        assert!(!pins_size(AppWindow::Input, false));
        assert!(!pins_size(AppWindow::Input, true));
    }

    #[test]
    fn broadcast_windows_can_shrink_below_the_descriptor_default() {
        let skin = skin();
        let mut s = Settings::default();
        s.overlays.danmaku.size = Some([320.0, 540.0]);
        assert_eq!(
            size_of(&AppWindow::Overlay(OverlayId::Danmaku), &skin, &s),
            (320.0, 540.0)
        );
        for overlay in [OverlayId::Display, OverlayId::History, OverlayId::Danmaku] {
            let win = AppWindow::Overlay(overlay.clone());
            assert_eq!(
                descriptor(&win, overlay.key().as_ref(), &skin, &s).minimum_size,
                OVERLAY_MIN
            );
        }
    }

    #[test]
    fn tray_hint_is_bottom_right_non_focusing_and_closes_when_dismissed() {
        use nanatype_settings::MonitorKey;

        let skin = skin();
        let s = Settings::default();
        let d = descriptor(&AppWindow::TrayHint, "tray_hint", &skin, &s);
        assert!(!d.system_caption && !d.resizable && !d.visible);
        assert!(d.skip_taskbar && d.always_on_top && !d.focus_on_show);
        assert_eq!(d.role, WindowRole::Tool);
        assert_eq!(d.transparent, !debug_opaque());
        assert_eq!(d.shadow, nana_ui::WindowShadow::None);
        assert_eq!(
            AppWindow::TrayHint.material(),
            if debug_opaque() {
                MaterialEffect::Solid
            } else {
                MaterialEffect::Transparent
            }
        );
        let want = desired(&AppWindow::TrayHint, &skin, &s, true);
        assert!(!want.visible && want.on_top && !want.resizable && !want.passthrough);
        assert_eq!(want.size, TRAY_HINT_SIZE);
        assert!(!AppWindow::TrayHint.is_overlay());

        let mut manager = WindowManager::default();
        manager.show_tray_hint();
        // Does not open before Input is ready and monitors are known.
        let before = manager.reconcile(&skin, &s, crate::i18n::Locale::ZhCn, None, false, false);
        assert!(before.is_empty());

        manager.monitors.push(MonitorInfo {
            key: MonitorKey("test".into()),
            work_area: [0.0, 0.0, 1920.0, 1032.0],
            primary: true,
        });
        let (x, y) = manager
            .default_place(&AppWindow::TrayHint, TRAY_HINT_SIZE)
            .unwrap();
        assert_eq!(
            (x, y),
            (
                (1920.0 - f64::from(TRAY_HINT_SIZE.0) - TRAY_HINT_MARGIN) as f32,
                (1032.0 - f64::from(TRAY_HINT_SIZE.1) - TRAY_HINT_MARGIN) as f32,
            )
        );
        manager.slots.entry(AppWindow::TrayHint).or_default().placed = true;
        manager.moved(AppWindow::TrayHint, Some((x, y)), TRAY_HINT_SIZE);
        assert!(!manager.geometry_dirty);
        assert_eq!(
            manager.geometry.restore(&manager.monitors, "tray_hint"),
            None
        );

        let mut ready_manager = WindowManager::default();
        ready_manager.monitors = manager.monitors.clone();
        ready_manager.ready_for_test(AppWindow::Input);
        ready_manager.show_tray_hint();
        let opened =
            ready_manager.reconcile(&skin, &s, crate::i18n::Locale::ZhCn, None, false, false);
        assert!(opened.iter().any(|cmd| matches!(
            cmd,
            WindowCommand::Open { id, .. } if *id == AppWindow::TRAY_HINT_ID
        )));

        // Dismissing before Ready arrives still closes the window once Ready runs.
        ready_manager.dismiss_tray_hint();
        let pending =
            ready_manager.reconcile(&skin, &s, crate::i18n::Locale::ZhCn, None, false, false);
        assert!(
            !pending.iter().any(
                |cmd| matches!(cmd, WindowCommand::Close(id) if *id == AppWindow::TRAY_HINT_ID)
            )
        );
        ready_manager.ready_for_test(AppWindow::TrayHint);
        let closed_once =
            ready_manager.reconcile(&skin, &s, crate::i18n::Locale::ZhCn, None, false, false);
        assert_eq!(
            closed_once
                .iter()
                .filter(
                    |cmd| matches!(cmd, WindowCommand::Close(id) if *id == AppWindow::TRAY_HINT_ID)
                )
                .count(),
            1
        );
        let closed_again =
            ready_manager.reconcile(&skin, &s, crate::i18n::Locale::ZhCn, None, false, false);
        assert!(
            !closed_again.iter().any(
                |cmd| matches!(cmd, WindowCommand::Close(id) if *id == AppWindow::TRAY_HINT_ID)
            )
        );
    }

    #[test]
    fn script_companion_places_cleanly_around_input() {
        use nanatype_settings::MonitorKey;
        let skin = skin();
        let s = Settings::default();

        let script_d = descriptor(&AppWindow::Script, "script", &skin, &s);
        assert!(!script_d.system_caption && script_d.resizable && !script_d.transparent);
        assert!(script_d.constrain_to_work_area && !script_d.skip_taskbar);
        assert_eq!(script_d.role, WindowRole::Main);
        assert_eq!(script_d.minimum_size, SCRIPT_MIN);
        assert_eq!(AppWindow::Script.material(), MaterialEffect::Solid);
        assert!(!pins_size(AppWindow::Script, true));
        assert!(!AppWindow::Script.is_overlay());

        let mut manager = WindowManager::default();
        manager.monitors.push(MonitorInfo {
            key: MonitorKey("test".into()),
            work_area: [0.0, 0.0, 1920.0, 1032.0],
            primary: true,
        });
        manager.ready_for_test(AppWindow::Input);
        manager.open_script();
        assert!(manager.script_wanted());

        let cmds = manager.reconcile(&skin, &s, crate::i18n::Locale::ZhCn, None, true, false);
        assert!(cmds.iter().any(|cmd| matches!(
            cmd,
            WindowCommand::Open { id, .. } if *id == AppWindow::SCRIPT_ID
        )));

        manager.ready_for_test(AppWindow::Script);
        let _ = manager.reconcile(&skin, &s, crate::i18n::Locale::ZhCn, None, true, false);

        let input_frame = manager.frame(AppWindow::Input).unwrap();
        let (script_x, script_y) = manager
            .default_place(&AppWindow::Script, SCRIPT_SIZE)
            .unwrap();
        assert!(
            (f64::from(script_x) - (input_frame.x + input_frame.w + COMPANION_GAP)).abs() < 1.0
        );
        assert!(!overlaps(
            input_frame,
            Placement {
                x: f64::from(script_x),
                y: f64::from(script_y),
                w: f64::from(SCRIPT_SIZE.0),
                h: f64::from(SCRIPT_SIZE.1),
            }
        ));

        // Toggling Script off emits Close.
        manager.toggle_script();
        let close_cmds =
            manager.reconcile(&skin, &s, crate::i18n::Locale::ZhCn, None, false, false);
        assert!(close_cmds.iter().any(|cmd| matches!(
            cmd,
            WindowCommand::Close(id) if *id == AppWindow::SCRIPT_ID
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
        // the new 480x560 IM size, clamped inside the monitor work area.
        manager.geometry.remember(
            &manager.monitors,
            AppWindow::Input.key().as_ref(),
            Placement {
                x: 200.0,
                y: 900.0,
                w: 640.0,
                h: 180.0,
            },
        );
        manager.geometry_dirty = false;
        manager.ready_for_test(AppWindow::Input);
        let cmds = manager.reconcile(&skin, &s, crate::i18n::Locale::ZhCn, None, true, false);
        assert!(cmds.iter().any(|cmd| matches!(
            cmd,
            WindowCommand::SetBounds { id, position, size }
                if *id == AppWindow::INPUT_ID
                    && *position == (200.0, 472.0)
                    && *size == INPUT_SIZE
        )));
        assert!(manager.geometry_dirty);
        let migrated = manager
            .geometry
            .restore(&manager.monitors, AppWindow::Input.key().as_ref())
            .unwrap();
        assert_eq!(
            (migrated.x, migrated.y, migrated.w, migrated.h),
            (
                200.0,
                472.0,
                f64::from(INPUT_SIZE.0),
                f64::from(INPUT_SIZE.1)
            )
        );

        // An existing IM-sized frame (>= INPUT_MIN) is preserved as-is.
        let mut im_manager = WindowManager::default();
        im_manager.monitors = manager.monitors.clone();
        im_manager.geometry.remember(
            &im_manager.monitors,
            AppWindow::Input.key().as_ref(),
            Placement {
                x: 120.0,
                y: 240.0,
                w: 480.0,
                h: 560.0,
            },
        );
        im_manager.geometry_dirty = false;
        im_manager.ready_for_test(AppWindow::Input);
        let im_cmds =
            im_manager.reconcile(&skin, &s, crate::i18n::Locale::ZhCn, None, false, false);
        assert!(im_cmds.iter().any(|cmd| matches!(
            cmd,
            WindowCommand::SetBounds { id, position, size }
                if *id == AppWindow::INPUT_ID
                    && *position == (120.0, 240.0)
                    && *size == (480.0, 560.0)
        )));
        assert!(!im_manager.geometry_dirty);
    }

    #[test]
    fn input_opacity_switches_material_and_shadow_cleanly() {
        let skin = skin();
        let mut s = Settings::default();
        let desc = descriptor(&AppWindow::Input, "input", &skin, &s);
        assert_eq!(desc.surface, WindowSurfacePreference::Composition);
        assert_eq!(AppWindow::Input.material_for(&s), MaterialEffect::Solid);
        assert_eq!(
            desired(&AppWindow::Input, &skin, &s, false).shadow,
            WindowShadow::Auto
        );

        let mut manager = WindowManager::default();
        manager.ready_for_test(AppWindow::Input);
        let initial = manager.reconcile(&skin, &s, crate::i18n::Locale::ZhCn, None, false, false);
        assert!(!initial.iter().any(|c| matches!(
            c,
            WindowCommand::SetShadow { id, .. } if *id == AppWindow::INPUT_ID
        )));

        s.general.input_opacity = 0.7;
        assert_eq!(
            AppWindow::Input.material_for(&s),
            MaterialEffect::Transparent
        );
        assert_eq!(
            desired(&AppWindow::Input, &skin, &s, false).shadow,
            WindowShadow::None
        );
        let translucent =
            manager.reconcile(&skin, &s, crate::i18n::Locale::ZhCn, None, false, false);
        assert!(translucent.iter().any(|c| matches!(
            c,
            WindowCommand::SetShadow { id, shadow }
                if *id == AppWindow::INPUT_ID && *shadow == WindowShadow::None
        )));

        s.general.input_opacity = 1.0;
        let opaque = manager.reconcile(&skin, &s, crate::i18n::Locale::ZhCn, None, false, false);
        assert!(opaque.iter().any(|c| matches!(
            c,
            WindowCommand::SetShadow { id, shadow }
                if *id == AppWindow::INPUT_ID && *shadow == WindowShadow::Auto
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
        manager.slots.entry(AppWindow::Input).or_default().placed = true;
        manager.moved(AppWindow::Input, Some((10.0, 12.0)), INPUT_SIZE);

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

    #[test]
    fn default_place_1080p_150pct_keeps_display_and_input_non_overlapping() {
        use nanatype_settings::MonitorKey;
        let skin = skin();
        let s = Settings::default();
        let mut manager = WindowManager::default();
        manager.monitors.push(MonitorInfo {
            key: MonitorKey("test".into()),
            work_area: [0.0, 0.0, 1280.0, 680.0],
            primary: true,
        });
        let disp_win = AppWindow::Overlay(OverlayId::Display);
        let disp_size = desired(&disp_win, &skin, &s, false).size;
        let input_size = desired(&AppWindow::Input, &skin, &s, false).size;
        let (dx, dy) = manager.default_place(&disp_win, disp_size).unwrap();
        let (ix, iy) = manager
            .default_place(&AppWindow::Input, input_size)
            .unwrap();
        let overlap_x = dx < ix + input_size.0 && dx + disp_size.0 > ix;
        let overlap_y = dy < iy + input_size.1 && dy + disp_size.1 > iy;
        assert!(
            !(overlap_x && overlap_y),
            "Display ({dx},{dy} {disp_size:?}) and Input ({ix},{iy} {input_size:?}) must not overlap on 1280x680"
        );
    }

    #[test]
    fn custom_scene_overlays_reconcile_open_place_passthrough_and_close() {
        use nanatype_settings::{MonitorKey, OverlayWindowConfig, SceneOverlayConfig};
        let skin = skin();
        let mut s = Settings::default();
        s.overlays.custom.push(SceneOverlayConfig {
            id: "scene-1".into(),
            label: "Now Playing Card".into(),
            template: nanatype_template::TEMPLATE_NOW_PLAYING.into(),
            overlay: OverlayWindowConfig {
                visible: true,
                lock: Lock::Interactive,
                always_on_top: true,
                ..Default::default()
            },
        });
        let mut manager = WindowManager::default();
        manager.monitors.push(MonitorInfo {
            key: MonitorKey("test".into()),
            work_area: [0.0, 0.0, 1920.0, 1080.0],
            primary: true,
        });
        manager.ready_for_test(AppWindow::Input);

        let target = AppWindow::Overlay(OverlayId::Custom("scene-1".into()));
        let cmds = manager.reconcile(&skin, &s, crate::i18n::Locale::EnUs, None, true, false);
        let custom_id = manager.window_id(&target).expect("scene-1 allocated");
        assert!(custom_id.0 >= CUSTOM_OVERLAY_WINDOW_ID_BASE);
        let (width, height) = size_of(&target, &skin, &s);
        assert!(
            cmds.iter()
                .any(|c| matches!(c, WindowCommand::Open { id, settings }
                    if *id == custom_id
                        && settings.initial_position == Some((24.0, 24.0))
                        && settings.initial_size == (f64::from(width), f64::from(height))))
        );

        manager.ready_for_test(&target);
        let cmds2 = manager.reconcile(&skin, &s, crate::i18n::Locale::EnUs, None, true, false);
        assert!(
            !cmds2
                .iter()
                .any(|c| matches!(c, WindowCommand::SetBounds { id, .. } if *id == custom_id))
        );
        assert!(cmds2.iter().any(|c| matches!(c, WindowCommand::SetAlwaysOnTop { id, always_on_top: true } if *id == custom_id)));

        s.overlays.custom[0].overlay.lock = Lock::Locked;
        let cmds3 = manager.reconcile(&skin, &s, crate::i18n::Locale::EnUs, None, true, false);
        assert!(cmds3.iter().any(|c| matches!(c, WindowCommand::SetMousePassthrough { id, enabled: true } if *id == custom_id)));

        s.overlays.custom.clear();
        let cmds4 = manager.reconcile(&skin, &s, crate::i18n::Locale::EnUs, None, true, false);
        assert!(
            cmds4
                .iter()
                .any(|c| matches!(c, WindowCommand::Close(id) if *id == custom_id))
        );
        manager.closed(custom_id);
        assert!(manager.window_id(&target).is_none());
    }

    #[test]
    fn custom_overlays_share_size_memory_and_chroma_material_parity() {
        use nanatype_settings::SceneOverlayConfig;
        let mut s = Settings::default();
        s.overlays.custom.push(SceneOverlayConfig {
            id: "scene-1".into(),
            ..Default::default()
        });
        let custom = OverlayId::Custom("scene-1".into());
        assert_eq!(custom.material_for(&s), MaterialEffect::Transparent);
        custom.remember_size(&mut s, [640.0, 220.0]);
        assert_eq!(custom.saved_size(&s), Some([640.0, 220.0]));
        custom.clear_saved_size(&mut s);
        assert_eq!(custom.saved_size(&s), None);

        s.overlays.display.background = CaptureBackground::Chroma {
            color: nanatype_model::Rgba8::rgb(0, 255, 0),
        };
        s.overlays.custom[0].overlay.background = CaptureBackground::Chroma {
            color: nanatype_model::Rgba8::rgb(0, 0, 255),
        };
        assert_eq!(OverlayId::Display.material_for(&s), MaterialEffect::Solid);
        assert_eq!(custom.material_for(&s), MaterialEffect::Solid);
    }
}
