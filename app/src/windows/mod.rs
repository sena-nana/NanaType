//! The windows and how settings map onto them.
//!
//! Each frame of state changes computes the *desired* native state of every
//! window from the settings and the skin, then [`WindowManager::reconcile`]
//! issues only the commands that differ from what was last applied.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};

use crate::canvas::{self, Canvas};
use nana_ui::{MaterialEffect, WindowDescriptor, WindowHandle, WindowShadow};
use nana_ui_platform::host::WindowCommand;
use nana_ui_platform::{WindowId, WindowRole, WindowSurfacePreference};
use nanatype_settings::{
    CaptureBackground, GeometryStore, InputPresence, Lock, MonitorInfo, OverlaySettings,
    OverlayWindowConfig, Placement, Settings, SpoutOutput,
};
use nanatype_theme::{Skin, TemplateSpec};

mod descriptor;
mod manager;
mod quick;

pub use descriptor::*;
pub(crate) use manager::set_input_visibility;
pub use manager::*;
pub use quick::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WindowKind {
    Input,
    Display,
    Lyrics,
    History,
    /// Viewer danmaku & events log shown when `history.chat.separate` is on.
    Danmaku,
    /// Companion script outline window.
    Script,
    Settings,
    /// The summon hotkey's one-line plain-text bar.
    Quick,
    /// System-tray guide in the bottom-right corner.
    TrayHint,
}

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
const LYRICS_META: WindowMeta = WindowMeta {
    id: WindowId(18),
    tag: "nt.lyrics",
    key: "lyrics",
    title_key: "window-lyrics",
    diag_code: 16,
    canvas: Some(Canvas::Lyrics),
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
    pub const OVERLAYS: [Self; 5] = [
        Self::Input,
        Self::Display,
        Self::Lyrics,
        Self::History,
        Self::Danmaku,
    ];

    pub const fn meta(self) -> WindowMeta {
        match self {
            Self::Input => INPUT_META,
            Self::Display => DISPLAY_META,
            Self::Lyrics => LYRICS_META,
            Self::History => HISTORY_META,
            Self::Danmaku => DANMAKU_META,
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
        Self::Lyrics,
        Self::History,
        Self::Danmaku,
        Self::Script,
        Self::Settings,
        Self::Quick,
        Self::TrayHint,
    ];

    pub const fn from_id(id: WindowId) -> Option<Self> {
        const INPUT_ID: u64 = INPUT_META.id.0;
        const DISPLAY_ID: u64 = DISPLAY_META.id.0;
        const LYRICS_ID: u64 = LYRICS_META.id.0;
        const HISTORY_ID: u64 = HISTORY_META.id.0;
        const DANMAKU_ID: u64 = DANMAKU_META.id.0;
        const SCRIPT_ID: u64 = SCRIPT_META.id.0;
        const SETTINGS_ID: u64 = SETTINGS_META.id.0;
        const QUICK_ID: u64 = QUICK_META.id.0;
        const TRAY_HINT_ID: u64 = TRAY_HINT_META.id.0;
        match id.0 {
            INPUT_ID => Some(Self::Input),
            DISPLAY_ID => Some(Self::Display),
            LYRICS_ID => Some(Self::Lyrics),
            HISTORY_ID => Some(Self::History),
            DANMAKU_ID => Some(Self::Danmaku),
            SCRIPT_ID => Some(Self::Script),
            SETTINGS_ID => Some(Self::Settings),
            QUICK_ID => Some(Self::Quick),
            TRAY_HINT_ID => Some(Self::TrayHint),
            _ => None,
        }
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

    pub fn title(self, locale: crate::i18n::Locale) -> String {
        crate::ui::I18N.t_in(locale, self.title_key())
    }

    /// The canvas this window shows, for the broadcast windows the skin draws.
    pub const fn canvas(self) -> Option<Canvas> {
        self.meta().canvas
    }

    pub fn overlay(self, s: &Settings) -> Option<&OverlaySettings> {
        match self {
            Self::Input => Some(&s.overlays.input),
            Self::Script | Self::Settings | Self::Quick | Self::TrayHint => None,
            _ => self.canvas().map(|c| c.overlay(s)),
        }
    }

    pub fn overlay_mut(self, s: &mut Settings) -> Option<&mut OverlaySettings> {
        match self {
            Self::Input => Some(&mut s.overlays.input),
            Self::Display => Some(&mut s.overlays.display),
            Self::Lyrics => Some(&mut s.overlays.lyrics),
            Self::History => Some(&mut s.overlays.history),
            Self::Danmaku => Some(&mut s.overlays.danmaku),
            Self::Script | Self::Settings | Self::Quick | Self::TrayHint => None,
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
            Self::Quick | Self::TrayHint if debug_opaque() => MaterialEffect::Solid,
            Self::Quick | Self::TrayHint => MaterialEffect::Transparent,
            _ if debug_opaque() => MaterialEffect::Solid,
            _ => MaterialEffect::Transparent,
        }
    }

    /// Dynamic surface material taking settings (e.g. Input window opacity and
    /// overlay chroma background) into account.
    pub fn material_for(self, s: &Settings) -> MaterialEffect {
        if let Some(overlay) = OverlayId::from_kind(self) {
            return overlay.material_for(s);
        }
        if self == Self::Input && input_is_translucent(s) {
            MaterialEffect::Transparent
        } else {
            self.material()
        }
    }
}

/// Canonical overlay identifier shared across window management, host, output, and OBS.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum OverlayId {
    Display,
    History,
    Danmaku,
    Lyrics,
    Custom(String),
}

impl OverlayId {
    pub const BUILTIN_KINDS: [WindowKind; 4] = [
        WindowKind::Display,
        WindowKind::History,
        WindowKind::Danmaku,
        WindowKind::Lyrics,
    ];

    pub const BUILTINS: [Self; 4] = [Self::Display, Self::History, Self::Danmaku, Self::Lyrics];

    pub const fn from_kind(kind: WindowKind) -> Option<Self> {
        match kind {
            WindowKind::Display => Some(Self::Display),
            WindowKind::History => Some(Self::History),
            WindowKind::Danmaku => Some(Self::Danmaku),
            WindowKind::Lyrics => Some(Self::Lyrics),
            WindowKind::Input
            | WindowKind::Script
            | WindowKind::Settings
            | WindowKind::Quick
            | WindowKind::TrayHint => None,
        }
    }

    pub const fn builtin_kind(&self) -> Option<WindowKind> {
        match self {
            Self::Display => Some(WindowKind::Display),
            Self::History => Some(WindowKind::History),
            Self::Danmaku => Some(WindowKind::Danmaku),
            Self::Lyrics => Some(WindowKind::Lyrics),
            Self::Custom(_) => None,
        }
    }

    pub fn all_in(s: &Settings) -> Vec<Self> {
        let mut all = Self::BUILTINS.to_vec();
        all.extend(s.overlays.custom.iter().map(|c| Self::Custom(c.id.clone())));
        all
    }

    pub fn key(&self) -> Cow<'_, str> {
        match self.builtin_kind() {
            Some(kind) => Cow::Borrowed(kind.key()),
            None => match self {
                Self::Custom(id) => Cow::Owned(format!("custom.{id}")),
                _ => unreachable!(),
            },
        }
    }

    pub fn tag(&self) -> Cow<'_, str> {
        match self.builtin_kind() {
            Some(kind) => Cow::Borrowed(kind.tag()),
            None => match self {
                Self::Custom(id) => Cow::Owned(format!("nt.custom.{id}")),
                _ => unreachable!(),
            },
        }
    }

    pub const fn diag_code(&self) -> u64 {
        match self.builtin_kind() {
            Some(kind) => kind.diag_code(),
            None => 100,
        }
    }

    pub const fn canvas(&self) -> Option<Canvas> {
        match self.builtin_kind() {
            Some(kind) => kind.canvas(),
            None => None,
        }
    }

    pub fn title(&self, s: &Settings, locale: crate::i18n::Locale) -> String {
        if let Some(kind) = self.builtin_kind() {
            return kind.title(locale);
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

    pub fn output<'a>(&self, s: &'a Settings) -> Option<&'a SpoutOutput> {
        match self {
            Self::Display => Some(&s.output.display),
            Self::History => Some(&s.output.history),
            Self::Danmaku => Some(&s.output.danmaku),
            Self::Lyrics => Some(&s.output.lyrics),
            Self::Custom(id) => s
                .overlays
                .custom
                .iter()
                .find(|c| c.id == *id)
                .map(|c| &c.output),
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
                .iter_mut()
                .find(|c| c.id == *id)
                .map(|c| &mut c.output),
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
        match (self, s.skin.personalizations.get(&s.skin.id)) {
            (Self::Display, Some(p)) => p.display.size,
            (Self::History, Some(p)) => p.history.size,
            _ => self.window_config(s).and_then(|o| o.size),
        }
    }

    /// Dragging a personalized window must not change the legacy baseline of other skins.
    pub(crate) fn remember_size(
        &self,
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
        if let Some(o) = self.window_config_mut(s) {
            o.size = Some(size);
        }
    }

    pub(crate) fn clear_saved_size(&self, s: &mut Settings) {
        if matches!(self, Self::Display | Self::History)
            && let Some(p) = s.skin.personalizations.get_mut(&s.skin.id)
        {
            match self {
                Self::Display => p.display.size = None,
                _ => p.history.size = None,
            }
            return;
        }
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
        skin: &Skin,
        lyrics_skin: &Skin,
        external_templates: &BTreeMap<String, TemplateSpec>,
        custom_skins: &crate::ui::stage::CustomOverlaySkins,
        s: &Settings,
    ) -> (f32, f32) {
        if let Some(canvas) = self.canvas() {
            let eff_skin = if *self == Self::Lyrics {
                lyrics_skin
            } else {
                skin
            };
            return canvas::size_of_with_templates(canvas, eff_skin, s, Some(external_templates));
        }
        let Self::Custom(id) = self else {
            return (420.0, 140.0);
        };
        let Some(cfg) = s.overlays.custom.iter().find(|c| c.id == *id) else {
            return (420.0, 140.0);
        };
        if let Some([w, h]) = cfg.overlay.size {
            return (w, h);
        }
        let eff_skin = custom_skins
            .get(id)
            .map(|(sk, _)| sk.as_ref())
            .unwrap_or(skin);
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
    }
}

/// Every window managed by [`WindowManager`]: app chrome plus any [`OverlayId`].
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ManagedWindow {
    Input,
    Script,
    Settings,
    Quick,
    TrayHint,
    Overlay(OverlayId),
}

impl From<WindowKind> for ManagedWindow {
    fn from(kind: WindowKind) -> Self {
        match kind {
            WindowKind::Input => Self::Input,
            WindowKind::Script => Self::Script,
            WindowKind::Settings => Self::Settings,
            WindowKind::Quick => Self::Quick,
            WindowKind::TrayHint => Self::TrayHint,
            WindowKind::Display => Self::Overlay(OverlayId::Display),
            WindowKind::History => Self::Overlay(OverlayId::History),
            WindowKind::Danmaku => Self::Overlay(OverlayId::Danmaku),
            WindowKind::Lyrics => Self::Overlay(OverlayId::Lyrics),
        }
    }
}

impl From<OverlayId> for ManagedWindow {
    fn from(id: OverlayId) -> Self {
        Self::Overlay(id)
    }
}

impl ManagedWindow {
    pub const fn kind(&self) -> Option<WindowKind> {
        match self {
            Self::Input => Some(WindowKind::Input),
            Self::Script => Some(WindowKind::Script),
            Self::Settings => Some(WindowKind::Settings),
            Self::Quick => Some(WindowKind::Quick),
            Self::TrayHint => Some(WindowKind::TrayHint),
            Self::Overlay(id) => id.builtin_kind(),
        }
    }

    pub const fn overlay(&self) -> Option<&OverlayId> {
        match self {
            Self::Overlay(id) => Some(id),
            _ => None,
        }
    }

    pub const fn fixed_window_id(&self) -> Option<WindowId> {
        match self.kind() {
            Some(kind) => Some(kind.id()),
            None => None,
        }
    }

    pub fn key(&self) -> Cow<'_, str> {
        match self.overlay() {
            Some(id) => id.key(),
            None => Cow::Borrowed(self.kind().expect("non-overlay has WindowKind").key()),
        }
    }

    pub fn tag(&self) -> Cow<'_, str> {
        match self.overlay() {
            Some(id) => id.tag(),
            None => Cow::Borrowed(self.kind().expect("non-overlay has WindowKind").tag()),
        }
    }

    pub const fn diag_code(&self) -> u64 {
        match self.kind() {
            Some(kind) => kind.diag_code(),
            None => 100,
        }
    }

    pub fn title(&self, s: &Settings, locale: crate::i18n::Locale) -> String {
        match self.overlay() {
            Some(id) => id.title(s, locale),
            None => self
                .kind()
                .expect("non-overlay has WindowKind")
                .title(locale),
        }
    }

    pub fn window_config<'a>(&self, s: &'a Settings) -> Option<&'a OverlayWindowConfig> {
        match self {
            Self::Input => Some(&s.overlays.input.window),
            Self::Overlay(id) => id.window_config(s),
            Self::Script | Self::Settings | Self::Quick | Self::TrayHint => None,
        }
    }

    pub fn material_for(&self, s: &Settings) -> MaterialEffect {
        match self {
            Self::Overlay(id) => id.material_for(s),
            _ => self
                .kind()
                .expect("non-overlay has WindowKind")
                .material_for(s),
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
        resized.overlays.display.size = Some([1400.0, 600.0]);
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
        manager
            .slots
            .entry(ManagedWindow::Input)
            .or_default()
            .placed = true;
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
            let mut input_visible = true;
            set_input_visibility(&mut s, &mut input_visible, false);
            assert!(!desired(WindowKind::Input, &skin, &s, input_visible).visible);
            assert!(s.overlays.input.visible, "hiding must not persist false");
            set_input_visibility(&mut s, &mut input_visible, true);
            assert!(desired(WindowKind::Input, &skin, &s, input_visible).visible);
            assert_eq!(s.general.input_presence, mode);
        }
    }

    #[test]
    fn default_overlays_receive_gestures_and_keep_user_sizes() {
        let skin = skin();
        let s = Settings::default();
        assert!(desired(WindowKind::Input, &skin, &s, true).visible);
        for kind in [
            WindowKind::Display,
            WindowKind::History,
            WindowKind::Danmaku,
        ] {
            assert_eq!(kind.overlay(&s).unwrap().lock, Lock::Interactive);
            let d = desired(kind, &skin, &s, true);
            assert_eq!(d.visible, kind == WindowKind::Display);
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
        manager
            .slots
            .entry(ManagedWindow::Quick)
            .or_default()
            .placed = true;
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
        let before = manager.reconcile(&skin, &s, crate::i18n::Locale::ZhCn, None, false, false);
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
        manager
            .slots
            .entry(ManagedWindow::TrayHint)
            .or_default()
            .placed = true;
        manager.moved(WindowKind::TrayHint, Some((x, y)), TRAY_HINT_SIZE);
        assert!(!manager.geometry_dirty);
        assert_eq!(
            manager.geometry.restore(&manager.monitors, "tray_hint"),
            None
        );

        let mut ready_manager = WindowManager::default();
        ready_manager.monitors = manager.monitors.clone();
        ready_manager.ready_for_test(WindowKind::Input);
        ready_manager.show_tray_hint();
        let opened =
            ready_manager.reconcile(&skin, &s, crate::i18n::Locale::ZhCn, None, false, false);
        assert!(opened.iter().any(|cmd| matches!(
            cmd,
            WindowCommand::Open { id, .. } if *id == WindowKind::TrayHint.id()
        )));

        // Dismissing before Ready arrives still closes the window once Ready runs.
        ready_manager.dismiss_tray_hint();
        let pending =
            ready_manager.reconcile(&skin, &s, crate::i18n::Locale::ZhCn, None, false, false);
        assert!(!pending.iter().any(
            |cmd| matches!(cmd, WindowCommand::Close(id) if *id == WindowKind::TrayHint.id())
        ));
        ready_manager.ready_for_test(WindowKind::TrayHint);
        let closed_once =
            ready_manager.reconcile(&skin, &s, crate::i18n::Locale::ZhCn, None, false, false);
        assert_eq!(
            closed_once
                .iter()
                .filter(|cmd| matches!(cmd, WindowCommand::Close(id) if *id == WindowKind::TrayHint.id()))
                .count(),
            1
        );
        let closed_again =
            ready_manager.reconcile(&skin, &s, crate::i18n::Locale::ZhCn, None, false, false);
        assert!(!closed_again.iter().any(
            |cmd| matches!(cmd, WindowCommand::Close(id) if *id == WindowKind::TrayHint.id())
        ));
    }

    #[test]
    fn script_companion_places_cleanly_around_input() {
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

        let mut manager = WindowManager::default();
        manager.monitors.push(MonitorInfo {
            key: MonitorKey("test".into()),
            work_area: [0.0, 0.0, 1920.0, 1032.0],
            primary: true,
        });
        manager.ready_for_test(WindowKind::Input);
        manager.open_script();
        assert!(manager.script_wanted());

        let cmds = manager.reconcile(&skin, &s, crate::i18n::Locale::ZhCn, None, true, false);
        assert!(cmds.iter().any(|cmd| matches!(
            cmd,
            WindowCommand::Open { id, .. } if *id == WindowKind::Script.id()
        )));

        manager.ready_for_test(WindowKind::Script);
        let _ = manager.reconcile(&skin, &s, crate::i18n::Locale::ZhCn, None, true, false);

        let input_frame = manager.frame(WindowKind::Input).unwrap();
        let (script_x, script_y) = manager
            .default_place(WindowKind::Script, SCRIPT_SIZE)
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
        // the new 480x560 IM size, clamped inside the monitor work area.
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
        let cmds = manager.reconcile(&skin, &s, crate::i18n::Locale::ZhCn, None, true, false);
        assert!(cmds.iter().any(|cmd| matches!(
            cmd,
            WindowCommand::SetBounds { id, position, size }
                if *id == WindowKind::Input.id()
                    && *position == (200.0, 472.0)
                    && *size == INPUT_SIZE
        )));
        assert!(manager.geometry_dirty);
        let migrated = manager
            .geometry
            .restore(&manager.monitors, WindowKind::Input.key())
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
        let im_cmds =
            im_manager.reconcile(&skin, &s, crate::i18n::Locale::ZhCn, None, false, false);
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
        let initial = manager.reconcile(&skin, &s, crate::i18n::Locale::ZhCn, None, false, false);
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
        let translucent =
            manager.reconcile(&skin, &s, crate::i18n::Locale::ZhCn, None, false, false);
        assert!(translucent.iter().any(|c| matches!(
            c,
            WindowCommand::SetShadow { id, shadow }
                if *id == WindowKind::Input.id() && *shadow == WindowShadow::None
        )));

        s.general.input_opacity = 1.0;
        let opaque = manager.reconcile(&skin, &s, crate::i18n::Locale::ZhCn, None, false, false);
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
        manager
            .slots
            .entry(ManagedWindow::Input)
            .or_default()
            .placed = true;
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
        let disp_size = desired(WindowKind::Display, &skin, &s, false).size;
        let input_size = desired(WindowKind::Input, &skin, &s, false).size;
        let (dx, dy) = manager
            .default_place(WindowKind::Display, disp_size)
            .unwrap();
        let (ix, iy) = manager
            .default_place(WindowKind::Input, input_size)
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
            template: nanatype_theme::TEMPLATE_NOW_PLAYING.into(),
            overlay: OverlayWindowConfig {
                visible: true,
                lock: Lock::Interactive,
                always_on_top: true,
                ..Default::default()
            },
            ..Default::default()
        });
        let mut manager = WindowManager::default();
        manager.monitors.push(MonitorInfo {
            key: MonitorKey("test".into()),
            work_area: [0.0, 0.0, 1920.0, 1080.0],
            primary: true,
        });
        manager.ready_for_test(WindowKind::Input);

        let target = ManagedWindow::Overlay(OverlayId::Custom("scene-1".into()));
        let cmds = manager.reconcile(&skin, &s, crate::i18n::Locale::EnUs, None, true, false);
        let custom_id = manager.window_id(&target).expect("scene-1 allocated");
        assert!(custom_id.0 >= CUSTOM_OVERLAY_WINDOW_ID_BASE);
        assert!(
            cmds.iter()
                .any(|c| matches!(c, WindowCommand::Open { id, .. } if *id == custom_id))
        );

        manager.ready_for_test_window(&target);
        let cmds2 = manager.reconcile(&skin, &s, crate::i18n::Locale::EnUs, None, true, false);
        assert!(
            cmds2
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
        manager.closed_window(custom_id);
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
        custom.remember_size(&mut s, [640.0, 220.0], None);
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
