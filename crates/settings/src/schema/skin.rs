use std::collections::{BTreeMap, BTreeSet};

use nanatype_model::{Overflow, ParamValue, Rgba8, valid_param_id};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{clamp_f32_opt, finite_or, set_if};

pub const DEFAULT_SKIN: &str = "nanatype.halo";
/// Skin loop rates the settings offer; the first is the default.
pub const SKIN_FRAME_RATES: [u32; 2] = [30, 60];
/// Most params a skin can declare, and so most values one profile keeps.
pub const MAX_SKIN_PARAMS: usize = 64;
/// Maximum user-configured custom scene overlays.
pub const MAX_CUSTOM_OVERLAYS: usize = 16;
const MAX_PARAM_TEXT_BYTES: usize = 256;
/// The smallest and largest [`SkinPersonalization::name_scale`] and
/// [`SkinPersonalization::decor_scale`], and their slider's step.
pub const SKIN_PART_SCALE: (f64, f64, f64) = (0.5, 2.0, 0.05);

/// An output's longest side: no output is larger than 1080p, either way round.
pub const OUTPUT_MAX_LONG: u32 = 1920;
/// An output's shortest side.
pub const OUTPUT_MAX_SHORT: u32 = 1080;
/// The smallest side an output has.
pub const OUTPUT_MIN: u32 = 16;

/// One component's typography: things that affect layout rather than the
/// skin's visual style. Empty fields follow the skin.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SurfacePersonalization {
    pub text_size: Option<f32>,
    pub line_height: Option<f32>,
}

impl SurfacePersonalization {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    pub fn valid(&self) -> bool {
        self.text_size
            .is_none_or(|v| v.is_finite() && (8.0..=200.0).contains(&v))
            && self
                .line_height
                .is_none_or(|v| v.is_finite() && (1.0..=3.0).contains(&v))
    }

    pub(crate) fn sanitize(&mut self) -> bool {
        let mut dirty = false;
        clamp_f32_opt(&mut self.text_size, 28.0, 8.0, 200.0, &mut dirty);
        clamp_f32_opt(&mut self.line_height, 1.4, 1.0, 3.0, &mut dirty);
        dirty
    }
}

/// A surface as earlier files stored it, including per-component font and
/// color. Loading moves those visual-style fields to the skin profile.
#[derive(Default, Deserialize)]
#[serde(default)]
struct StoredSurface {
    font_family: Option<String>,
    text_size: Option<f32>,
    line_height: Option<f32>,
    text_color: Option<Rgba8>,
}

impl StoredSurface {
    fn is_empty(&self) -> bool {
        self.font_family.is_none()
            && self.text_size.is_none()
            && self.line_height.is_none()
            && self.text_color.is_none()
    }
}

/// The profile key of the display window's surface.
pub const SURFACE_DISPLAY: &str = "display";
/// The profile key of the history window's surface.
pub const SURFACE_HISTORY: &str = "history";
/// The profile key of the danmaku window's surface.
pub const SURFACE_DANMAKU: &str = "danmaku";
/// The profile key of the lyrics window's surface.
pub const SURFACE_LYRICS: &str = "lyrics";
/// Most surfaces one profile keeps: the built-in windows and every scene.
pub const MAX_SURFACES: usize = MAX_CUSTOM_OVERLAYS + 4;
const MAX_SURFACE_KEY_BYTES: usize = 64;
const CUSTOM_SURFACE_PREFIX: &str = "custom.";
const MAX_FONT_FAMILY_BYTES: usize = 256;

/// The four base colours every part of a skin draws from: text, accent,
/// primary surface and secondary surface. `None` fields follow the skin.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SkinPalette {
    /// Primary text colour.
    #[serde(alias = "text_color", skip_serializing_if = "Option::is_none")]
    pub text: Option<Rgba8>,
    /// Accent colour.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub accent: Option<Rgba8>,
    /// Primary surface colour.
    #[serde(alias = "box_color", skip_serializing_if = "Option::is_none")]
    pub surface: Option<Rgba8>,
    /// Secondary surface colour.
    #[serde(alias = "name_color", skip_serializing_if = "Option::is_none")]
    pub secondary: Option<Rgba8>,
}

impl SkinPalette {
    pub fn is_empty(&self) -> bool {
        self.text.is_none()
            && self.accent.is_none()
            && self.surface.is_none()
            && self.secondary.is_none()
    }

    fn adopt(&mut self, o: &Self) {
        self.text = self.text.or(o.text);
        self.accent = self.accent.or(o.accent);
        self.surface = self.surface.or(o.surface);
        self.secondary = self.secondary.or(o.secondary);
    }
}

/// The personalization key of a custom scene's surface.
pub fn custom_surface_key(id: &str) -> String {
    format!("{CUSTOM_SURFACE_PREFIX}{id}")
}

/// What the user set for one skin: its shared font, base palette,
/// component typography, overflow and parts. `None` fields follow the skin.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(from = "StoredPersonalization")]
pub struct SkinPersonalization {
    /// Body font family shared by every component of the skin.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font_family: Option<String>,
    /// The skin-wide base colours every component draws from.
    #[serde(skip_serializing_if = "SkinPalette::is_empty")]
    pub palette: SkinPalette,
    /// Size and line height per component instance.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub surfaces: BTreeMap<String, SurfacePersonalization>,
    /// Values for the skin's declared params that differ from its defaults.
    /// The skin's schema checks them when applied; a value it refuses falls
    /// back to the default, so this map never needs a migration.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, ParamValue>,
    /// `Some(false)` hides the dialogue name plate; `None` leaves it to the skin.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name_visible: Option<bool>,
    /// The name plate's size as a multiple of the skin's ([`SKIN_PART_SCALE`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name_scale: Option<f32>,
    /// The dialogue box's ornaments' size as a multiple of the skin's
    /// ([`SKIN_PART_SCALE`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub decor_scale: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub overflow: Option<Overflow>,
    /// In page mode, turn a full page on its own after this many ms.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub overflow_auto_ms: Option<u32>,
}

/// A profile as files hold it: earlier versions kept the two windows' text
/// in `display` and `history` instead of in `surfaces`.
#[derive(Default, Deserialize)]
#[serde(default)]
struct StoredPersonalization {
    font_family: Option<String>,
    palette: SkinPalette,
    text_color: Option<Rgba8>,
    /// Temporary skin-wide text block from the intermediate UI revision.
    text: Option<StoredSurface>,
    surfaces: BTreeMap<String, StoredSurface>,
    display: Option<StoredSurface>,
    history: Option<StoredSurface>,
    #[serde(deserialize_with = "lenient_params")]
    params: BTreeMap<String, ParamValue>,
    name_visible: Option<bool>,
    name_scale: Option<f32>,
    decor_scale: Option<f32>,
    // Earlier versions kept these four colours at the top level.
    name_color: Option<Rgba8>,
    box_color: Option<Rgba8>,
    accent: Option<Rgba8>,
    overflow: Option<Overflow>,
    overflow_auto_ms: Option<u32>,
}

impl From<StoredPersonalization> for SkinPersonalization {
    fn from(s: StoredPersonalization) -> Self {
        let mut surfaces = s.surfaces;
        for (key, legacy) in [(SURFACE_DISPLAY, s.display), (SURFACE_HISTORY, s.history)] {
            if let Some(p) = legacy.filter(|p| !p.is_empty()) {
                surfaces.entry(key.to_owned()).or_insert(p);
            }
        }
        let mut font_family = s
            .font_family
            .filter(|font| valid_font_family(font))
            .or_else(|| {
                s.text
                    .as_ref()
                    .and_then(|text| text.font_family.clone())
                    .filter(|font| valid_font_family(font))
            });
        for key in [
            SURFACE_DISPLAY,
            SURFACE_HISTORY,
            SURFACE_DANMAKU,
            SURFACE_LYRICS,
        ] {
            if font_family.is_none() {
                font_family = surfaces
                    .get(key)
                    .and_then(|surface| surface.font_family.clone())
                    .filter(|font| valid_font_family(font));
            }
        }
        if font_family.is_none() {
            font_family = surfaces
                .values()
                .find_map(|surface| surface.font_family.clone())
                .filter(|font| valid_font_family(font));
        }
        let text_color = s
            .text_color
            .or_else(|| s.text.as_ref().and_then(|text| text.text_color))
            .or_else(|| {
                surfaces
                    .get(SURFACE_DISPLAY)
                    .and_then(|surface| surface.text_color)
            })
            .or_else(|| {
                surfaces
                    .get(SURFACE_HISTORY)
                    .and_then(|surface| surface.text_color)
            })
            .or_else(|| surfaces.values().find_map(|surface| surface.text_color));
        // This intermediate revision had one skin-wide text block. Preserve
        // its component layout values on the two built-in text surfaces.
        if let Some(text) = s.text {
            for key in [SURFACE_DISPLAY, SURFACE_HISTORY] {
                let surface = surfaces.entry(key.to_owned()).or_default();
                surface.text_size = surface.text_size.or(text.text_size);
                surface.line_height = surface.line_height.or(text.line_height);
            }
        }
        let surfaces = surfaces
            .into_iter()
            .filter_map(|(key, surface)| {
                let surface = SurfacePersonalization {
                    text_size: surface.text_size,
                    line_height: surface.line_height,
                };
                (!surface.is_empty()).then_some((key, surface))
            })
            .collect();
        let palette = SkinPalette {
            text: s.palette.text.or(text_color),
            accent: s.palette.accent.or(s.accent),
            surface: s.palette.surface.or(s.box_color),
            secondary: s.palette.secondary.or(s.name_color),
        };
        Self {
            font_family: font_family.map(|font| font.trim().to_owned()),
            palette,
            surfaces,
            params: s.params,
            name_visible: s.name_visible,
            name_scale: s.name_scale,
            decor_scale: s.decor_scale,
            overflow: s.overflow,
            overflow_auto_ms: s.overflow_auto_ms,
        }
    }
}

/// Whether `v` is a part scale a profile keeps: in [`SKIN_PART_SCALE`].
fn part_scale_valid(v: Option<f32>) -> bool {
    v.is_none_or(|v| {
        v.is_finite() && (SKIN_PART_SCALE.0 as f32..=SKIN_PART_SCALE.1 as f32).contains(&v)
    })
}

/// `scale` within [`SKIN_PART_SCALE`], and `None` at the skin's own size.
fn sanitize_part_scale(scale: &mut Option<f32>, dirty: &mut bool) {
    let next = scale
        .map(|v| finite_or(v, 1.0).clamp(SKIN_PART_SCALE.0 as f32, SKIN_PART_SCALE.1 as f32))
        .filter(|v| (v - 1.0).abs() > 1e-3);
    set_if(scale, next, dirty);
}

fn param_entry_valid(id: &str, value: &ParamValue) -> bool {
    valid_param_id(id)
        && match value {
            ParamValue::Number(v) => v.is_finite(),
            ParamValue::Bool(_) => true,
            ParamValue::Text(t) => t.len() <= MAX_PARAM_TEXT_BYTES,
        }
}

/// Keep the well-formed entries and drop the rest instead of failing: a bad
/// param value must not make the whole settings file unreadable.
fn lenient_params<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<BTreeMap<String, ParamValue>, D::Error> {
    let Value::Object(raw) = Value::deserialize(deserializer)? else {
        return Ok(BTreeMap::new());
    };
    Ok(raw
        .into_iter()
        .filter_map(|(id, v)| {
            let value = match v {
                Value::Bool(b) => ParamValue::Bool(b),
                Value::Number(n) => ParamValue::Number(n.as_f64()?),
                Value::String(s) => ParamValue::Text(s),
                _ => return None,
            };
            param_entry_valid(&id, &value).then_some((id, value))
        })
        .take(MAX_SKIN_PARAMS)
        .collect())
}

fn valid_font_family(font: &str) -> bool {
    let font = font.trim();
    !font.is_empty() && font.len() <= MAX_FONT_FAMILY_BYTES
}

fn sanitize_font_family(font: &mut Option<String>, dirty: &mut bool) -> bool {
    if let Some(value) = font {
        let mut trimmed: String = value.trim().chars().take(MAX_FONT_FAMILY_BYTES).collect();
        while trimmed.len() > MAX_FONT_FAMILY_BYTES {
            trimmed.pop();
        }
        let next = valid_font_family(&trimmed).then_some(trimmed);
        set_if(font, next, dirty);
    }
    font.as_deref().is_none_or(valid_font_family)
}

fn surface_key_valid(key: &str) -> bool {
    !key.is_empty() && key.len() <= MAX_SURFACE_KEY_BYTES
}

const NO_SURFACE: SurfacePersonalization = SurfacePersonalization {
    text_size: None,
    line_height: None,
};

impl SkinPersonalization {
    /// The typography set for component `key`, or none.
    pub fn surface(&self, key: &str) -> &SurfacePersonalization {
        self.surfaces.get(key).unwrap_or(&NO_SURFACE)
    }

    /// Component `key`'s typography, to change.
    pub fn surface_mut(&mut self, key: &str) -> &mut SurfacePersonalization {
        self.surfaces.entry(key.to_owned()).or_default()
    }

    pub fn display(&self) -> &SurfacePersonalization {
        self.surface(SURFACE_DISPLAY)
    }

    pub fn history(&self) -> &SurfacePersonalization {
        self.surface(SURFACE_HISTORY)
    }

    /// The palette and overflow this profile sets over its skin.
    pub fn overrides(&self) -> SkinOverrides {
        SkinOverrides {
            palette: self.palette.clone(),
            overflow: self.overflow,
            overflow_auto_ms: self.overflow_auto_ms,
        }
    }

    /// Take the palette and overflow of `o` this profile does not set itself.
    fn adopt(&mut self, o: &SkinOverrides) {
        self.palette.adopt(&o.palette);
        self.overflow = self.overflow.or(o.overflow);
        self.overflow_auto_ms = self.overflow_auto_ms.or(o.overflow_auto_ms);
    }

    pub fn valid(&self) -> bool {
        self.font_family.as_deref().is_none_or(valid_font_family)
            && self.surfaces.len() <= MAX_SURFACES
            && self
                .surfaces
                .iter()
                .all(|(k, p)| surface_key_valid(k) && p.valid())
            && self.params.len() <= MAX_SKIN_PARAMS
            && self.params.iter().all(|(id, v)| param_entry_valid(id, v))
            && part_scale_valid(self.name_scale)
            && part_scale_valid(self.decor_scale)
    }

    pub(crate) fn sanitize(&mut self) -> bool {
        let mut dirty = false;
        sanitize_font_family(&mut self.font_family, &mut dirty);
        let before = self.surfaces.len();
        self.surfaces.retain(|k, _| surface_key_valid(k));
        for p in self.surfaces.values_mut() {
            dirty |= p.sanitize();
        }
        self.surfaces.retain(|_, p| !p.is_empty());
        while self.surfaces.len() > MAX_SURFACES {
            self.surfaces.pop_last();
        }
        dirty |= self.surfaces.len() != before;
        let before = self.params.len();
        self.params.retain(|id, v| param_entry_valid(id, v));
        while self.params.len() > MAX_SKIN_PARAMS {
            self.params.pop_last();
        }
        dirty |= self.params.len() != before;
        sanitize_part_scale(&mut self.name_scale, &mut dirty);
        sanitize_part_scale(&mut self.decor_scale, &mut dirty);
        dirty
    }
}

/// What the user sets over a skin's visual style: its base palette and
/// overflow. Usually a projection of [`SkinPersonalization`].
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(from = "StoredOverrides")]
pub struct SkinOverrides {
    #[serde(skip_serializing_if = "SkinPalette::is_empty")]
    pub palette: SkinPalette,
    pub overflow: Option<Overflow>,
    /// In page mode, turn a full page on its own after this many ms.
    pub overflow_auto_ms: Option<u32>,
}

/// An override block as earlier versions stored it: colours at the top level
/// rather than in `palette`.
#[derive(Default, Deserialize)]
#[serde(default)]
struct StoredOverrides {
    palette: SkinPalette,
    text_color: Option<Rgba8>,
    accent: Option<Rgba8>,
    box_color: Option<Rgba8>,
    name_color: Option<Rgba8>,
    overflow: Option<Overflow>,
    overflow_auto_ms: Option<u32>,
}

impl From<StoredOverrides> for SkinOverrides {
    fn from(s: StoredOverrides) -> Self {
        let mut palette = s.palette;
        palette.text = palette.text.or(s.text_color);
        palette.accent = palette.accent.or(s.accent);
        palette.surface = palette.surface.or(s.box_color);
        palette.secondary = palette.secondary.or(s.name_color);
        Self {
            palette,
            overflow: s.overflow,
            overflow_auto_ms: s.overflow_auto_ms,
        }
    }
}

impl SkinOverrides {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SkinSettings {
    pub advanced_effects: bool,
    /// Skin backgrounds move. Off, each is drawn once at rest and that frame
    /// is reused.
    pub motion: bool,
    /// Frames per second for the display window's skin animation: 30 or 60.
    /// Typing and other glyph motion are not held to it.
    pub frame_rate: u32,
    pub id: String,
    /// Colours and overflow set over every skin by earlier versions; moved
    /// into the profile of the skin in use on load.
    #[serde(rename = "overrides", skip_serializing_if = "SkinOverrides::is_empty")]
    pub legacy_overrides: SkinOverrides,
    /// What the user set for each skin, by skin id.
    pub personalizations: BTreeMap<String, SkinPersonalization>,
    /// Reload folder skins when their files change (for skin authors).
    pub hot_reload: bool,
}

impl Default for SkinSettings {
    fn default() -> Self {
        Self {
            advanced_effects: true,
            motion: true,
            frame_rate: SKIN_FRAME_RATES[0],
            id: DEFAULT_SKIN.into(),
            legacy_overrides: SkinOverrides::default(),
            personalizations: BTreeMap::new(),
            hot_reload: false,
        }
    }
}

impl SkinSettings {
    pub(crate) fn sanitize(&mut self) -> bool {
        let mut dirty = false;
        if !SKIN_FRAME_RATES.contains(&self.frame_rate) {
            self.frame_rate = SKIN_FRAME_RATES[0];
            dirty = true;
        }
        for profile in self.personalizations.values_mut() {
            dirty |= profile.sanitize();
        }
        if self.id.is_empty() {
            self.id = DEFAULT_SKIN.into();
            dirty = true;
        }
        if !self.legacy_overrides.is_empty() {
            let o = std::mem::take(&mut self.legacy_overrides);
            self.personalizations
                .entry(self.id.clone())
                .or_default()
                .adopt(&o);
            dirty = true;
        }
        dirty
    }

    /// Sanitize personalization after the owning look's overlays are known.
    /// Orphan custom scenes are removed before the count cap is enforced, so
    /// stale entries cannot displace the live built-in or scene surfaces.
    pub(crate) fn sanitize_for_overlays(&mut self, overlays: &Overlays) -> bool {
        let live: BTreeSet<String> = overlays
            .custom
            .iter()
            .map(|scene| scene.id.clone())
            .collect();
        let mut dirty = false;
        for profile in self.personalizations.values_mut() {
            let before = profile.surfaces.len();
            profile.surfaces.retain(|key, _| {
                matches!(
                    key.as_str(),
                    SURFACE_DISPLAY | SURFACE_HISTORY | SURFACE_DANMAKU | SURFACE_LYRICS
                ) || key
                    .strip_prefix(CUSTOM_SURFACE_PREFIX)
                    .is_some_and(|id| live.contains(id))
            });
            dirty |= profile.surfaces.len() != before;
        }
        dirty |= self.sanitize();
        dirty
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Lock {
    /// Clicks pass through the whole window.
    Locked,
    /// Drag anywhere to move; use the wheel to scale the window.
    #[default]
    Interactive,
}

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CaptureBackground {
    #[default]
    Transparent,
    /// A solid key colour for capture tools without alpha.
    Chroma { color: Rgba8 },
}

fn is_false(v: &bool) -> bool {
    !*v
}

/// Shared window/capture configuration for both built-in and custom overlays.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OverlayWindowConfig {
    pub visible: bool,
    pub lock: Lock,
    pub always_on_top: bool,
    pub background: CaptureBackground,
    /// Logical size override; `None` uses the skin's size.
    pub size: Option<[f32; 2]>,
    /// Write the dialogue top to bottom. The skin's portrait layout still
    /// follows the window's shape.
    pub vertical_text: bool,
    /// Which side of vertical text the name plate stands on.
    pub vertical_name_side: NameSide,
    /// Optional per-overlay skin package ID override; `None` follows `skin.id`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skin: Option<String>,
    /// Opt out of the active skin's custom `overrides` template and render
    /// the universal built-in or external template instead.
    #[serde(default, skip_serializing_if = "is_false")]
    pub force_universal_template: bool,
    /// Per-overlay overrides for the bound template's `[params]`.
    #[serde(
        default,
        skip_serializing_if = "BTreeMap::is_empty",
        deserialize_with = "lenient_params"
    )]
    pub template_params: BTreeMap<String, ParamValue>,
}

impl Default for OverlayWindowConfig {
    fn default() -> Self {
        Self {
            visible: false,
            lock: Lock::Interactive,
            always_on_top: true,
            background: CaptureBackground::Transparent,
            size: None,
            vertical_text: false,
            vertical_name_side: NameSide::Right,
            skin: None,
            force_universal_template: false,
            template_params: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct OverlaySettings {
    #[serde(flatten)]
    pub window: OverlayWindowConfig,
    /// Optional declarative template ID rendered by this overlay.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub template: Option<String>,
}

impl std::ops::Deref for OverlaySettings {
    type Target = OverlayWindowConfig;

    fn deref(&self) -> &Self::Target {
        &self.window
    }
}

impl std::ops::DerefMut for OverlaySettings {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.window
    }
}

/// Where the name plate goes beside vertical text: heading the columns on
/// the right (where reading starts), or closing them on the left.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NameSide {
    #[default]
    Right,
    Left,
}

/// Input window state (not a broadcast overlay).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct InputWindowSettings {
    pub visible: bool,
    pub always_on_top: bool,
    /// The control palette's groups folded to their heading, one bit each
    /// (see [`Self::control_group_folded`]).
    pub folded_controls: u8,
    /// Whether the live chat pane above the Input composer is expanded.
    pub chat_open: bool,
}

impl Default for InputWindowSettings {
    fn default() -> Self {
        Self {
            visible: true,
            always_on_top: false,
            folded_controls: 0,
            chat_open: true,
        }
    }
}

impl InputWindowSettings {
    /// Whether group `index` in the bitmask `folded_controls` shows only its heading.
    pub const fn is_control_group_folded(folded_controls: u8, index: u8) -> bool {
        index < 8 && folded_controls & (1 << index) != 0
    }

    /// Toggle group `index` in the bitmask `folded_controls`.
    pub const fn toggled_control_group(folded_controls: u8, index: u8) -> u8 {
        if index < 8 {
            folded_controls ^ (1 << index)
        } else {
            folded_controls
        }
    }

    /// The control palette's group `index` shows only its heading.
    pub fn control_group_folded(&self, index: u8) -> bool {
        Self::is_control_group_folded(self.folded_controls, index)
    }

    /// Fold the control palette's group `index`, or open it again.
    pub fn toggle_control_group(&mut self, index: u8) {
        self.folded_controls = Self::toggled_control_group(self.folded_controls, index);
    }
}

/// User-configured independent scene overlay backed by any template ID.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SceneOverlayConfig {
    pub id: String,
    pub label: String,
    #[serde(flatten)]
    pub overlay: OverlaySettings,
}

impl Default for SceneOverlayConfig {
    fn default() -> Self {
        Self {
            id: String::new(),
            label: String::new(),
            overlay: OverlaySettings {
                window: OverlayWindowConfig::default(),
                template: Some("nanatype.now_playing".into()),
            },
        }
    }
}

impl std::ops::Deref for SceneOverlayConfig {
    type Target = OverlaySettings;

    fn deref(&self) -> &Self::Target {
        &self.overlay
    }
}

impl std::ops::DerefMut for SceneOverlayConfig {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.overlay
    }
}

/// The built-in template that draws the dialogue as a single-line subtitle
/// bar (`nanatype_template::TEMPLATE_SUBTITLE_LINE`).
const SUBTITLE_LINE_TEMPLATE: &str = "nanatype.subtitle_line";
/// The built-in standard dialogue box template.
const DIALOGUE_TEMPLATE: &str = "nanatype.dialogue";
/// The built-in lyrics list template, whose `mode` the lyrics window's
/// single-line switch used to set.
const LYRICS_TEMPLATE: &str = "nanatype.lyrics";

/// The single-line subtitle switches from before the subtitle bar was a
/// template: `skin.single_line` (the display window) and `lyrics.single_line`
/// (`follow` / `on` / `off`, the lyrics window). A window that showed the bar
/// with the standard dialogue box now runs `nanatype.subtitle_line`; a lyrics
/// window running the lyrics list keeps the `mode` the switch gave it.
pub(crate) fn migrate_single_line(value: &mut Value) {
    let Some(root) = value.as_object_mut() else {
        return;
    };
    let take = |root: &mut serde_json::Map<String, Value>, section: &str| {
        root.get_mut(section)
            .and_then(Value::as_object_mut)
            .and_then(|s| s.remove("single_line"))
    };
    let display = take(root, "skin").and_then(|v| v.as_bool());
    let lyrics = take(root, "lyrics");
    if display.is_none() && lyrics.is_none() {
        return;
    }
    let display = display.unwrap_or(false);
    let lyrics = match lyrics.as_ref().and_then(Value::as_str) {
        Some("on") => true,
        Some("off") => false,
        _ => display,
    };
    let overlays = root
        .entry("overlays")
        .or_insert_with(|| Value::Object(Default::default()));
    let Some(overlays) = overlays.as_object_mut() else {
        return;
    };
    for (key, single_line) in [("display", display), ("lyrics", lyrics)] {
        let overlay = overlays.entry(key).or_insert_with(|| {
            let default = if key == "display" {
                default_display_overlay()
            } else {
                OverlaySettings::default()
            };
            serde_json::to_value(default).unwrap_or_else(|_| Value::Object(Default::default()))
        });
        let Some(overlay) = overlay.as_object_mut() else {
            continue;
        };
        let template = overlay
            .get("template")
            .and_then(Value::as_str)
            .unwrap_or("");
        if template.is_empty() || template == DIALOGUE_TEMPLATE {
            if single_line {
                overlay.insert("template".into(), SUBTITLE_LINE_TEMPLATE.into());
                overlay.remove("template_params");
            }
        } else if key == "lyrics" && template == LYRICS_TEMPLATE {
            let params = overlay
                .entry("template_params")
                .or_insert_with(|| Value::Object(Default::default()));
            if let Some(params) = params.as_object_mut() {
                params
                    .entry("mode")
                    .or_insert_with(|| if single_line { "single" } else { "scroll" }.into());
            }
        }
    }
}

fn default_display_overlay() -> OverlaySettings {
    OverlaySettings {
        window: OverlayWindowConfig {
            visible: true,
            ..OverlayWindowConfig::default()
        },
        template: None,
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Overlays {
    #[serde(default = "default_display_overlay")]
    pub display: OverlaySettings,
    pub history: OverlaySettings,
    pub danmaku: OverlaySettings,
    pub lyrics: OverlaySettings,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub custom: Vec<SceneOverlayConfig>,
}

impl Default for Overlays {
    fn default() -> Self {
        Self {
            display: default_display_overlay(),
            history: OverlaySettings::default(),
            danmaku: OverlaySettings::default(),
            lyrics: OverlaySettings::default(),
            custom: Vec::new(),
        }
    }
}

fn valid_overlay_id(id: &str) -> bool {
    (1..=48).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
}

fn valid_template_segment(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id.split('.').all(|seg| {
            !seg.is_empty()
                && seg
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
        })
}

pub(crate) fn valid_template_id(id: &str) -> bool {
    if let Some((pkg, stem)) = id.split_once('/') {
        !stem.contains('/') && nanatype_model::valid_package_id(pkg) && valid_template_segment(stem)
    } else {
        valid_template_segment(id)
    }
}

fn sanitize_overlay_window(o: &mut OverlayWindowConfig, dirty: &mut bool) {
    if let Some([w, h]) = o.size.as_mut() {
        super::clamp_f32(w, 760.0, 160.0, 8192.0, dirty);
        super::clamp_f32(h, 200.0, 60.0, 8192.0, dirty);
    }
    if o.skin
        .as_ref()
        .is_some_and(|id| !nanatype_model::valid_package_id(id))
    {
        o.skin = None;
        *dirty = true;
    }
    let before = o.template_params.len();
    o.template_params.retain(|id, v| param_entry_valid(id, v));
    while o.template_params.len() > MAX_SKIN_PARAMS {
        o.template_params.pop_last();
    }
    *dirty |= o.template_params.len() != before;
}

fn sanitize_overlay(o: &mut OverlaySettings, dirty: &mut bool) {
    sanitize_overlay_window(&mut o.window, dirty);
    if o.template.as_ref().is_some_and(|t| !valid_template_id(t)) {
        o.template = None;
        *dirty = true;
    }
}

impl Overlays {
    /// Any broadcast overlay is locked (click-through).
    pub fn any_locked(&self) -> bool {
        [
            self.display.lock,
            self.history.lock,
            self.danmaku.lock,
            self.lyrics.lock,
        ]
        .into_iter()
        .chain(self.custom.iter().map(|c| c.overlay.lock))
        .any(|l| l == Lock::Locked)
    }

    /// Clear every per-overlay skin override referencing `skin_id`.
    pub fn clear_skin_override(&mut self, skin_id: &str) -> bool {
        let mut changed = false;
        for o in [
            &mut self.display.window,
            &mut self.history.window,
            &mut self.danmaku.window,
            &mut self.lyrics.window,
        ]
        .into_iter()
        .chain(self.custom.iter_mut().map(|c| &mut c.overlay.window))
        {
            if o.skin.as_deref() == Some(skin_id) {
                o.skin = None;
                changed = true;
            }
        }
        changed
    }

    /// Lock the display, history, danmaku, lyrics and custom overlays
    /// (clicks pass through them), or unlock them all when any broadcast overlay is locked.
    pub fn toggle_lock(&mut self) {
        let lock = if self.any_locked() {
            Lock::Interactive
        } else {
            Lock::Locked
        };
        for o in [
            &mut self.display.window,
            &mut self.history.window,
            &mut self.danmaku.window,
            &mut self.lyrics.window,
        ]
        .into_iter()
        .chain(self.custom.iter_mut().map(|c| &mut c.overlay.window))
        {
            o.lock = lock;
        }
    }

    /// Whether any user-configured custom scene overlay is currently shown.
    pub fn any_custom_visible(&self) -> bool {
        self.custom.iter().any(|c| c.overlay.visible)
    }

    /// Append a visible custom scene overlay bound to `template`, named with the
    /// first free `scene-N` id. Returns that id, or `None` at [`MAX_CUSTOM_OVERLAYS`].
    pub fn add_custom(&mut self, template: &str) -> Option<String> {
        if self.custom.len() >= MAX_CUSTOM_OVERLAYS {
            return None;
        }
        let id = (1_usize..)
            .map(|n| format!("scene-{n}"))
            .find(|candidate| !self.custom.iter().any(|c| &c.id == candidate))?;
        self.custom.push(SceneOverlayConfig {
            id: id.clone(),
            label: id.clone(),
            overlay: OverlaySettings {
                window: OverlayWindowConfig {
                    visible: true,
                    ..OverlayWindowConfig::default()
                },
                template: Some(template.to_owned()),
            },
        });
        Some(id)
    }

    pub(crate) fn sanitize(&mut self) -> bool {
        let mut dirty = false;
        for o in [
            &mut self.display,
            &mut self.history,
            &mut self.danmaku,
            &mut self.lyrics,
        ] {
            sanitize_overlay(o, &mut dirty);
        }
        let mut seen = BTreeSet::new();
        let before = self.custom.len();
        self.custom.retain(|c| {
            valid_overlay_id(&c.id)
                && c.overlay.template.as_deref().is_some_and(valid_template_id)
                && seen.insert(c.id.clone())
        });
        if self.custom.len() > MAX_CUSTOM_OVERLAYS {
            self.custom.truncate(MAX_CUSTOM_OVERLAYS);
        }
        dirty |= self.custom.len() != before;
        for c in &mut self.custom {
            super::trim_take(&mut c.label, 64, &mut dirty);
            sanitize_overlay_window(&mut c.overlay.window, &mut dirty);
        }
        dirty
    }
}

/// `width × height` scaled down, keeping its aspect, until it fits 1080p
/// either way round, in whole pixels of at least [`OUTPUT_MIN`]. `None` for
/// a size that is not a size (under half a pixel, not finite).
pub fn fit_output_size(width: f64, height: f64) -> Option<[u32; 2]> {
    if !(width.is_finite() && height.is_finite() && width >= 0.5 && height >= 0.5) {
        return None;
    }
    let (long, short) = (width.max(height), width.min(height));
    let scale = (f64::from(OUTPUT_MAX_LONG) / long)
        .min(f64::from(OUTPUT_MAX_SHORT) / short)
        .min(1.0);
    let side = |v: f64| ((v * scale).round() as u32).clamp(OUTPUT_MIN, OUTPUT_MAX_LONG);
    Some([side(width), side(height)])
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SpoutOutput {
    pub enabled: bool,
    pub name: String,
    /// Fixed sender size; `None` follows the window. Also what is sent while
    /// the OBS source below cannot be read.
    pub size: Option<[u32; 2]>,
    /// Straight alpha for receivers without a premultiplied mode.
    pub straight_alpha: bool,
    /// The OBS source (in the program scene) whose bounding box sets the
    /// size while OBS is linked; empty for none.
    pub obs_source: String,
}

impl SpoutOutput {
    pub(crate) fn sanitize(&mut self, dirty: &mut bool) {
        super::trim_take(&mut self.name, 255, dirty);
        let obs_trimmed: String = self.obs_source.chars().take(255).collect();
        if self.obs_source != obs_trimmed {
            self.obs_source = obs_trimmed;
            *dirty = true;
        }
        if let Some([w, h]) = self.size {
            let next = fit_output_size(f64::from(w.max(1)), f64::from(h.max(1)));
            set_if(&mut self.size, next, dirty);
        }
    }
}

/// The obs-websocket server (OBS › Tools › WebSocket Server Settings). Its
/// password is kept in the system's secret store, never here.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ObsLink {
    pub enabled: bool,
    pub host: String,
    pub port: u16,
    /// Send each line as it starts playing to OBS's own stream captions
    /// (CEA-608, sent with the stream while it is live).
    pub captions: bool,
    /// Switch to a character when OBS's program scene changes to a scene
    /// named here; other scenes leave the character as it is.
    #[serde(alias = "scene_profiles")]
    pub scene_characters: Vec<SceneCharacter>,
}

/// Most scene rules kept.
pub const MAX_SCENE_RULES: usize = 64;

/// One OBS scene and the character it brings.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SceneCharacter {
    /// The scene's name in OBS.
    pub scene: String,
    /// The character's id ([`crate::Character::id`]).
    pub character: String,
    /// Legacy: the profile the rule brought before looks moved to the
    /// characters; [`crate::migrate_profiles`] turns it into `character`.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub profile: String,
}

impl ObsLink {
    /// The character `scene` brings, if a rule names one.
    pub fn character_for(&self, scene: &str) -> Option<&str> {
        self.scene_characters
            .iter()
            .find(|r| r.scene == scene && !r.character.is_empty())
            .map(|r| r.character.as_str())
    }
}

impl Default for ObsLink {
    fn default() -> Self {
        Self {
            enabled: false,
            host: "127.0.0.1".into(),
            port: 4455,
            captions: false,
            scene_characters: Vec::new(),
        }
    }
}

fn default_display_output() -> SpoutOutput {
    SpoutOutput {
        enabled: false,
        name: "NanaType Display".into(),
        ..SpoutOutput::default()
    }
}

fn default_history_output() -> SpoutOutput {
    SpoutOutput {
        enabled: false,
        name: "NanaType History".into(),
        ..SpoutOutput::default()
    }
}

fn default_danmaku_output() -> SpoutOutput {
    SpoutOutput {
        enabled: false,
        name: "NanaType Danmaku".into(),
        ..SpoutOutput::default()
    }
}

fn default_lyrics_output() -> SpoutOutput {
    SpoutOutput {
        enabled: false,
        name: "NanaType Lyrics".into(),
        ..SpoutOutput::default()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OutputSettings {
    #[serde(default = "default_display_output")]
    pub display: SpoutOutput,
    #[serde(default = "default_history_output")]
    pub history: SpoutOutput,
    #[serde(default = "default_danmaku_output")]
    pub danmaku: SpoutOutput,
    #[serde(default = "default_lyrics_output")]
    pub lyrics: SpoutOutput,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub custom: BTreeMap<String, SpoutOutput>,
    pub obs: ObsLink,
}

impl Default for OutputSettings {
    fn default() -> Self {
        Self {
            display: default_display_output(),
            history: default_history_output(),
            danmaku: default_danmaku_output(),
            lyrics: default_lyrics_output(),
            custom: BTreeMap::new(),
            obs: ObsLink::default(),
        }
    }
}

impl OutputSettings {
    pub(crate) fn sanitize(&mut self) -> bool {
        let mut dirty = false;
        for out in [
            &mut self.display,
            &mut self.history,
            &mut self.danmaku,
            &mut self.lyrics,
        ] {
            out.sanitize(&mut dirty);
        }
        let before_custom = self.custom.len();
        self.custom.retain(|id, _| valid_overlay_id(id));
        dirty |= self.custom.len() != before_custom;
        for out in self.custom.values_mut() {
            out.sanitize(&mut dirty);
        }
        if self.display.name.is_empty() {
            self.display.name = default_display_output().name;
            dirty = true;
        }
        if self.history.name.is_empty() {
            self.history.name = default_history_output().name;
            dirty = true;
        }
        if self.danmaku.name.is_empty() {
            self.danmaku.name = default_danmaku_output().name;
            dirty = true;
        }
        if self.lyrics.name.is_empty() {
            self.lyrics.name = default_lyrics_output().name;
            dirty = true;
        }
        super::trim_take(&mut self.obs.host, 255, &mut dirty);
        if self.obs.scene_characters.len() > MAX_SCENE_RULES {
            self.obs.scene_characters.truncate(MAX_SCENE_RULES);
            dirty = true;
        }
        for rule in &mut self.obs.scene_characters {
            // Scene names keep their spaces: OBS matches them exactly.
            if rule.scene.chars().count() > 255 {
                rule.scene = rule.scene.chars().take(255).collect();
                dirty = true;
            }
            super::trim_take(&mut rule.character, 32, &mut dirty);
            super::trim_take(&mut rule.profile, 64, &mut dirty);
        }
        if self.obs.port == 0 {
            self.obs.port = ObsLink::default().port;
            dirty = true;
        }
        dirty
    }
}

#[cfg(test)]
mod single_line_migration_tests {
    use super::*;
    use serde_json::json;

    fn load(mut value: Value) -> crate::Settings {
        crate::schema::migrate_legacy(&mut value);
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn display_switch_becomes_the_subtitle_line_template() {
        let s = load(json!({ "skin": { "single_line": true } }));
        assert_eq!(
            s.overlays.display.template.as_deref(),
            Some(SUBTITLE_LINE_TEMPLATE)
        );
        // "follow" (the default) followed the display window.
        assert_eq!(
            s.overlays.lyrics.template.as_deref(),
            Some(SUBTITLE_LINE_TEMPLATE)
        );
        // A display overlay the file never wrote keeps its own defaults.
        assert!(s.overlays.display.visible);

        let off = load(json!({ "skin": { "single_line": false } }));
        assert_eq!(off.overlays.display.template, None);
        assert_eq!(off.overlays.lyrics.template, None);
    }

    #[test]
    fn lyrics_switch_overrides_follow_and_keeps_other_templates() {
        let s = load(json!({
            "skin": { "single_line": true },
            "lyrics": { "single_line": "off" },
            "overlays": { "display": { "template": "acme.pkg/bar" } },
        }));
        assert_eq!(s.overlays.display.template.as_deref(), Some("acme.pkg/bar"));
        assert_eq!(s.overlays.lyrics.template, None);

        let on = load(json!({
            "lyrics": { "single_line": "on" },
            "overlays": { "lyrics": { "template": DIALOGUE_TEMPLATE } },
        }));
        assert_eq!(
            on.overlays.lyrics.template.as_deref(),
            Some(SUBTITLE_LINE_TEMPLATE)
        );
        assert_eq!(on.overlays.display.template, None);
    }

    #[test]
    fn lyrics_list_keeps_the_mode_the_switch_gave_it() {
        let mode = |s: &crate::Settings| s.overlays.lyrics.template_params.get("mode").cloned();
        let single = load(json!({
            "lyrics": { "single_line": "on" },
            "overlays": { "lyrics": { "template": LYRICS_TEMPLATE } },
        }));
        assert_eq!(
            single.overlays.lyrics.template.as_deref(),
            Some(LYRICS_TEMPLATE)
        );
        assert_eq!(mode(&single), Some(ParamValue::Text("single".into())));

        let scroll = load(json!({
            "lyrics": { "single_line": "follow" },
            "overlays": { "lyrics": { "template": LYRICS_TEMPLATE } },
        }));
        assert_eq!(mode(&scroll), Some(ParamValue::Text("scroll".into())));

        let chosen = load(json!({
            "lyrics": { "single_line": "on" },
            "overlays": { "lyrics": {
                "template": LYRICS_TEMPLATE,
                "template_params": { "mode": "dual" },
            } },
        }));
        assert_eq!(mode(&chosen), Some(ParamValue::Text("dual".into())));
    }

    #[test]
    fn files_without_the_switches_are_left_alone() {
        let mut value = json!({ "skin": { "id": "nanatype.halo" } });
        let before = value.clone();
        migrate_single_line(&mut value);
        assert_eq!(value, before);
    }
}
