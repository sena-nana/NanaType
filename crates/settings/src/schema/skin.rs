use std::collections::{BTreeMap, BTreeSet};

use nanatype_model::{Overflow, ParamValue, Rgba8, valid_param_id};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{clamp_f32, clamp_f32_opt, finite_or, set_if};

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
/// Partner seats in a co-op room: everyone but the local person, in seat
/// order (the host, then guests as they joined).
pub const PARTNER_SEATS: usize = 7;

/// User tweaks applied on top of the active skin.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SurfacePersonalization {
    pub font_family: Option<String>,
    pub text_size: Option<f32>,
    pub line_height: Option<f32>,
    pub text_color: Option<Rgba8>,
    /// Native client size, including the skin's overscan.
    pub size: Option<[f32; 2]>,
}

impl SurfacePersonalization {
    pub fn valid(&self) -> bool {
        self.text_size
            .is_none_or(|v| v.is_finite() && (8.0..=200.0).contains(&v))
            && self
                .line_height
                .is_none_or(|v| v.is_finite() && (1.0..=3.0).contains(&v))
            && self.size.is_none_or(|[w, h]| {
                w.is_finite()
                    && h.is_finite()
                    && (160.0..=8192.0).contains(&w)
                    && (96.0..=8192.0).contains(&h)
            })
            && self
                .font_family
                .as_ref()
                .is_none_or(|v| !v.trim().is_empty() && v.len() <= 256)
    }

    pub(crate) fn sanitize(&mut self) -> bool {
        let mut dirty = false;
        clamp_f32_opt(&mut self.text_size, 28.0, 8.0, 200.0, &mut dirty);
        clamp_f32_opt(&mut self.line_height, 1.4, 1.0, 3.0, &mut dirty);
        if let Some([w, h]) = &mut self.size {
            clamp_f32(w, 760.0, 160.0, 8192.0, &mut dirty);
            clamp_f32(h, 200.0, 96.0, 8192.0, &mut dirty);
        }
        if let Some(v) = &self.font_family {
            let mut trimmed: String = v.trim().chars().take(256).collect();
            while trimmed.len() > 256 {
                trimmed.pop();
            }
            if trimmed.is_empty() {
                self.font_family = None;
                dirty = true;
            } else if *v != trimmed {
                self.font_family = Some(trimmed);
                dirty = true;
            }
        }
        dirty
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SkinPersonalization {
    pub display: SurfacePersonalization,
    pub history: SurfacePersonalization,
    /// Values for the skin's declared params that differ from its defaults.
    /// The skin's schema checks them when applied; a value it refuses falls
    /// back to the default, so this map never needs a migration.
    #[serde(
        skip_serializing_if = "BTreeMap::is_empty",
        deserialize_with = "lenient_params"
    )]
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

impl SkinPersonalization {
    pub fn valid(&self) -> bool {
        self.display.valid()
            && self.history.valid()
            && self.params.len() <= MAX_SKIN_PARAMS
            && self.params.iter().all(|(id, v)| param_entry_valid(id, v))
            && part_scale_valid(self.name_scale)
            && part_scale_valid(self.decor_scale)
    }

    pub(crate) fn sanitize(&mut self) -> bool {
        let mut dirty = self.display.sanitize();
        dirty |= self.history.sanitize();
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

/// What the user sets over every skin. What they set for one skin is its
/// [`SkinPersonalization`].
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SkinOverrides {
    pub name_color: Option<Rgba8>,
    pub box_color: Option<Rgba8>,
    pub accent: Option<Rgba8>,
    pub overflow: Option<Overflow>,
    /// In page mode, turn a full page on its own after this many ms.
    pub overflow_auto_ms: Option<u32>,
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
    /// Display any skin as a single-line horizontally sliding subtitle bar,
    /// hiding the name plate, portrait, and reply quote.
    pub single_line: bool,
    pub overrides: SkinOverrides,
    /// An entry replaces legacy body overrides; None fields mean skin defaults.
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
            single_line: false,
            overrides: SkinOverrides::default(),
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
        if self.overrides.overflow == Some(Overflow::Ticker) {
            self.single_line = true;
            self.overrides.overflow = None;
            dirty = true;
        }
        for profile in self.personalizations.values_mut() {
            dirty |= profile.sanitize();
        }
        if self.id.is_empty() {
            self.id = DEFAULT_SKIN.into();
            dirty = true;
        }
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
    #[serde(alias = "edit_layout")]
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

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OverlaySettings {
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
    /// Optional declarative template ID rendered by this overlay.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub template: Option<String>,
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

/// Where the name plate goes beside vertical text: heading the columns on
/// the right (where reading starts), or closing them on the left.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NameSide {
    #[default]
    Right,
    Left,
}

impl Default for OverlaySettings {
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
            template: None,
            force_universal_template: false,
            template_params: BTreeMap::new(),
        }
    }
}

/// User-configured independent scene overlay backed by any template ID.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SceneOverlayConfig {
    pub id: String,
    pub label: String,
    pub template: String,
    #[serde(flatten)]
    pub overlay: OverlaySettings,
    pub output: SpoutOutput,
}

impl Default for SceneOverlayConfig {
    fn default() -> Self {
        Self {
            id: String::new(),
            label: String::new(),
            template: "nanatype.now_playing".into(),
            overlay: OverlaySettings::default(),
            output: SpoutOutput::default(),
        }
    }
}

fn default_input_overlay() -> OverlaySettings {
    OverlaySettings {
        visible: true,
        always_on_top: false,
        ..OverlaySettings::default()
    }
}

fn default_display_overlay() -> OverlaySettings {
    OverlaySettings {
        visible: true,
        ..OverlaySettings::default()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Overlays {
    #[serde(default = "default_input_overlay")]
    pub input: OverlaySettings,
    #[serde(default = "default_display_overlay")]
    pub display: OverlaySettings,
    pub peer_display: OverlaySettings,
    pub history: OverlaySettings,
    pub danmaku: OverlaySettings,
    pub lyrics: OverlaySettings,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub custom: Vec<SceneOverlayConfig>,
}

impl Default for Overlays {
    fn default() -> Self {
        Self {
            input: default_input_overlay(),
            display: default_display_overlay(),
            peer_display: OverlaySettings::default(),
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

fn valid_template_id(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id.split('.').all(|seg| {
            !seg.is_empty()
                && seg
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
        })
}

fn sanitize_overlay(o: &mut OverlaySettings, dirty: &mut bool) {
    if let Some([w, h]) = o.size.as_mut() {
        clamp_f32(w, 760.0, 160.0, 8192.0, dirty);
        clamp_f32(h, 200.0, 60.0, 8192.0, dirty);
    }
    if o.skin
        .as_ref()
        .is_some_and(|id| !nanatype_model::valid_package_id(id))
    {
        o.skin = None;
        *dirty = true;
    }
    if o.template.as_ref().is_some_and(|t| !valid_template_id(t)) {
        o.template = None;
        *dirty = true;
    }
    if let Some(t) = o.template.as_deref() {
        let normalized = match t {
            "now_playing" => Some("nanatype.now_playing"),
            "lyrics" => Some("nanatype.lyrics"),
            _ => None,
        };
        if let Some(norm) = normalized {
            o.template = Some(norm.to_owned());
            *dirty = true;
        }
    }
    let before = o.template_params.len();
    o.template_params.retain(|id, v| param_entry_valid(id, v));
    while o.template_params.len() > MAX_SKIN_PARAMS {
        o.template_params.pop_last();
    }
    *dirty |= o.template_params.len() != before;
}

impl Overlays {
    /// Whether any broadcast overlay is locked (click-through).
    pub fn any_locked(&self) -> bool {
        [
            self.display.lock,
            self.peer_display.lock,
            self.history.lock,
            self.danmaku.lock,
            self.lyrics.lock,
        ]
        .into_iter()
        .chain(self.custom.iter().map(|c| c.overlay.lock))
        .any(|l| l == Lock::Locked)
    }

    /// Lock the display, partner, history, danmaku, lyrics and custom overlays
    /// (clicks pass through them), or unlock them all when any broadcast overlay is locked.
    pub fn toggle_lock(&mut self) {
        let lock = if self.any_locked() {
            Lock::Interactive
        } else {
            Lock::Locked
        };
        for o in [
            &mut self.display,
            &mut self.peer_display,
            &mut self.history,
            &mut self.danmaku,
            &mut self.lyrics,
        ]
        .into_iter()
        .chain(self.custom.iter_mut().map(|c| &mut c.overlay))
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
            template: template.to_owned(),
            overlay: OverlaySettings {
                visible: true,
                ..Default::default()
            },
            ..Default::default()
        });
        Some(id)
    }

    pub(crate) fn sanitize(&mut self) -> bool {
        let mut dirty = false;
        for o in [
            &mut self.input,
            &mut self.display,
            &mut self.peer_display,
            &mut self.history,
            &mut self.danmaku,
            &mut self.lyrics,
        ] {
            sanitize_overlay(o, &mut dirty);
        }
        let mut seen = BTreeSet::new();
        let before = self.custom.len();
        self.custom.retain(|c| {
            valid_overlay_id(&c.id) && valid_template_id(&c.template) && seen.insert(c.id.clone())
        });
        if self.custom.len() > MAX_CUSTOM_OVERLAYS {
            self.custom.truncate(MAX_CUSTOM_OVERLAYS);
        }
        dirty |= self.custom.len() != before;
        for c in &mut self.custom {
            super::trim_take(&mut c.label, 64, &mut dirty);
            sanitize_overlay(&mut c.overlay, &mut dirty);
            super::trim_take(&mut c.output.name, 255, &mut dirty);
            let obs_trimmed: String = c.output.obs_source.chars().take(255).collect();
            if c.output.obs_source != obs_trimmed {
                c.output.obs_source = obs_trimmed;
                dirty = true;
            }
            if let Some([w, h]) = c.output.size {
                let next = fit_output_size(f64::from(w.max(1)), f64::from(h.max(1)));
                set_if(&mut c.output.size, next, &mut dirty);
            }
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
    /// The size that box gives now, already fitted to 1080p. Runtime only:
    /// never saved, and `None` whenever OBS cannot say.
    #[serde(skip)]
    pub obs_size: Option<[u32; 2]>,
}

impl SpoutOutput {
    /// The size to send: OBS's bounding box when known, else the fixed
    /// size; `None` follows the window.
    pub fn extent(&self) -> Option<[u32; 2]> {
        self.obs_size.or(self.size)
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
    /// Switch to a profile when OBS's program scene changes to a scene named
    /// here; other scenes leave the profile as it is.
    pub scene_profiles: Vec<SceneProfile>,
}

/// Most scene rules kept.
pub const MAX_SCENE_PROFILES: usize = 64;

/// One OBS scene and the profile it brings.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SceneProfile {
    /// The scene's name in OBS.
    pub scene: String,
    /// The profile's id (`profiles/<id>.json`).
    pub profile: String,
}

impl ObsLink {
    /// The profile `scene` brings, if a rule names it.
    pub fn profile_for(&self, scene: &str) -> Option<&str> {
        self.scene_profiles
            .iter()
            .find(|r| r.scene == scene && !r.profile.is_empty())
            .map(|r| r.profile.as_str())
    }
}

impl Default for ObsLink {
    fn default() -> Self {
        Self {
            enabled: false,
            host: "127.0.0.1".into(),
            port: 4455,
            captions: false,
            scene_profiles: Vec::new(),
        }
    }
}

/// Seat `index`'s default sender name, counted from one.
pub fn partner_output_name(index: usize) -> String {
    format!("NanaType Partner {}", index + 1)
}

/// Seat `index`'s sender as it starts out: off, under its own name.
pub fn partner_output(index: usize) -> SpoutOutput {
    SpoutOutput {
        enabled: false,
        name: partner_output_name(index),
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
    pub display: SpoutOutput,
    /// One sender per partner seat, remembered by seat: whoever sits there
    /// goes out under that seat's name. Always [`PARTNER_SEATS`] long.
    pub partners: Vec<SpoutOutput>,
    pub history: SpoutOutput,
    #[serde(default = "default_danmaku_output")]
    pub danmaku: SpoutOutput,
    #[serde(default = "default_lyrics_output")]
    pub lyrics: SpoutOutput,
    pub obs: ObsLink,
}

impl Default for OutputSettings {
    fn default() -> Self {
        Self {
            display: SpoutOutput {
                enabled: false,
                name: "NanaType Display".into(),
                ..SpoutOutput::default()
            },
            partners: (0..PARTNER_SEATS).map(partner_output).collect(),
            history: SpoutOutput {
                enabled: false,
                name: "NanaType History".into(),
                ..SpoutOutput::default()
            },
            danmaku: default_danmaku_output(),
            lyrics: default_lyrics_output(),
            obs: ObsLink::default(),
        }
    }
}

impl OutputSettings {
    pub(crate) fn sanitize(&mut self) -> bool {
        let mut dirty = false;
        if self.partners.len() > PARTNER_SEATS {
            self.partners.truncate(PARTNER_SEATS);
            dirty = true;
        }
        while self.partners.len() < PARTNER_SEATS {
            self.partners.push(partner_output(self.partners.len()));
            dirty = true;
        }
        for out in [
            &mut self.display,
            &mut self.history,
            &mut self.danmaku,
            &mut self.lyrics,
        ]
        .into_iter()
        .chain(self.partners.iter_mut())
        {
            super::trim_take(&mut out.name, 255, &mut dirty);
            let obs_trimmed: String = out.obs_source.chars().take(255).collect();
            if out.obs_source != obs_trimmed {
                out.obs_source = obs_trimmed;
                dirty = true;
            }
            if let Some([w, h]) = out.size {
                let next = fit_output_size(f64::from(w.max(1)), f64::from(h.max(1)));
                set_if(&mut out.size, next, &mut dirty);
            }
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
        if self.obs.scene_profiles.len() > MAX_SCENE_PROFILES {
            self.obs.scene_profiles.truncate(MAX_SCENE_PROFILES);
            dirty = true;
        }
        for rule in &mut self.obs.scene_profiles {
            // Scene names keep their spaces: OBS matches them exactly.
            if rule.scene.chars().count() > 255 {
                rule.scene = rule.scene.chars().take(255).collect();
                dirty = true;
            }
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
mod tests {
    use crate::Settings;

    #[test]
    fn sanitize_normalizes_legacy_lyrics_template_ids() {
        let mut settings = Settings::default();
        settings.overlays.lyrics.template = Some("now_playing".into());
        assert!(settings.sanitize());
        assert_eq!(
            settings.overlays.lyrics.template.as_deref(),
            Some("nanatype.now_playing")
        );

        settings.overlays.lyrics.template = Some("lyrics".into());
        assert!(settings.sanitize());
        assert_eq!(
            settings.overlays.lyrics.template.as_deref(),
            Some("nanatype.lyrics")
        );

        assert!(!settings.sanitize());
    }
}
