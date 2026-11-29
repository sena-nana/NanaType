//! Declarative inspector schema for `skin.toml` (Artist & Developer modes).
//!
//! Maps skin manifest paths to semantic controls, grouped cards, field ranges,
//! box-array index ordering, optional table defaults, and live unit / anchor
//! conversions.

use nanatype_model::Rgba8;
use nanatype_theme::{
    Anchor, ColorRole, Len, MANIFEST, TomlTable, anchor_frac,
    editor::{self, PropertyValue as Value},
};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

/// Inspector presentation mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewMode {
    /// Grouped semantic cards and artist-friendly controls; hides raw shader/material plumbing.
    Artist,
    /// Exposes all fields including raw TOML fallback, shader/material IDs, and source-jump actions.
    Developer,
}

/// Identifies a `NineSlice` sub-table currently open in the 9-slice editor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NineSliceTarget {
    pub file: String,
    pub path: Vec<String>,
    pub label_key: String,
}

/// Plain thread-safe per-project preferences persisted across inspector remounts
/// until `shell-i18n` promotes reactive `Signal`s directly onto `ProjectUi`.
#[derive(Debug, Clone)]
pub struct SessionUiPrefs {
    pub view_mode: Option<ViewMode>,
    pub nine_slice_target: Option<NineSliceTarget>,
    pub anchor_keep_pos: bool,
    pub modal_mounted: bool,
}

impl Default for SessionUiPrefs {
    fn default() -> Self {
        Self {
            view_mode: None,
            nine_slice_target: None,
            anchor_keep_pos: true,
            modal_mounted: false,
        }
    }
}

static SESSION_PREFS: OnceLock<Mutex<HashMap<u64, SessionUiPrefs>>> = OnceLock::new();

pub fn session_prefs(proj_id: u64) -> SessionUiPrefs {
    let lock = SESSION_PREFS.get_or_init(|| Mutex::new(HashMap::new()));
    let mut map = lock.lock().unwrap_or_else(|e| e.into_inner());
    map.entry(proj_id).or_default().clone()
}

pub fn update_session_prefs(proj_id: u64, f: impl FnOnce(&mut SessionUiPrefs)) {
    let lock = SESSION_PREFS.get_or_init(|| Mutex::new(HashMap::new()));
    let mut map = lock.lock().unwrap_or_else(|e| e.into_inner());
    let entry = map.entry(proj_id).or_default();
    f(entry);
}

/// Default inspector mode for a project: Lua-capable packages default to
/// Developer mode, pure skin packages default to Artist mode.
pub fn effective_view_mode(proj_id: u64, has_lua_capability: bool) -> ViewMode {
    session_prefs(proj_id).view_mode.unwrap_or(if has_lua_capability {
        ViewMode::Developer
    } else {
        ViewMode::Artist
    })
}

/// Array element order for 4-number box arrays in `skin.toml`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoxOrder {
    /// `[left, top, right, bottom]` — `dialogue.padding`, `history.padding`, `history.panel.padding`.
    Ltrb,
    /// `[top, right, bottom, left]` — `margin`, `border_widths`, `inset`, `slice`.
    Trbl,
    /// `[top_left, top_right, bottom_right, bottom_left]` — `radii`, `bubble_radii`.
    Corners,
}

impl BoxOrder {
    pub const fn edge_keys(self) -> [&'static str; 4] {
        match self {
            Self::Ltrb => [
                "pkgedit-edge-left",
                "pkgedit-edge-top",
                "pkgedit-edge-right",
                "pkgedit-edge-bottom",
            ],
            Self::Trbl => [
                "pkgedit-edge-top",
                "pkgedit-edge-right",
                "pkgedit-edge-bottom",
                "pkgedit-edge-left",
            ],
            Self::Corners => [
                "pkgedit-corner-tl",
                "pkgedit-corner-tr",
                "pkgedit-corner-br",
                "pkgedit-corner-bl",
            ],
        }
    }

    pub const fn short_tags(self) -> [&'static str; 4] {
        match self {
            Self::Ltrb => ["L", "T", "R", "B"],
            Self::Trbl => ["T", "R", "B", "L"],
            Self::Corners => ["TL", "TR", "BR", "BL"],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssetKindFilter {
    Image,
    NineSlice,
    Font,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EnumItem {
    pub value: &'static str,
    pub label_key: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListKind {
    Shadows,
    GradientStops,
    Variants,
    ResponsiveRules,
    FontFamilies,
    FloatList,
    Polygon,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Copy)]
pub enum ControlKind {
    Toggle,
    Text {
        multiline: bool,
        placeholder_key: Option<&'static str>,
    },
    EnumSegmented(&'static [EnumItem]),
    EnumSelect(&'static [EnumItem]),
    AnchorGrid,
    ColorOrRole {
        allow_role: bool,
    },
    Number {
        min: f64,
        max: f64,
        step: f64,
        whole: bool,
        unit: &'static str,
    },
    Len {
        min: f64,
        max: f64,
        step: f64,
        axis: usize,
    },
    BoxFour {
        order: BoxOrder,
        min: f64,
        max: f64,
        step: f64,
        whole: bool,
        unit: &'static str,
    },
    Vec2 {
        min: f64,
        max: f64,
        step: f64,
        whole: bool,
        unit: &'static str,
        labels: [&'static str; 2],
        len_mode: bool,
    },
    AssetSlot {
        kind: AssetKindFilter,
    },
    OptionalSection {
        default_toml: &'static str,
        sub_path: &'static str,
    },
    RepeatableList(ListKind),
}

#[allow(dead_code)]
#[derive(Debug, Clone, Copy)]
pub struct FieldSchema {
    pub key: &'static str,
    pub label_key: &'static str,
    pub desc_key: Option<&'static str>,
    pub control: ControlKind,
    pub group: &'static str,
    pub developer_only: bool,
    pub bindable: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct GroupSchema {
    pub id: &'static str,
    pub title_key: &'static str,
    pub default_open: bool,
    pub advanced: bool,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Copy)]
pub struct SectionSchema {
    pub path_pattern: &'static str,
    pub title_key: &'static str,
    pub groups: &'static [GroupSchema],
    pub fields: &'static [FieldSchema],
}

impl SectionSchema {
    pub fn field(&self, key: &str) -> Option<&'static FieldSchema> {
        self.fields.iter().find(|f| f.key == key)
    }
}

/// Convert `current_offset` when switching `Anchor` from `from` to `to` so the
/// anchored element stays at the exact same pixel position inside `box_size`.
pub fn anchor_offset_preserve_position(
    from: Anchor,
    to: Anchor,
    current_offset: [f32; 2],
    box_size: [f32; 2],
    elem_size: [f32; 2],
) -> [f32; 2] {
    let f_old = anchor_frac(from);
    let f_new = anchor_frac(to);
    let round1 = |v: f32| (v * 10.0).round() / 10.0;
    [
        round1(current_offset[0] + (f_old[0] - f_new[0]) * (box_size[0] - elem_size[0])),
        round1(current_offset[1] + (f_old[1] - f_new[1]) * (box_size[1] - elem_size[1])),
    ]
}

pub fn parse_anchor(name: &str) -> Option<Anchor> {
    match name.trim() {
        "top_left" => Some(Anchor::TopLeft),
        "top" => Some(Anchor::Top),
        "top_right" => Some(Anchor::TopRight),
        "left" => Some(Anchor::Left),
        "center" => Some(Anchor::Center),
        "right" => Some(Anchor::Right),
        "bottom_left" => Some(Anchor::BottomLeft),
        "bottom" => Some(Anchor::Bottom),
        "bottom_right" => Some(Anchor::BottomRight),
        _ => None,
    }
}

pub const fn anchor_name(anchor: Anchor) -> &'static str {
    match anchor {
        Anchor::TopLeft => "top_left",
        Anchor::Top => "top",
        Anchor::TopRight => "top_right",
        Anchor::Left => "left",
        Anchor::Center => "center",
        Anchor::Right => "right",
        Anchor::BottomLeft => "bottom_left",
        Anchor::Bottom => "bottom",
        Anchor::BottomRight => "bottom_right",
    }
}

pub const ANCHOR_GRID: [Anchor; 9] = [
    Anchor::TopLeft,
    Anchor::Top,
    Anchor::TopRight,
    Anchor::Left,
    Anchor::Center,
    Anchor::Right,
    Anchor::BottomLeft,
    Anchor::Bottom,
    Anchor::BottomRight,
];

pub fn parse_len(value: &Value) -> Option<Len> {
    match value {
        Value::Integer(i) => Some(Len::Px(*i as f32)),
        Value::Float(f) => Some(Len::Px(*f as f32)),
        Value::String(s) => s
            .trim()
            .strip_suffix('%')
            .and_then(|n| n.trim().parse::<f32>().ok())
            .filter(|n| n.is_finite())
            .map(Len::Percent),
        _ => None,
    }
}

pub fn format_len_toml(len: Len) -> String {
    match len {
        Len::Px(v) => {
            let r = (v * 100.0).round() / 100.0;
            if (r - r.round()).abs() < 1e-4 {
                format!("{}", r.round() as i64)
            } else {
                format!("{r}")
            }
        }
        Len::Percent(p) => {
            let r = (p * 100.0).round() / 100.0;
            serde_json::to_string(&format!("{r}%")).unwrap_or_else(|_| "\"0%\"".into())
        }
    }
}

pub fn convert_len_unit(len: Len, to_percent: bool, reference_px: f32) -> Len {
    let ref_px = reference_px.max(1.0);
    match (len, to_percent) {
        (Len::Px(px), true) => Len::Percent(((px / ref_px) * 1000.0).round() / 10.0),
        (Len::Percent(pct), false) => Len::Px(((pct * ref_px / 100.0) * 10.0).round() / 10.0),
        _ => len,
    }
}

/// Resolve a `ColorRef` string (`"#rrggbbaa"` or role name) against `effective`.
pub fn resolve_color_ref(raw: &str, effective: &TomlTable) -> Option<Rgba8> {
    let trimmed = raw.trim();
    if let Some(role) = ColorRole::parse(trimmed) {
        return Some(resolve_color_role(role, effective));
    }
    trimmed.parse::<Rgba8>().ok()
}

pub fn resolve_color_role(role: ColorRole, effective: &TomlTable) -> Rgba8 {
    let path: &[&str] = match role {
        ColorRole::Box => &["dialogue", "box", "color"],
        ColorRole::Border => &["dialogue", "box", "border_color"],
        ColorRole::Accent => &["chrome", "accent"],
        ColorRole::Text => &["dialogue", "text", "color"],
        ColorRole::Name => &["dialogue", "nameplate", "color"],
        ColorRole::NameText => &["dialogue", "nameplate", "text_color"],
    };
    let path_vec: Vec<String> = path.iter().map(|s| (*s).to_owned()).collect();
    if let Some(s) = editor::value_at(effective, &path_vec).and_then(Value::as_str)
        && let Ok(c) = s.parse::<Rgba8>()
    {
        return c;
    }
    match role {
        ColorRole::Box | ColorRole::Name => Rgba8::rgba(255, 255, 255, 230),
        ColorRole::Border => Rgba8::rgb(180, 180, 190),
        ColorRole::Accent => Rgba8::rgb(124, 108, 240),
        ColorRole::Text | ColorRole::NameText => Rgba8::rgb(24, 24, 28),
    }
}

pub const COLOR_ROLES: [(ColorRole, &'static str, &'static str); 6] = [
    (ColorRole::Box, "box", "pkgedit-role-box"),
    (ColorRole::Border, "border", "pkgedit-role-border"),
    (ColorRole::Accent, "accent", "pkgedit-role-accent"),
    (ColorRole::Text, "text", "pkgedit-role-text"),
    (ColorRole::Name, "name", "pkgedit-role-name"),
    (ColorRole::NameText, "name_text", "pkgedit-role-name-text"),
];

pub const BUILTIN_FONTS: &[&str] = &[
    "Microsoft YaHei UI",
    "PingFang SC",
    "Noto Sans SC",
    "Yu Gothic UI",
    "Meiryo UI",
    "Hiragino Sans",
    "Noto Sans JP",
    "Segoe UI",
    "Inter",
    "JetBrains Mono",
];

// ---------------------------------------------------------------------------
// Enum tables
// ---------------------------------------------------------------------------

const APPEARANCE_OPTS: &[EnumItem] = &[
    EnumItem { value: "light", label_key: "pkgedit-enum-light" },
    EnumItem { value: "dark", label_key: "pkgedit-enum-dark" },
];

const OVERFLOW_OPTS: &[EnumItem] = &[
    EnumItem { value: "scroll", label_key: "pkgedit-enum-scroll" },
    EnumItem { value: "clip", label_key: "pkgedit-enum-clip" },
    EnumItem { value: "page", label_key: "pkgedit-enum-page" },
    EnumItem { value: "ticker", label_key: "pkgedit-enum-ticker" },
];

const BORDER_STYLE_OPTS: &[EnumItem] = &[
    EnumItem { value: "solid", label_key: "pkgedit-enum-solid" },
    EnumItem { value: "dashed", label_key: "pkgedit-enum-dashed" },
    EnumItem { value: "dotted", label_key: "pkgedit-enum-dotted" },
];

const CONTOUR_OPTS: &[EnumItem] = &[
    EnumItem { value: "rounded", label_key: "pkgedit-contour-rounded" },
    EnumItem { value: "orbit", label_key: "pkgedit-contour-orbit" },
    EnumItem { value: "hud", label_key: "pkgedit-contour-hud" },
    EnumItem { value: "parchment", label_key: "pkgedit-contour-parchment" },
    EnumItem { value: "cinema", label_key: "pkgedit-contour-cinema" },
    EnumItem { value: "rpg", label_key: "pkgedit-contour-rpg" },
    EnumItem { value: "slant", label_key: "pkgedit-contour-slant" },
    EnumItem { value: "cloud", label_key: "pkgedit-contour-cloud" },
    EnumItem { value: "chat", label_key: "pkgedit-contour-chat" },
    EnumItem { value: "comic", label_key: "pkgedit-contour-comic" },
    EnumItem { value: "terminal", label_key: "pkgedit-contour-terminal" },
    EnumItem { value: "pixel", label_key: "pkgedit-contour-pixel" },
    EnumItem { value: "sakura", label_key: "pkgedit-contour-sakura" },
    EnumItem { value: "ink", label_key: "pkgedit-contour-ink" },
    EnumItem { value: "ribbon", label_key: "pkgedit-contour-ribbon" },
    EnumItem { value: "seal", label_key: "pkgedit-contour-seal" },
];

const MOTIF_OPTS: &[EnumItem] = &[
    EnumItem { value: "rose", label_key: "pkgedit-motif-rose" },
    EnumItem { value: "moon", label_key: "pkgedit-motif-moon" },
    EnumItem { value: "leaf", label_key: "pkgedit-motif-leaf" },
    EnumItem { value: "jellyfish", label_key: "pkgedit-motif-jellyfish" },
    EnumItem { value: "lantern", label_key: "pkgedit-motif-lantern" },
    EnumItem { value: "citrus_slice", label_key: "pkgedit-motif-citrus-slice" },
    EnumItem { value: "orbit", label_key: "pkgedit-motif-orbit" },
    EnumItem { value: "sparkle", label_key: "pkgedit-motif-sparkle" },
    EnumItem { value: "blossom", label_key: "pkgedit-motif-blossom" },
    EnumItem { value: "petal", label_key: "pkgedit-motif-petal" },
    EnumItem { value: "flourish", label_key: "pkgedit-motif-flourish" },
    EnumItem { value: "rays", label_key: "pkgedit-motif-rays" },
    EnumItem { value: "halftone", label_key: "pkgedit-motif-halftone" },
    EnumItem { value: "fold", label_key: "pkgedit-motif-fold" },
    EnumItem { value: "circuit", label_key: "pkgedit-motif-circuit" },
    EnumItem { value: "paper", label_key: "pkgedit-motif-paper" },
];

const EDGE_OPTS: &[EnumItem] = &[
    EnumItem { value: "top", label_key: "pkgedit-edge-top" },
    EnumItem { value: "right", label_key: "pkgedit-edge-right" },
    EnumItem { value: "bottom", label_key: "pkgedit-edge-bottom" },
    EnumItem { value: "left", label_key: "pkgedit-edge-left" },
];

const TEXT_ALIGN_OPTS: &[EnumItem] = &[
    EnumItem { value: "start", label_key: "pkgedit-enum-start" },
    EnumItem { value: "center", label_key: "pkgedit-enum-center" },
    EnumItem { value: "end", label_key: "pkgedit-enum-end" },
];

const SIDE_OPTS: &[EnumItem] = &[
    EnumItem { value: "left", label_key: "pkgedit-edge-left" },
    EnumItem { value: "right", label_key: "pkgedit-edge-right" },
];

const CONTINUE_MOTION_OPTS: &[EnumItem] = &[
    EnumItem { value: "none", label_key: "pkgedit-enum-none" },
    EnumItem { value: "bob", label_key: "pkgedit-enum-bob" },
    EnumItem { value: "blink", label_key: "pkgedit-enum-blink" },
    EnumItem { value: "pulse", label_key: "pkgedit-enum-pulse" },
];

const ENTRANCE_KIND_OPTS: &[EnumItem] = &[
    EnumItem { value: "none", label_key: "pkgedit-enum-none" },
    EnumItem { value: "fade", label_key: "pkgedit-enum-fade" },
    EnumItem { value: "pop", label_key: "pkgedit-enum-pop" },
    EnumItem { value: "slide_up", label_key: "pkgedit-enum-slide-up" },
];

const TRANSITION_SCOPE_OPTS: &[EnumItem] = &[
    EnumItem { value: "glyph", label_key: "pkgedit-enum-glyph" },
    EnumItem { value: "text", label_key: "pkgedit-enum-text" },
];

const DECOR_LAYER_OPTS: &[EnumItem] = &[
    EnumItem { value: "below", label_key: "pkgedit-enum-below" },
    EnumItem { value: "above", label_key: "pkgedit-enum-above" },
];

const DECOR_WHEN_OPTS: &[EnumItem] = &[
    EnumItem { value: "always", label_key: "pkgedit-enum-always" },
    EnumItem { value: "speaker", label_key: "pkgedit-enum-speaker" },
    EnumItem { value: "display", label_key: "pkgedit-enum-display" },
];

const FONT_ROLE_OPTS: &[EnumItem] = &[
    EnumItem { value: "body", label_key: "pkgedit-enum-body" },
    EnumItem { value: "name", label_key: "pkgedit-enum-name" },
    EnumItem { value: "accent", label_key: "pkgedit-enum-accent" },
];

const DECOR_MOTION_KIND_OPTS: &[EnumItem] = &[
    EnumItem { value: "float", label_key: "pkgedit-enum-float" },
    EnumItem { value: "breathe", label_key: "pkgedit-enum-breathe" },
];

const GRADIENT_KIND_OPTS: &[EnumItem] = &[
    EnumItem { value: "linear", label_key: "pkgedit-enum-linear" },
    EnumItem { value: "radial", label_key: "pkgedit-enum-radial" },
];

const AVATAR_SHAPE_OPTS: &[EnumItem] = &[
    EnumItem { value: "circle", label_key: "pkgedit-enum-circle" },
    EnumItem { value: "square", label_key: "pkgedit-enum-square" },
    EnumItem { value: "none", label_key: "pkgedit-enum-none" },
];

const HISTORY_LAYOUT_OPTS: &[EnumItem] = &[
    EnumItem { value: "stack", label_key: "pkgedit-enum-stack" },
    EnumItem { value: "inline", label_key: "pkgedit-enum-inline" },
];

const HISTORY_ALIGN_OPTS: &[EnumItem] = &[
    EnumItem { value: "start", label_key: "pkgedit-enum-start" },
    EnumItem { value: "center", label_key: "pkgedit-enum-center" },
];

const HISTORY_ENTRANCE_OPTS: &[EnumItem] = &[
    EnumItem { value: "none", label_key: "pkgedit-enum-none" },
    EnumItem { value: "slide_up", label_key: "pkgedit-enum-slide-up" },
    EnumItem { value: "fade", label_key: "pkgedit-enum-fade" },
    EnumItem { value: "slide_left", label_key: "pkgedit-enum-slide-left" },
    EnumItem { value: "slide_right", label_key: "pkgedit-enum-slide-right" },
    EnumItem { value: "drop", label_key: "pkgedit-enum-drop" },
    EnumItem { value: "pop", label_key: "pkgedit-enum-pop" },
    EnumItem { value: "stamp", label_key: "pkgedit-enum-stamp" },
    EnumItem { value: "unfold", label_key: "pkgedit-enum-unfold" },
    EnumItem { value: "tilt", label_key: "pkgedit-enum-tilt" },
];

const HISTORY_EASE_OPTS: &[EnumItem] = &[
    EnumItem { value: "smooth", label_key: "pkgedit-enum-smooth" },
    EnumItem { value: "gentle", label_key: "pkgedit-enum-gentle" },
    EnumItem { value: "overshoot", label_key: "pkgedit-enum-overshoot" },
    EnumItem { value: "linear", label_key: "pkgedit-enum-linear" },
];

const EVENT_LAYOUT_OPTS: &[EnumItem] = &[
    EnumItem { value: "bubble", label_key: "pkgedit-enum-bubble" },
    EnumItem { value: "card", label_key: "pkgedit-enum-card" },
    EnumItem { value: "notice", label_key: "pkgedit-enum-notice" },
];

const EVENT_PRICE_COLOR_OPTS: &[EnumItem] = &[
    EnumItem { value: "none", label_key: "pkgedit-enum-none" },
    EnumItem { value: "fill", label_key: "pkgedit-enum-fill" },
    EnumItem { value: "border", label_key: "pkgedit-enum-border" },
    EnumItem { value: "badge", label_key: "pkgedit-enum-badge" },
];

// ---------------------------------------------------------------------------
// Helpers for concise field construction
// ---------------------------------------------------------------------------

const fn num(
    key: &'static str,
    label_key: &'static str,
    group: &'static str,
    min: f64,
    max: f64,
    step: f64,
    whole: bool,
    unit: &'static str,
) -> FieldSchema {
    FieldSchema {
        key,
        label_key,
        desc_key: None,
        control: ControlKind::Number { min, max, step, whole, unit },
        group,
        developer_only: false,
        bindable: true,
    }
}

const fn color(key: &'static str, label_key: &'static str, group: &'static str, allow_role: bool) -> FieldSchema {
    FieldSchema {
        key,
        label_key,
        desc_key: None,
        control: ControlKind::ColorOrRole { allow_role },
        group,
        developer_only: false,
        bindable: true,
    }
}

const fn toggle(key: &'static str, label_key: &'static str, group: &'static str) -> FieldSchema {
    FieldSchema {
        key,
        label_key,
        desc_key: None,
        control: ControlKind::Toggle,
        group,
        developer_only: false,
        bindable: true,
    }
}

const fn opt_section(
    key: &'static str,
    label_key: &'static str,
    group: &'static str,
    default_toml: &'static str,
    sub_path: &'static str,
) -> FieldSchema {
    FieldSchema {
        key,
        label_key,
        desc_key: None,
        control: ControlKind::OptionalSection { default_toml, sub_path },
        group,
        developer_only: false,
        bindable: false,
    }
}

const fn dev_text(key: &'static str, label_key: &'static str, group: &'static str) -> FieldSchema {
    FieldSchema {
        key,
        label_key,
        desc_key: None,
        control: ControlKind::Text { multiline: false, placeholder_key: None },
        group,
        developer_only: true,
        bindable: false,
    }
}

// ---------------------------------------------------------------------------
// Group templates
// ---------------------------------------------------------------------------

const GROUPS_COMMON: &[GroupSchema] = &[
    GroupSchema { id: "basic", title_key: "pkgedit-grp-basic", default_open: true, advanced: false },
    GroupSchema { id: "layout", title_key: "pkgedit-grp-layout", default_open: true, advanced: false },
    GroupSchema { id: "surface", title_key: "pkgedit-grp-surface", default_open: true, advanced: false },
    GroupSchema { id: "border", title_key: "pkgedit-grp-border", default_open: false, advanced: false },
    GroupSchema { id: "typography", title_key: "pkgedit-grp-typography", default_open: true, advanced: false },
    GroupSchema { id: "motion", title_key: "pkgedit-grp-motion", default_open: true, advanced: false },
    GroupSchema { id: "effects", title_key: "pkgedit-grp-effects", default_open: false, advanced: false },
    GroupSchema { id: "advanced", title_key: "pkgedit-grp-advanced", default_open: false, advanced: true },
];

// ---------------------------------------------------------------------------
// Optional table default TOML snippets (visible, non-empty defaults!)
// ---------------------------------------------------------------------------

const DEFAULT_NINE_SLICE_TOML: &str = "{image=\"\",slice=[16,16,16,16],fill=true,scale=1.0,repeat=false,layout_inset=true}";
const DEFAULT_GRADIENT_TOML: &str = "{kind=\"linear\",angle=180.0,stops=[[0.0,\"#ffffff22\"],[1.0,\"#00000022\"]]}";
const DEFAULT_SHADOW_TOML: &str = "{color=\"#00000066\",dx=0.0,dy=2.0,blur=8.0}";
const DEFAULT_STROKE_TOML: &str = "{color=\"#000000cc\",width=1.5}";
const DEFAULT_TAIL_TOML: &str = "{side=\"bottom\",at=0.2,width=32.0,length=22.0,lean=0.0,shadow=true}";
const DEFAULT_EXIT_TOML: &str = "{scope=\"text\",ms=320}";
const DEFAULT_TEXT_LIGHT_TOML: &str = "{color=\"#ffd593ff\",intensity=1.0,radius=12.0}";
const DEFAULT_SCRAMBLE_TOML: &str = "{alphabet=\"ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789\",interval_ms=25,entrance_ms=140,exit_hold_ms=80,exit_ms=400}";
const DEFAULT_DECOR_MOTION_TOML: &str = "{kind=\"float\",period_s=6.0,amplitude=4.0,phase=0.0}";
const DEFAULT_NAMEPLATE_TYPO_TOML: &str = "{initial_scale=1.25,speaker_color_on_initial=false,letter_spacing=0.0}";
const DEFAULT_RESPONSIVE_TOML: &str = "{landscape={},portrait={},rules=[]}";
const DEFAULT_LATIN_FONT_TOML: &str = "{families=[\"Inter\",\"Segoe UI\"],weight=500}";
const DEFAULT_HISTORY_NAME_PLATE_TOML: &str = "{color=\"name\",text_color=\"name_text\",radius=10.0,padding=[9.0,2.0],border_width=0.0}";
const DEFAULT_HISTORY_PANEL_TOML: &str = "{color=\"#00000018\",border_width=0.0,radius=12.0,padding=[12.0,12.0,12.0,12.0],margin=[0.0,0.0,0.0,0.0]}";
const DEFAULT_HISTORY_TITLE_TOML: &str = "{text=\"HISTORY\",color=\"#606266ff\",size=20.0,weight=600,background=\"#00000000\",height=40.0,padding=16.0}";
const DEFAULT_HISTORY_EVENT_TOML: &str = "{layout=\"bubble\",price_color=\"badge\"}";
const DEFAULT_HISTORY_BADGE_TOML: &str = "{color=\"accent\",text_color=\"#ffffffff\",radius=999.0,border_width=0.0}";
const DEFAULT_HISTORY_SEP_TOML: &str = "{color=\"border\",width=1.0,inset=0.0,fade=false}";
const DEFAULT_HISTORY_RECEDE_TOML: &str = "{step=0.12,floor=0.4}";

// ---------------------------------------------------------------------------
// Schema registry
// ---------------------------------------------------------------------------

static CHROME_FIELDS: &[FieldSchema] = &[
    FieldSchema {
        key: "appearance",
        label_key: "pkgedit-field-appearance",
        desc_key: None,
        control: ControlKind::EnumSegmented(APPEARANCE_OPTS),
        group: "basic",
        developer_only: false,
        bindable: false,
    },
    color("accent", "pkgedit-field-accent", "surface", false),
    color("surface", "pkgedit-field-surface", "surface", false),
    color("text", "pkgedit-field-text-color", "surface", false),
];

static FONT_ROLE_FIELDS: &[FieldSchema] = &[
    FieldSchema {
        key: "file",
        label_key: "pkgedit-field-font-file",
        desc_key: None,
        control: ControlKind::AssetSlot { kind: AssetKindFilter::Font },
        group: "typography",
        developer_only: false,
        bindable: false,
    },
    FieldSchema {
        key: "families",
        label_key: "pkgedit-field-font-families",
        desc_key: None,
        control: ControlKind::RepeatableList(ListKind::FontFamilies),
        group: "typography",
        developer_only: false,
        bindable: false,
    },
    num("weight", "pkgedit-field-font-weight", "typography", 100.0, 900.0, 100.0, true, ""),
];

static FONTS_ROOT_FIELDS: &[FieldSchema] = &[
    opt_section("latin", "pkgedit-opt-fonts-latin", "typography", DEFAULT_LATIN_FONT_TOML, "fonts.latin"),
];

static DIALOGUE_FIELDS: &[FieldSchema] = &[
    FieldSchema {
        key: "region",
        label_key: "pkgedit-field-region",
        desc_key: None,
        control: ControlKind::Vec2 {
            min: 120.0, max: 4096.0, step: 4.0, whole: true, unit: "px",
            labels: ["W", "H"], len_mode: false,
        },
        group: "layout",
        developer_only: false,
        bindable: true,
    },
    num("overscan", "pkgedit-field-overscan", "layout", 0.0, 200.0, 1.0, false, "px"),
    FieldSchema {
        key: "padding",
        label_key: "pkgedit-field-padding",
        desc_key: None,
        control: ControlKind::BoxFour {
            order: BoxOrder::Ltrb, min: 0.0, max: 256.0, step: 1.0, whole: false, unit: "px",
        },
        group: "layout",
        developer_only: false,
        bindable: true,
    },
    FieldSchema {
        key: "overflow",
        label_key: "pkgedit-field-overflow",
        desc_key: None,
        control: ControlKind::EnumSelect(OVERFLOW_OPTS),
        group: "basic",
        developer_only: false,
        bindable: true,
    },
    num("overflow_auto_ms", "pkgedit-field-overflow-auto-ms", "motion", 0.0, 60000.0, 100.0, true, "ms"),
    FieldSchema {
        key: "background",
        label_key: "pkgedit-field-background",
        desc_key: None,
        control: ControlKind::AssetSlot { kind: AssetKindFilter::Image },
        group: "surface",
        developer_only: false,
        bindable: false,
    },
    opt_section("tail", "pkgedit-opt-tail", "effects", DEFAULT_TAIL_TOML, "dialogue.tail"),
    opt_section("responsive", "pkgedit-opt-responsive", "advanced", DEFAULT_RESPONSIVE_TOML, "dialogue.responsive"),
];

static BOX_FIELDS: &[FieldSchema] = &[
    color("color", "pkgedit-field-fill-color", "surface", false),
    num("width_fraction", "pkgedit-field-width-fraction", "layout", 0.1, 1.0, 0.05, false, ""),
    FieldSchema {
        key: "margin",
        label_key: "pkgedit-field-margin",
        desc_key: None,
        control: ControlKind::BoxFour {
            order: BoxOrder::Trbl, min: -256.0, max: 256.0, step: 1.0, whole: false, unit: "px",
        },
        group: "layout",
        developer_only: false,
        bindable: true,
    },
    num("radius", "pkgedit-field-radius", "surface", 0.0, 200.0, 1.0, false, "px"),
    FieldSchema {
        key: "radii",
        label_key: "pkgedit-field-radii",
        desc_key: None,
        control: ControlKind::BoxFour {
            order: BoxOrder::Corners, min: 0.0, max: 200.0, step: 1.0, whole: false, unit: "px",
        },
        group: "surface",
        developer_only: false,
        bindable: true,
    },
    FieldSchema {
        key: "contour",
        label_key: "pkgedit-field-contour",
        desc_key: None,
        control: ControlKind::EnumSelect(CONTOUR_OPTS),
        group: "surface",
        developer_only: false,
        bindable: true,
    },
    opt_section("gradient", "pkgedit-opt-gradient", "surface", DEFAULT_GRADIENT_TOML, "gradient"),
    opt_section("frame", "pkgedit-opt-frame", "surface", DEFAULT_NINE_SLICE_TOML, "frame"),
    color("border_color", "pkgedit-field-border-color", "border", false),
    num("border_width", "pkgedit-field-border-width", "border", 0.0, 32.0, 0.5, false, "px"),
    FieldSchema {
        key: "border_widths",
        label_key: "pkgedit-field-border-widths",
        desc_key: None,
        control: ControlKind::BoxFour {
            order: BoxOrder::Trbl, min: 0.0, max: 32.0, step: 0.5, whole: false, unit: "px",
        },
        group: "border",
        developer_only: false,
        bindable: true,
    },
    FieldSchema {
        key: "border_style",
        label_key: "pkgedit-field-border-style",
        desc_key: None,
        control: ControlKind::EnumSegmented(BORDER_STYLE_OPTS),
        group: "border",
        developer_only: false,
        bindable: true,
    },
    color("inner_border_color", "pkgedit-field-inner-border-color", "border", false),
    num("inner_border_width", "pkgedit-field-inner-border-width", "border", 0.0, 24.0, 0.5, false, "px"),
    color("glow", "pkgedit-field-glow", "effects", false),
    num("glow_blur", "pkgedit-field-glow-blur", "effects", 0.0, 80.0, 1.0, false, "px"),
    opt_section("shadow", "pkgedit-opt-shadow", "effects", DEFAULT_SHADOW_TOML, "shadow"),
    FieldSchema {
        key: "shadows",
        label_key: "pkgedit-field-shadows",
        desc_key: None,
        control: ControlKind::RepeatableList(ListKind::Shadows),
        group: "effects",
        developer_only: false,
        bindable: false,
    },
    dev_text("material", "pkgedit-field-material", "advanced"),
    dev_text("border_material", "pkgedit-field-border-material", "advanced"),
];

static TAIL_FIELDS: &[FieldSchema] = &[
    FieldSchema {
        key: "side",
        label_key: "pkgedit-field-side",
        desc_key: None,
        control: ControlKind::EnumSegmented(EDGE_OPTS),
        group: "layout",
        developer_only: false,
        bindable: true,
    },
    num("at", "pkgedit-field-tail-at", "layout", 0.0, 1.0, 0.02, false, ""),
    num("width", "pkgedit-field-width", "layout", 4.0, 120.0, 1.0, false, "px"),
    num("length", "pkgedit-field-tail-length", "layout", 4.0, 120.0, 1.0, false, "px"),
    num("lean", "pkgedit-field-tail-lean", "layout", -80.0, 80.0, 1.0, false, "px"),
    color("color", "pkgedit-field-fill-color", "surface", true),
    toggle("shadow", "pkgedit-field-tail-shadow", "effects"),
];

static TEXT_FIELDS: &[FieldSchema] = &[
    color("color", "pkgedit-field-text-color", "typography", false),
    num("size", "pkgedit-field-font-size", "typography", 8.0, 120.0, 1.0, false, "px"),
    num("line_height", "pkgedit-field-line-height", "typography", 0.8, 3.0, 0.05, false, "×"),
    num("letter_spacing", "pkgedit-field-letter-spacing", "typography", -4.0, 24.0, 0.25, false, "px"),
    FieldSchema {
        key: "align",
        label_key: "pkgedit-field-align",
        desc_key: None,
        control: ControlKind::EnumSegmented(TEXT_ALIGN_OPTS),
        group: "typography",
        developer_only: false,
        bindable: true,
    },
    FieldSchema {
        key: "font_family",
        label_key: "pkgedit-field-font-family",
        desc_key: None,
        control: ControlKind::Text { multiline: false, placeholder_key: None },
        group: "typography",
        developer_only: false,
        bindable: false,
    },
    opt_section("stroke", "pkgedit-opt-stroke", "effects", DEFAULT_STROKE_TOML, "stroke"),
    opt_section("shadow", "pkgedit-opt-shadow", "effects", DEFAULT_SHADOW_TOML, "shadow"),
    dev_text("material", "pkgedit-field-material", "advanced"),
];

static NAMEPLATE_FIELDS: &[FieldSchema] = &[
    toggle("visible", "pkgedit-field-visible", "basic"),
    color("color", "pkgedit-field-fill-color", "surface", false),
    color("text_color", "pkgedit-field-text-color", "typography", false),
    num("size", "pkgedit-field-font-size", "typography", 8.0, 72.0, 1.0, false, "px"),
    FieldSchema {
        key: "anchor",
        label_key: "pkgedit-field-anchor",
        desc_key: None,
        control: ControlKind::AnchorGrid,
        group: "layout",
        developer_only: false,
        bindable: true,
    },
    FieldSchema {
        key: "offset",
        label_key: "pkgedit-field-offset",
        desc_key: None,
        control: ControlKind::Vec2 {
            min: -400.0, max: 400.0, step: 1.0, whole: false, unit: "px",
            labels: ["X", "Y"], len_mode: false,
        },
        group: "layout",
        developer_only: false,
        bindable: true,
    },
    FieldSchema {
        key: "padding",
        label_key: "pkgedit-field-padding-xy",
        desc_key: None,
        control: ControlKind::Vec2 {
            min: 0.0, max: 120.0, step: 1.0, whole: false, unit: "px",
            labels: ["X", "Y"], len_mode: false,
        },
        group: "layout",
        developer_only: false,
        bindable: true,
    },
    num("rotate", "pkgedit-field-rotate", "layout", -180.0, 180.0, 1.0, false, "°"),
    num("radius", "pkgedit-field-radius", "surface", 0.0, 100.0, 1.0, false, "px"),
    FieldSchema {
        key: "radii",
        label_key: "pkgedit-field-radii",
        desc_key: None,
        control: ControlKind::BoxFour {
            order: BoxOrder::Corners, min: 0.0, max: 100.0, step: 1.0, whole: false, unit: "px",
        },
        group: "surface",
        developer_only: false,
        bindable: true,
    },
    FieldSchema {
        key: "contour",
        label_key: "pkgedit-field-contour",
        desc_key: None,
        control: ControlKind::EnumSelect(CONTOUR_OPTS),
        group: "surface",
        developer_only: false,
        bindable: true,
    },
    opt_section("gradient", "pkgedit-opt-gradient", "surface", DEFAULT_GRADIENT_TOML, "gradient"),
    opt_section("frame", "pkgedit-opt-frame", "surface", DEFAULT_NINE_SLICE_TOML, "frame"),
    color("border_color", "pkgedit-field-border-color", "border", true),
    num("border_width", "pkgedit-field-border-width", "border", 0.0, 24.0, 0.5, false, "px"),
    FieldSchema {
        key: "border_widths",
        label_key: "pkgedit-field-border-widths",
        desc_key: None,
        control: ControlKind::BoxFour {
            order: BoxOrder::Trbl, min: 0.0, max: 24.0, step: 0.5, whole: false, unit: "px",
        },
        group: "border",
        developer_only: false,
        bindable: true,
    },
    FieldSchema {
        key: "border_style",
        label_key: "pkgedit-field-border-style",
        desc_key: None,
        control: ControlKind::EnumSegmented(BORDER_STYLE_OPTS),
        group: "border",
        developer_only: false,
        bindable: true,
    },
    opt_section("stroke", "pkgedit-opt-stroke", "effects", DEFAULT_STROKE_TOML, "stroke"),
    opt_section("text_shadow", "pkgedit-opt-text-shadow", "effects", DEFAULT_SHADOW_TOML, "text_shadow"),
    FieldSchema {
        key: "shadows",
        label_key: "pkgedit-field-shadows",
        desc_key: None,
        control: ControlKind::RepeatableList(ListKind::Shadows),
        group: "effects",
        developer_only: false,
        bindable: false,
    },
    opt_section("typography", "pkgedit-opt-typography", "typography", DEFAULT_NAMEPLATE_TYPO_TOML, "typography"),
    dev_text("material", "pkgedit-field-material", "advanced"),
    dev_text("border_material", "pkgedit-field-border-material", "advanced"),
];

static NAMEPLATE_TYPO_FIELDS: &[FieldSchema] = &[
    num("initial_scale", "pkgedit-field-initial-scale", "typography", 0.5, 4.0, 0.05, false, "×"),
    color("initial_color", "pkgedit-field-initial-color", "typography", true),
    toggle("speaker_color_on_initial", "pkgedit-field-speaker-initial", "typography"),
    num("initial_weight", "pkgedit-field-font-weight", "typography", 100.0, 900.0, 100.0, true, ""),
    FieldSchema {
        key: "glyph_scales",
        label_key: "pkgedit-field-glyph-scales",
        desc_key: None,
        control: ControlKind::RepeatableList(ListKind::FloatList),
        group: "typography",
        developer_only: false,
        bindable: false,
    },
    num("letter_spacing", "pkgedit-field-letter-spacing", "typography", -4.0, 24.0, 0.25, false, "px"),
];

static PORTRAIT_FIELDS: &[FieldSchema] = &[
    toggle("visible", "pkgedit-field-visible", "basic"),
    FieldSchema {
        key: "side",
        label_key: "pkgedit-field-side",
        desc_key: None,
        control: ControlKind::EnumSegmented(SIDE_OPTS),
        group: "layout",
        developer_only: false,
        bindable: true,
    },
    FieldSchema {
        key: "size",
        label_key: "pkgedit-field-size",
        desc_key: None,
        control: ControlKind::Vec2 {
            min: 16.0, max: 1024.0, step: 2.0, whole: false, unit: "px",
            labels: ["W", "H"], len_mode: false,
        },
        group: "layout",
        developer_only: false,
        bindable: true,
    },
    FieldSchema {
        key: "offset",
        label_key: "pkgedit-field-offset",
        desc_key: None,
        control: ControlKind::Vec2 {
            min: -400.0, max: 400.0, step: 1.0, whole: false, unit: "px",
            labels: ["X", "Y"], len_mode: false,
        },
        group: "layout",
        developer_only: false,
        bindable: true,
    },
    num("radius", "pkgedit-field-radius", "surface", 0.0, 200.0, 1.0, false, "px"),
    FieldSchema {
        key: "image",
        label_key: "pkgedit-field-image",
        desc_key: None,
        control: ControlKind::AssetSlot { kind: AssetKindFilter::Image },
        group: "surface",
        developer_only: false,
        bindable: false,
    },
    FieldSchema {
        key: "variants",
        label_key: "pkgedit-field-variants",
        desc_key: None,
        control: ControlKind::RepeatableList(ListKind::Variants),
        group: "surface",
        developer_only: false,
        bindable: false,
    },
];

static CONTINUE_FIELDS: &[FieldSchema] = &[
    FieldSchema {
        key: "glyph",
        label_key: "pkgedit-field-glyph",
        desc_key: None,
        control: ControlKind::Text { multiline: false, placeholder_key: None },
        group: "basic",
        developer_only: false,
        bindable: true,
    },
    color("color", "pkgedit-field-fill-color", "surface", false),
    num("size", "pkgedit-field-size", "typography", 6.0, 96.0, 1.0, false, "px"),
    FieldSchema {
        key: "anchor",
        label_key: "pkgedit-field-anchor",
        desc_key: None,
        control: ControlKind::AnchorGrid,
        group: "layout",
        developer_only: false,
        bindable: true,
    },
    FieldSchema {
        key: "offset",
        label_key: "pkgedit-field-offset",
        desc_key: None,
        control: ControlKind::Vec2 {
            min: -200.0, max: 200.0, step: 1.0, whole: false, unit: "px",
            labels: ["X", "Y"], len_mode: false,
        },
        group: "layout",
        developer_only: false,
        bindable: true,
    },
    FieldSchema {
        key: "motion",
        label_key: "pkgedit-field-motion",
        desc_key: None,
        control: ControlKind::EnumSegmented(CONTINUE_MOTION_OPTS),
        group: "motion",
        developer_only: false,
        bindable: true,
    },
    num("bob_px", "pkgedit-field-bob-px", "motion", 0.0, 40.0, 0.5, false, "px"),
    num("period_s", "pkgedit-field-period-s", "motion", 0.1, 10.0, 0.05, false, "s"),
    FieldSchema {
        key: "image",
        label_key: "pkgedit-field-image",
        desc_key: None,
        control: ControlKind::AssetSlot { kind: AssetKindFilter::Image },
        group: "surface",
        developer_only: false,
        bindable: false,
    },
    FieldSchema {
        key: "image_size",
        label_key: "pkgedit-field-image-size",
        desc_key: None,
        control: ControlKind::Vec2 {
            min: 4.0, max: 256.0, step: 1.0, whole: false, unit: "px",
            labels: ["W", "H"], len_mode: false,
        },
        group: "surface",
        developer_only: false,
        bindable: true,
    },
    num("frames", "pkgedit-field-frames", "motion", 1.0, 64.0, 1.0, true, ""),
    num("fps", "pkgedit-field-fps", "motion", 1.0, 120.0, 1.0, false, "fps"),
];

static REVEAL_FIELDS: &[FieldSchema] = &[
    num("base_ms", "pkgedit-field-base-ms", "motion", 5.0, 500.0, 5.0, true, "ms"),
    num("cjk_factor", "pkgedit-field-cjk-factor", "motion", 0.5, 5.0, 0.1, false, "×"),
    num("space_ms", "pkgedit-field-space-ms", "motion", 0.0, 500.0, 5.0, true, "ms"),
    opt_section("exit", "pkgedit-opt-exit", "effects", DEFAULT_EXIT_TOML, "dialogue.reveal.exit"),
    opt_section("light", "pkgedit-opt-light", "effects", DEFAULT_TEXT_LIGHT_TOML, "dialogue.reveal.light"),
    opt_section("scramble", "pkgedit-opt-scramble", "effects", DEFAULT_SCRAMBLE_TOML, "dialogue.reveal.scramble"),
];

static REVEAL_PUNCT_FIELDS: &[FieldSchema] = &[
    num("comma_ms", "pkgedit-field-comma-ms", "motion", 0.0, 2000.0, 10.0, true, "ms"),
    num("stop_ms", "pkgedit-field-stop-ms", "motion", 0.0, 2000.0, 10.0, true, "ms"),
    num("ellipsis_ms", "pkgedit-field-ellipsis-ms", "motion", 0.0, 2000.0, 10.0, true, "ms"),
];

static REVEAL_ENTRANCE_FIELDS: &[FieldSchema] = &[
    FieldSchema {
        key: "kind",
        label_key: "pkgedit-field-entrance",
        desc_key: None,
        control: ControlKind::EnumSegmented(ENTRANCE_KIND_OPTS),
        group: "motion",
        developer_only: false,
        bindable: true,
    },
    FieldSchema {
        key: "scope",
        label_key: "pkgedit-field-scope",
        desc_key: None,
        control: ControlKind::EnumSegmented(TRANSITION_SCOPE_OPTS),
        group: "motion",
        developer_only: false,
        bindable: true,
    },
    num("ms", "pkgedit-field-duration-ms", "motion", 0.0, 2000.0, 10.0, true, "ms"),
    dev_text("material", "pkgedit-field-material", "advanced"),
];

static REVEAL_EXIT_FIELDS: &[FieldSchema] = &[
    FieldSchema {
        key: "scope",
        label_key: "pkgedit-field-scope",
        desc_key: None,
        control: ControlKind::EnumSegmented(TRANSITION_SCOPE_OPTS),
        group: "motion",
        developer_only: false,
        bindable: true,
    },
    num("ms", "pkgedit-field-duration-ms", "motion", 0.0, 2000.0, 10.0, true, "ms"),
    dev_text("material", "pkgedit-field-material", "advanced"),
];

static TEXT_LIGHT_FIELDS: &[FieldSchema] = &[
    color("color", "pkgedit-field-fill-color", "effects", false),
    num("intensity", "pkgedit-field-intensity", "effects", 0.0, 5.0, 0.05, false, ""),
    num("radius", "pkgedit-field-radius", "effects", 0.0, 80.0, 1.0, false, "px"),
];

static SCRAMBLE_FIELDS: &[FieldSchema] = &[
    FieldSchema {
        key: "alphabet",
        label_key: "pkgedit-field-alphabet",
        desc_key: None,
        control: ControlKind::Text { multiline: false, placeholder_key: None },
        group: "motion",
        developer_only: false,
        bindable: false,
    },
    num("interval_ms", "pkgedit-field-interval-ms", "motion", 10.0, 500.0, 5.0, true, "ms"),
    num("entrance_ms", "pkgedit-field-entrance-ms", "motion", 0.0, 2000.0, 10.0, true, "ms"),
    num("exit_hold_ms", "pkgedit-field-exit-hold-ms", "motion", 0.0, 2000.0, 10.0, true, "ms"),
    num("exit_ms", "pkgedit-field-exit-ms", "motion", 0.0, 2000.0, 10.0, true, "ms"),
];

static DECOR_ITEM_FIELDS: &[FieldSchema] = &[
    FieldSchema {
        key: "layer",
        label_key: "pkgedit-field-layer",
        desc_key: None,
        control: ControlKind::EnumSegmented(DECOR_LAYER_OPTS),
        group: "basic",
        developer_only: false,
        bindable: true,
    },
    FieldSchema {
        key: "when",
        label_key: "pkgedit-field-when",
        desc_key: None,
        control: ControlKind::EnumSegmented(DECOR_WHEN_OPTS),
        group: "basic",
        developer_only: false,
        bindable: true,
    },
    FieldSchema {
        key: "anchor",
        label_key: "pkgedit-field-anchor",
        desc_key: None,
        control: ControlKind::AnchorGrid,
        group: "layout",
        developer_only: false,
        bindable: true,
    },
    FieldSchema {
        key: "offset",
        label_key: "pkgedit-field-offset",
        desc_key: None,
        control: ControlKind::Vec2 {
            min: -800.0, max: 800.0, step: 1.0, whole: false, unit: "px",
            labels: ["X", "Y"], len_mode: false,
        },
        group: "layout",
        developer_only: false,
        bindable: true,
    },
    FieldSchema {
        key: "size",
        label_key: "pkgedit-field-size",
        desc_key: None,
        control: ControlKind::Vec2 {
            min: 0.0, max: 2048.0, step: 1.0, whole: false, unit: "px",
            labels: ["W", "H"], len_mode: true,
        },
        group: "layout",
        developer_only: false,
        bindable: true,
    },
    FieldSchema {
        key: "inset",
        label_key: "pkgedit-field-inset",
        desc_key: None,
        control: ControlKind::BoxFour {
            order: BoxOrder::Trbl, min: -256.0, max: 256.0, step: 1.0, whole: false, unit: "px",
        },
        group: "layout",
        developer_only: false,
        bindable: true,
    },
    num("rotate", "pkgedit-field-rotate", "layout", -180.0, 180.0, 1.0, false, "°"),
    num("opacity", "pkgedit-field-opacity", "surface", 0.0, 1.0, 0.05, false, ""),
    FieldSchema {
        key: "image",
        label_key: "pkgedit-field-image",
        desc_key: None,
        control: ControlKind::AssetSlot { kind: AssetKindFilter::Image },
        group: "surface",
        developer_only: false,
        bindable: false,
    },
    FieldSchema {
        key: "motif",
        label_key: "pkgedit-field-motif",
        desc_key: None,
        control: ControlKind::EnumSelect(MOTIF_OPTS),
        group: "surface",
        developer_only: false,
        bindable: true,
    },
    FieldSchema {
        key: "contour",
        label_key: "pkgedit-field-contour",
        desc_key: None,
        control: ControlKind::EnumSelect(CONTOUR_OPTS),
        group: "surface",
        developer_only: false,
        bindable: true,
    },
    color("color", "pkgedit-field-fill-color", "surface", true),
    num("radius", "pkgedit-field-radius", "surface", 0.0, 200.0, 1.0, false, "px"),
    FieldSchema {
        key: "radii",
        label_key: "pkgedit-field-radii",
        desc_key: None,
        control: ControlKind::BoxFour {
            order: BoxOrder::Corners, min: 0.0, max: 200.0, step: 1.0, whole: false, unit: "px",
        },
        group: "surface",
        developer_only: false,
        bindable: true,
    },
    opt_section("gradient", "pkgedit-opt-gradient", "surface", DEFAULT_GRADIENT_TOML, "gradient"),
    color("border_color", "pkgedit-field-border-color", "border", true),
    num("border_width", "pkgedit-field-border-width", "border", 0.0, 32.0, 0.5, false, "px"),
    FieldSchema {
        key: "border_widths",
        label_key: "pkgedit-field-border-widths",
        desc_key: None,
        control: ControlKind::BoxFour {
            order: BoxOrder::Trbl, min: 0.0, max: 32.0, step: 0.5, whole: false, unit: "px",
        },
        group: "border",
        developer_only: false,
        bindable: true,
    },
    FieldSchema {
        key: "border_style",
        label_key: "pkgedit-field-border-style",
        desc_key: None,
        control: ControlKind::EnumSegmented(BORDER_STYLE_OPTS),
        group: "border",
        developer_only: false,
        bindable: true,
    },
    FieldSchema {
        key: "shadows",
        label_key: "pkgedit-field-shadows",
        desc_key: None,
        control: ControlKind::RepeatableList(ListKind::Shadows),
        group: "effects",
        developer_only: false,
        bindable: false,
    },
    FieldSchema {
        key: "text",
        label_key: "pkgedit-field-glyph",
        desc_key: None,
        control: ControlKind::Text { multiline: false, placeholder_key: None },
        group: "typography",
        developer_only: false,
        bindable: true,
    },
    color("text_color", "pkgedit-field-text-color", "typography", true),
    num("text_size", "pkgedit-field-font-size", "typography", 6.0, 96.0, 1.0, false, "px"),
    FieldSchema {
        key: "font",
        label_key: "pkgedit-field-font-role",
        desc_key: None,
        control: ControlKind::EnumSegmented(FONT_ROLE_OPTS),
        group: "typography",
        developer_only: false,
        bindable: true,
    },
    opt_section("motion", "pkgedit-opt-decor-motion", "motion", DEFAULT_DECOR_MOTION_TOML, "motion"),
    num("aspect_ratio", "pkgedit-field-aspect-ratio", "advanced", 0.05, 20.0, 0.05, false, ""),
    FieldSchema {
        key: "max_fraction",
        label_key: "pkgedit-field-max-fraction",
        desc_key: None,
        control: ControlKind::Vec2 {
            min: 0.0, max: 1.0, step: 0.05, whole: false, unit: "",
            labels: ["W", "H"], len_mode: false,
        },
        group: "advanced",
        developer_only: false,
        bindable: false,
    },
    FieldSchema {
        key: "min_window",
        label_key: "pkgedit-field-min-window",
        desc_key: None,
        control: ControlKind::Vec2 {
            min: 0.0, max: 4096.0, step: 10.0, whole: true, unit: "px",
            labels: ["W", "H"], len_mode: false,
        },
        group: "advanced",
        developer_only: false,
        bindable: false,
    },
    FieldSchema {
        key: "polygon",
        label_key: "pkgedit-field-polygon",
        desc_key: None,
        control: ControlKind::RepeatableList(ListKind::Polygon),
        group: "advanced",
        developer_only: true,
        bindable: false,
    },
    dev_text("shader", "pkgedit-field-shader", "advanced"),
    dev_text("material", "pkgedit-field-material", "advanced"),
    dev_text("border_material", "pkgedit-field-border-material", "advanced"),
];

static DECOR_MOTION_FIELDS: &[FieldSchema] = &[
    FieldSchema {
        key: "kind",
        label_key: "pkgedit-field-motion",
        desc_key: None,
        control: ControlKind::EnumSegmented(DECOR_MOTION_KIND_OPTS),
        group: "motion",
        developer_only: false,
        bindable: true,
    },
    num("period_s", "pkgedit-field-period-s", "motion", 0.2, 60.0, 0.2, false, "s"),
    num("amplitude", "pkgedit-field-amplitude", "motion", 0.0, 80.0, 0.5, false, ""),
    num("phase", "pkgedit-field-phase", "motion", 0.0, 1.0, 0.05, false, ""),
];

static REPLY_FIELDS: &[FieldSchema] = &[
    toggle("visible", "pkgedit-field-visible", "basic"),
    num("size", "pkgedit-field-font-size", "typography", 8.0, 48.0, 1.0, false, "px"),
    color("color", "pkgedit-field-text-color", "surface", true),
    num("opacity", "pkgedit-field-opacity", "surface", 0.0, 1.0, 0.05, false, ""),
];

static SWEEP_FIELDS: &[FieldSchema] = &[
    toggle("enabled", "pkgedit-field-enabled", "basic"),
    color("color", "pkgedit-field-fill-color", "surface", false),
    num("intensity", "pkgedit-field-intensity", "effects", 0.0, 1.0, 0.02, false, ""),
    num("period_s", "pkgedit-field-period-s", "motion", 0.5, 30.0, 0.25, false, "s"),
];

static RESPONSIVE_ROOT_FIELDS: &[FieldSchema] = &[
    FieldSchema {
        key: "rules",
        label_key: "pkgedit-field-responsive-rules",
        desc_key: None,
        control: ControlKind::RepeatableList(ListKind::ResponsiveRules),
        group: "layout",
        developer_only: false,
        bindable: false,
    },
];

static RESPONSIVE_LAYOUT_FIELDS: &[FieldSchema] = &[
    FieldSchema {
        key: "padding",
        label_key: "pkgedit-field-padding",
        desc_key: None,
        control: ControlKind::BoxFour {
            order: BoxOrder::Ltrb, min: 0.0, max: 256.0, step: 1.0, whole: false, unit: "px",
        },
        group: "layout",
        developer_only: false,
        bindable: true,
    },
];

static NINE_SLICE_FIELDS: &[FieldSchema] = &[
    FieldSchema {
        key: "image",
        label_key: "pkgedit-field-image",
        desc_key: None,
        control: ControlKind::AssetSlot { kind: AssetKindFilter::NineSlice },
        group: "surface",
        developer_only: false,
        bindable: false,
    },
    FieldSchema {
        key: "slice",
        label_key: "pkgedit-field-slice",
        desc_key: None,
        control: ControlKind::BoxFour {
            order: BoxOrder::Trbl, min: 0.0, max: 2048.0, step: 1.0, whole: true, unit: "px",
        },
        group: "layout",
        developer_only: false,
        bindable: false,
    },
    num("scale", "pkgedit-field-scale", "layout", 0.1, 8.0, 0.1, false, "×"),
    toggle("fill", "pkgedit-field-slice-fill", "surface"),
    toggle("repeat", "pkgedit-field-slice-repeat", "surface"),
    toggle("layout_inset", "pkgedit-field-layout-inset", "layout"),
];

static GRADIENT_FIELDS: &[FieldSchema] = &[
    FieldSchema {
        key: "kind",
        label_key: "pkgedit-field-gradient-kind",
        desc_key: None,
        control: ControlKind::EnumSegmented(GRADIENT_KIND_OPTS),
        group: "surface",
        developer_only: false,
        bindable: true,
    },
    num("angle", "pkgedit-field-angle", "surface", 0.0, 360.0, 5.0, false, "°"),
    FieldSchema {
        key: "center",
        label_key: "pkgedit-field-center",
        desc_key: None,
        control: ControlKind::Vec2 {
            min: 0.0, max: 100.0, step: 1.0, whole: false, unit: "%",
            labels: ["X", "Y"], len_mode: false,
        },
        group: "surface",
        developer_only: false,
        bindable: false,
    },
    toggle("circle", "pkgedit-field-circle", "surface"),
    FieldSchema {
        key: "stops",
        label_key: "pkgedit-field-gradient-stops",
        desc_key: None,
        control: ControlKind::RepeatableList(ListKind::GradientStops),
        group: "surface",
        developer_only: false,
        bindable: false,
    },
];

static SHADOW_SINGLE_FIELDS: &[FieldSchema] = &[
    color("color", "pkgedit-field-fill-color", "effects", false),
    num("dx", "pkgedit-field-dx", "effects", -64.0, 64.0, 0.5, false, "px"),
    num("dy", "pkgedit-field-dy", "effects", -64.0, 64.0, 0.5, false, "px"),
    num("blur", "pkgedit-field-blur", "effects", 0.0, 80.0, 0.5, false, "px"),
];

static STROKE_FIELDS: &[FieldSchema] = &[
    color("color", "pkgedit-field-fill-color", "effects", false),
    num("width", "pkgedit-field-width", "effects", 0.0, 16.0, 0.5, false, "px"),
];

static HISTORY_FIELDS: &[FieldSchema] = &[
    FieldSchema {
        key: "layout",
        label_key: "pkgedit-field-history-layout",
        desc_key: None,
        control: ControlKind::EnumSegmented(HISTORY_LAYOUT_OPTS),
        group: "basic",
        developer_only: false,
        bindable: true,
    },
    FieldSchema {
        key: "align",
        label_key: "pkgedit-field-align",
        desc_key: None,
        control: ControlKind::EnumSegmented(HISTORY_ALIGN_OPTS),
        group: "basic",
        developer_only: false,
        bindable: true,
    },
    toggle("group_speakers", "pkgedit-field-group-speakers", "basic"),
    toggle("hide_latest", "pkgedit-field-hide-latest", "basic"),
    num("width", "pkgedit-field-width", "layout", 160.0, 2048.0, 8.0, true, "px"),
    num("height", "pkgedit-field-height", "layout", 160.0, 2048.0, 8.0, true, "px"),
    FieldSchema {
        key: "padding",
        label_key: "pkgedit-field-padding",
        desc_key: None,
        control: ControlKind::BoxFour {
            order: BoxOrder::Ltrb, min: 0.0, max: 128.0, step: 1.0, whole: false, unit: "px",
        },
        group: "layout",
        developer_only: false,
        bindable: true,
    },
    FieldSchema {
        key: "margin",
        label_key: "pkgedit-field-margin",
        desc_key: None,
        control: ControlKind::BoxFour {
            order: BoxOrder::Trbl, min: 0.0, max: 128.0, step: 1.0, whole: false, unit: "px",
        },
        group: "layout",
        developer_only: false,
        bindable: true,
    },
    num("gap", "pkgedit-field-gap", "layout", 0.0, 64.0, 1.0, false, "px"),
    num("row_padding", "pkgedit-field-row-padding", "layout", 0.0, 64.0, 1.0, false, "px"),
    num("column_inset", "pkgedit-field-column-inset", "layout", 0.0, 128.0, 1.0, false, "px"),
    color("bubble_color", "pkgedit-field-bubble-color", "surface", false),
    color("bubble_border", "pkgedit-field-border-color", "border", false),
    num("bubble_border_width", "pkgedit-field-border-width", "border", 0.0, 16.0, 0.5, false, "px"),
    num("bubble_radius", "pkgedit-field-radius", "surface", 0.0, 64.0, 1.0, false, "px"),
    FieldSchema {
        key: "bubble_radii",
        label_key: "pkgedit-field-radii",
        desc_key: None,
        control: ControlKind::BoxFour {
            order: BoxOrder::Corners, min: 0.0, max: 64.0, step: 1.0, whole: false, unit: "px",
        },
        group: "surface",
        developer_only: false,
        bindable: true,
    },
    FieldSchema {
        key: "bubble_padding",
        label_key: "pkgedit-field-padding-xy",
        desc_key: None,
        control: ControlKind::Vec2 {
            min: 0.0, max: 64.0, step: 1.0, whole: false, unit: "px",
            labels: ["X", "Y"], len_mode: false,
        },
        group: "layout",
        developer_only: false,
        bindable: true,
    },
    FieldSchema {
        key: "bubble_contour",
        label_key: "pkgedit-field-contour",
        desc_key: None,
        control: ControlKind::EnumSelect(CONTOUR_OPTS),
        group: "surface",
        developer_only: false,
        bindable: true,
    },
    opt_section("bubble_gradient", "pkgedit-opt-gradient", "surface", DEFAULT_GRADIENT_TOML, "history.bubble_gradient"),
    opt_section("bubble_frame", "pkgedit-opt-frame", "surface", DEFAULT_NINE_SLICE_TOML, "history.bubble_frame"),
    FieldSchema {
        key: "bubble_shadows",
        label_key: "pkgedit-field-shadows",
        desc_key: None,
        control: ControlKind::RepeatableList(ListKind::Shadows),
        group: "effects",
        developer_only: false,
        bindable: false,
    },
    dev_text("bubble_material", "pkgedit-field-material", "advanced"),
    color("name_color", "pkgedit-field-name-color", "typography", false),
    num("name_size", "pkgedit-field-font-size", "typography", 8.0, 48.0, 1.0, false, "px"),
    num("name_weight", "pkgedit-field-font-weight", "typography", 100.0, 900.0, 100.0, true, ""),
    num("name_width", "pkgedit-field-name-width", "typography", 24.0, 320.0, 2.0, false, "px"),
    FieldSchema {
        key: "name_format",
        label_key: "pkgedit-field-name-format",
        desc_key: None,
        control: ControlKind::Text { multiline: false, placeholder_key: None },
        group: "typography",
        developer_only: false,
        bindable: false,
    },
    opt_section("name_stroke", "pkgedit-opt-stroke", "effects", DEFAULT_STROKE_TOML, "history.name_stroke"),
    color("time_color", "pkgedit-field-time-color", "typography", false),
    num("time_size", "pkgedit-field-time-size", "typography", 8.0, 36.0, 1.0, false, "px"),
    toggle("time_seconds", "pkgedit-field-time-seconds", "typography"),
    FieldSchema {
        key: "entrance",
        label_key: "pkgedit-field-entrance",
        desc_key: None,
        control: ControlKind::EnumSelect(HISTORY_ENTRANCE_OPTS),
        group: "motion",
        developer_only: false,
        bindable: true,
    },
    num("entrance_ms", "pkgedit-field-duration-ms", "motion", 0.0, 2000.0, 10.0, true, "ms"),
    FieldSchema {
        key: "entrance_ease",
        label_key: "pkgedit-field-ease",
        desc_key: None,
        control: ControlKind::EnumSegmented(HISTORY_EASE_OPTS),
        group: "motion",
        developer_only: false,
        bindable: true,
    },
    opt_section("name_plate", "pkgedit-opt-name-plate", "surface", DEFAULT_HISTORY_NAME_PLATE_TOML, "history.name_plate"),
    opt_section("panel", "pkgedit-opt-panel", "surface", DEFAULT_HISTORY_PANEL_TOML, "history.panel"),
    opt_section("title", "pkgedit-opt-title", "typography", DEFAULT_HISTORY_TITLE_TOML, "history.title"),
    opt_section("event", "pkgedit-opt-event", "effects", DEFAULT_HISTORY_EVENT_TOML, "history.event"),
    opt_section("separator", "pkgedit-opt-separator", "effects", DEFAULT_HISTORY_SEP_TOML, "history.separator"),
    opt_section("recede", "pkgedit-opt-recede", "effects", DEFAULT_HISTORY_RECEDE_TOML, "history.recede"),
];

static HISTORY_AVATAR_FIELDS: &[FieldSchema] = &[
    FieldSchema {
        key: "shape",
        label_key: "pkgedit-field-avatar-shape",
        desc_key: None,
        control: ControlKind::EnumSegmented(AVATAR_SHAPE_OPTS),
        group: "basic",
        developer_only: false,
        bindable: true,
    },
    num("size", "pkgedit-field-size", "layout", 12.0, 128.0, 1.0, false, "px"),
    num("radius", "pkgedit-field-radius", "surface", 0.0, 64.0, 1.0, false, "px"),
    color("color", "pkgedit-field-fill-color", "surface", true),
    color("ring_color", "pkgedit-field-ring-color", "border", true),
    num("ring_width", "pkgedit-field-ring-width", "border", 0.0, 16.0, 0.5, false, "px"),
];

static HISTORY_NAME_PLATE_FIELDS: &[FieldSchema] = &[
    color("color", "pkgedit-field-fill-color", "surface", true),
    color("text_color", "pkgedit-field-text-color", "typography", true),
    num("radius", "pkgedit-field-radius", "surface", 0.0, 64.0, 1.0, false, "px"),
    FieldSchema {
        key: "radii",
        label_key: "pkgedit-field-radii",
        desc_key: None,
        control: ControlKind::BoxFour {
            order: BoxOrder::Corners, min: 0.0, max: 64.0, step: 1.0, whole: false, unit: "px",
        },
        group: "surface",
        developer_only: false,
        bindable: true,
    },
    FieldSchema {
        key: "padding",
        label_key: "pkgedit-field-padding-xy",
        desc_key: None,
        control: ControlKind::Vec2 {
            min: 0.0, max: 64.0, step: 1.0, whole: false, unit: "px",
            labels: ["X", "Y"], len_mode: false,
        },
        group: "layout",
        developer_only: false,
        bindable: true,
    },
    FieldSchema {
        key: "contour",
        label_key: "pkgedit-field-contour",
        desc_key: None,
        control: ControlKind::EnumSelect(CONTOUR_OPTS),
        group: "surface",
        developer_only: false,
        bindable: true,
    },
    opt_section("gradient", "pkgedit-opt-gradient", "surface", DEFAULT_GRADIENT_TOML, "gradient"),
    color("border_color", "pkgedit-field-border-color", "border", true),
    num("border_width", "pkgedit-field-border-width", "border", 0.0, 16.0, 0.5, false, "px"),
    FieldSchema {
        key: "border_widths",
        label_key: "pkgedit-field-border-widths",
        desc_key: None,
        control: ControlKind::BoxFour {
            order: BoxOrder::Trbl, min: 0.0, max: 16.0, step: 0.5, whole: false, unit: "px",
        },
        group: "border",
        developer_only: false,
        bindable: true,
    },
    FieldSchema {
        key: "border_style",
        label_key: "pkgedit-field-border-style",
        desc_key: None,
        control: ControlKind::EnumSegmented(BORDER_STYLE_OPTS),
        group: "border",
        developer_only: false,
        bindable: true,
    },
    FieldSchema {
        key: "shadows",
        label_key: "pkgedit-field-shadows",
        desc_key: None,
        control: ControlKind::RepeatableList(ListKind::Shadows),
        group: "effects",
        developer_only: false,
        bindable: false,
    },
    dev_text("material", "pkgedit-field-material", "advanced"),
    dev_text("border_material", "pkgedit-field-border-material", "advanced"),
];

static HISTORY_PANEL_FIELDS: &[FieldSchema] = &[
    color("color", "pkgedit-field-fill-color", "surface", false),
    num("radius", "pkgedit-field-radius", "surface", 0.0, 64.0, 1.0, false, "px"),
    FieldSchema {
        key: "radii",
        label_key: "pkgedit-field-radii",
        desc_key: None,
        control: ControlKind::BoxFour {
            order: BoxOrder::Corners, min: 0.0, max: 64.0, step: 1.0, whole: false, unit: "px",
        },
        group: "surface",
        developer_only: false,
        bindable: true,
    },
    FieldSchema {
        key: "padding",
        label_key: "pkgedit-field-padding",
        desc_key: None,
        control: ControlKind::BoxFour {
            order: BoxOrder::Ltrb, min: 0.0, max: 128.0, step: 1.0, whole: false, unit: "px",
        },
        group: "layout",
        developer_only: false,
        bindable: true,
    },
    FieldSchema {
        key: "margin",
        label_key: "pkgedit-field-margin",
        desc_key: None,
        control: ControlKind::BoxFour {
            order: BoxOrder::Trbl, min: 0.0, max: 128.0, step: 1.0, whole: false, unit: "px",
        },
        group: "layout",
        developer_only: false,
        bindable: true,
    },
    FieldSchema {
        key: "contour",
        label_key: "pkgedit-field-contour",
        desc_key: None,
        control: ControlKind::EnumSelect(CONTOUR_OPTS),
        group: "surface",
        developer_only: false,
        bindable: true,
    },
    opt_section("gradient", "pkgedit-opt-gradient", "surface", DEFAULT_GRADIENT_TOML, "gradient"),
    color("border_color", "pkgedit-field-border-color", "border", true),
    num("border_width", "pkgedit-field-border-width", "border", 0.0, 16.0, 0.5, false, "px"),
    FieldSchema {
        key: "border_widths",
        label_key: "pkgedit-field-border-widths",
        desc_key: None,
        control: ControlKind::BoxFour {
            order: BoxOrder::Trbl, min: 0.0, max: 16.0, step: 0.5, whole: false, unit: "px",
        },
        group: "border",
        developer_only: false,
        bindable: true,
    },
    FieldSchema {
        key: "border_style",
        label_key: "pkgedit-field-border-style",
        desc_key: None,
        control: ControlKind::EnumSegmented(BORDER_STYLE_OPTS),
        group: "border",
        developer_only: false,
        bindable: true,
    },
    FieldSchema {
        key: "shadows",
        label_key: "pkgedit-field-shadows",
        desc_key: None,
        control: ControlKind::RepeatableList(ListKind::Shadows),
        group: "effects",
        developer_only: false,
        bindable: false,
    },
    dev_text("material", "pkgedit-field-material", "advanced"),
    dev_text("border_material", "pkgedit-field-border-material", "advanced"),
];

static HISTORY_TITLE_FIELDS: &[FieldSchema] = &[
    FieldSchema {
        key: "text",
        label_key: "pkgedit-field-title-text",
        desc_key: None,
        control: ControlKind::Text { multiline: false, placeholder_key: None },
        group: "basic",
        developer_only: false,
        bindable: true,
    },
    color("color", "pkgedit-field-text-color", "typography", false),
    num("size", "pkgedit-field-font-size", "typography", 8.0, 64.0, 1.0, false, "px"),
    num("weight", "pkgedit-field-font-weight", "typography", 100.0, 900.0, 100.0, true, ""),
    color("background", "pkgedit-field-background", "surface", false),
    num("height", "pkgedit-field-height", "layout", 16.0, 128.0, 2.0, false, "px"),
    num("padding", "pkgedit-field-padding", "layout", 0.0, 64.0, 1.0, false, "px"),
];

static HISTORY_CHAT_FIELDS: &[FieldSchema] = &[
    num("text_scale", "pkgedit-field-text-scale", "typography", 0.4, 2.0, 0.02, false, "×"),
    num("bubble_opacity", "pkgedit-field-opacity", "surface", 0.0, 1.0, 0.05, false, ""),
];

static HISTORY_EVENT_FIELDS: &[FieldSchema] = &[
    FieldSchema {
        key: "layout",
        label_key: "pkgedit-field-event-layout",
        desc_key: None,
        control: ControlKind::EnumSegmented(EVENT_LAYOUT_OPTS),
        group: "basic",
        developer_only: false,
        bindable: true,
    },
    FieldSchema {
        key: "price_color",
        label_key: "pkgedit-field-price-color",
        desc_key: None,
        control: ControlKind::EnumSegmented(EVENT_PRICE_COLOR_OPTS),
        group: "surface",
        developer_only: false,
        bindable: true,
    },
    color("color", "pkgedit-field-fill-color", "surface", true),
    color("text_color", "pkgedit-field-text-color", "typography", true),
    color("name_color", "pkgedit-field-name-color", "typography", true),
    num("text_scale", "pkgedit-field-text-scale", "typography", 0.4, 2.0, 0.02, false, "×"),
    num("opacity", "pkgedit-field-opacity", "surface", 0.0, 1.0, 0.05, false, ""),
    num("radius", "pkgedit-field-radius", "surface", 0.0, 64.0, 1.0, false, "px"),
    FieldSchema {
        key: "radii",
        label_key: "pkgedit-field-radii",
        desc_key: None,
        control: ControlKind::BoxFour {
            order: BoxOrder::Corners, min: 0.0, max: 64.0, step: 1.0, whole: false, unit: "px",
        },
        group: "surface",
        developer_only: false,
        bindable: true,
    },
    FieldSchema {
        key: "padding",
        label_key: "pkgedit-field-padding-xy",
        desc_key: None,
        control: ControlKind::Vec2 {
            min: 0.0, max: 64.0, step: 1.0, whole: false, unit: "px",
            labels: ["X", "Y"], len_mode: false,
        },
        group: "layout",
        developer_only: false,
        bindable: true,
    },
    FieldSchema {
        key: "icon",
        label_key: "pkgedit-field-glyph",
        desc_key: None,
        control: ControlKind::Text { multiline: false, placeholder_key: None },
        group: "basic",
        developer_only: false,
        bindable: true,
    },
    color("icon_color", "pkgedit-field-icon-color", "surface", true),
    FieldSchema {
        key: "contour",
        label_key: "pkgedit-field-contour",
        desc_key: None,
        control: ControlKind::EnumSelect(CONTOUR_OPTS),
        group: "surface",
        developer_only: false,
        bindable: true,
    },
    opt_section("gradient", "pkgedit-opt-gradient", "surface", DEFAULT_GRADIENT_TOML, "gradient"),
    opt_section("badge", "pkgedit-opt-badge", "effects", DEFAULT_HISTORY_BADGE_TOML, "badge"),
    color("border_color", "pkgedit-field-border-color", "border", true),
    num("border_width", "pkgedit-field-border-width", "border", 0.0, 16.0, 0.5, false, "px"),
    FieldSchema {
        key: "border_widths",
        label_key: "pkgedit-field-border-widths",
        desc_key: None,
        control: ControlKind::BoxFour {
            order: BoxOrder::Trbl, min: 0.0, max: 16.0, step: 0.5, whole: false, unit: "px",
        },
        group: "border",
        developer_only: false,
        bindable: true,
    },
    FieldSchema {
        key: "border_style",
        label_key: "pkgedit-field-border-style",
        desc_key: None,
        control: ControlKind::EnumSegmented(BORDER_STYLE_OPTS),
        group: "border",
        developer_only: false,
        bindable: true,
    },
    FieldSchema {
        key: "shadows",
        label_key: "pkgedit-field-shadows",
        desc_key: None,
        control: ControlKind::RepeatableList(ListKind::Shadows),
        group: "effects",
        developer_only: false,
        bindable: false,
    },
    dev_text("material", "pkgedit-field-material", "advanced"),
    dev_text("border_material", "pkgedit-field-border-material", "advanced"),
];

static HISTORY_EVENT_BADGE_FIELDS: &[FieldSchema] = &[
    color("color", "pkgedit-field-fill-color", "surface", true),
    color("text_color", "pkgedit-field-text-color", "typography", true),
    num("radius", "pkgedit-field-radius", "surface", 0.0, 999.0, 1.0, false, "px"),
    color("border_color", "pkgedit-field-border-color", "border", true),
    num("border_width", "pkgedit-field-border-width", "border", 0.0, 16.0, 0.5, false, "px"),
];

static HISTORY_SEP_FIELDS: &[FieldSchema] = &[
    color("color", "pkgedit-field-fill-color", "surface", true),
    num("width", "pkgedit-field-width", "layout", 0.5, 16.0, 0.5, false, "px"),
    num("inset", "pkgedit-field-inset", "layout", 0.0, 128.0, 1.0, false, "px"),
    toggle("fade", "pkgedit-field-fade", "effects"),
];

static HISTORY_RECEDE_FIELDS: &[FieldSchema] = &[
    num("step", "pkgedit-field-recede-step", "effects", 0.0, 0.5, 0.02, false, ""),
    num("floor", "pkgedit-field-recede-floor", "effects", 0.0, 1.0, 0.05, false, ""),
];

static MENTION_FIELDS: &[FieldSchema] = &[
    color("fill", "pkgedit-field-fill-color", "surface", true),
    color("text_color", "pkgedit-field-text-color", "typography", true),
    num("scale", "pkgedit-field-scale", "typography", 0.4, 2.0, 0.02, false, "×"),
    toggle("avatar", "pkgedit-field-show-avatar", "basic"),
];

static EFFECTS_FIELDS: &[FieldSchema] = &[
    num("shake_px", "pkgedit-field-shake-px", "effects", 0.0, 32.0, 0.2, false, "px"),
    num("shake_hz", "pkgedit-field-shake-hz", "effects", 1.0, 60.0, 1.0, false, "Hz"),
    num("wave_px", "pkgedit-field-wave-px", "effects", 0.0, 32.0, 0.5, false, "px"),
    num("wave_period_s", "pkgedit-field-wave-period", "effects", 0.1, 10.0, 0.1, false, "s"),
    num("jump_px", "pkgedit-field-jump-px", "effects", 0.0, 48.0, 0.5, false, "px"),
    num("jump_period_s", "pkgedit-field-jump-period", "effects", 0.1, 10.0, 0.1, false, "s"),
    num("pulse_amount", "pkgedit-field-pulse-amount", "effects", 0.0, 1.0, 0.02, false, ""),
    num("pulse_period_s", "pkgedit-field-pulse-period", "effects", 0.1, 10.0, 0.1, false, "s"),
    num("flicker_amount", "pkgedit-field-flicker-amount", "effects", 0.0, 1.0, 0.05, false, ""),
    num("flicker_hz", "pkgedit-field-flicker-hz", "effects", 1.0, 60.0, 1.0, false, "Hz"),
    num("rainbow_period_s", "pkgedit-field-rainbow-period", "effects", 0.2, 20.0, 0.2, false, "s"),
    num("screen_shake_px", "pkgedit-field-screen-shake-px", "effects", 0.0, 48.0, 0.5, false, "px"),
    num("contrast_guard", "pkgedit-field-contrast-guard", "effects", 0.0, 21.0, 0.5, false, ""),
];

static SECTIONS: &[SectionSchema] = &[
    SectionSchema { path_pattern: "chrome", title_key: "pkgedit-layer-chrome", groups: GROUPS_COMMON, fields: CHROME_FIELDS },
    SectionSchema { path_pattern: "fonts", title_key: "pkgedit-layer-fonts", groups: GROUPS_COMMON, fields: FONTS_ROOT_FIELDS },
    SectionSchema { path_pattern: "fonts.role", title_key: "pkgedit-layer-fonts", groups: GROUPS_COMMON, fields: FONT_ROLE_FIELDS },
    SectionSchema { path_pattern: "dialogue", title_key: "pkgedit-layer-dialogue", groups: GROUPS_COMMON, fields: DIALOGUE_FIELDS },
    SectionSchema { path_pattern: "dialogue.box", title_key: "pkgedit-sec-box", groups: GROUPS_COMMON, fields: BOX_FIELDS },
    SectionSchema { path_pattern: "dialogue.tail", title_key: "pkgedit-opt-tail", groups: GROUPS_COMMON, fields: TAIL_FIELDS },
    SectionSchema { path_pattern: "dialogue.text", title_key: "pkgedit-layer-text", groups: GROUPS_COMMON, fields: TEXT_FIELDS },
    SectionSchema { path_pattern: "dialogue.nameplate", title_key: "pkgedit-layer-nameplate", groups: GROUPS_COMMON, fields: NAMEPLATE_FIELDS },
    SectionSchema { path_pattern: "dialogue.nameplate.typography", title_key: "pkgedit-opt-typography", groups: GROUPS_COMMON, fields: NAMEPLATE_TYPO_FIELDS },
    SectionSchema { path_pattern: "dialogue.portrait", title_key: "pkgedit-layer-portrait", groups: GROUPS_COMMON, fields: PORTRAIT_FIELDS },
    SectionSchema { path_pattern: "dialogue.continue", title_key: "pkgedit-layer-continue", groups: GROUPS_COMMON, fields: CONTINUE_FIELDS },
    SectionSchema { path_pattern: "dialogue.reveal", title_key: "pkgedit-sec-reveal", groups: GROUPS_COMMON, fields: REVEAL_FIELDS },
    SectionSchema { path_pattern: "dialogue.reveal.punct", title_key: "pkgedit-sec-punct", groups: GROUPS_COMMON, fields: REVEAL_PUNCT_FIELDS },
    SectionSchema { path_pattern: "dialogue.reveal.entrance", title_key: "pkgedit-sec-entrance", groups: GROUPS_COMMON, fields: REVEAL_ENTRANCE_FIELDS },
    SectionSchema { path_pattern: "dialogue.reveal.exit", title_key: "pkgedit-opt-exit", groups: GROUPS_COMMON, fields: REVEAL_EXIT_FIELDS },
    SectionSchema { path_pattern: "dialogue.reveal.light", title_key: "pkgedit-opt-light", groups: GROUPS_COMMON, fields: TEXT_LIGHT_FIELDS },
    SectionSchema { path_pattern: "dialogue.reveal.scramble", title_key: "pkgedit-opt-scramble", groups: GROUPS_COMMON, fields: SCRAMBLE_FIELDS },
    SectionSchema { path_pattern: "dialogue.decor.*", title_key: "pkgedit-layer-decor", groups: GROUPS_COMMON, fields: DECOR_ITEM_FIELDS },
    SectionSchema { path_pattern: "dialogue.decor.*.motion", title_key: "pkgedit-opt-decor-motion", groups: GROUPS_COMMON, fields: DECOR_MOTION_FIELDS },
    SectionSchema { path_pattern: "dialogue.reply", title_key: "pkgedit-sec-reply", groups: GROUPS_COMMON, fields: REPLY_FIELDS },
    SectionSchema { path_pattern: "dialogue.sweep", title_key: "pkgedit-sec-sweep", groups: GROUPS_COMMON, fields: SWEEP_FIELDS },
    SectionSchema { path_pattern: "dialogue.responsive", title_key: "pkgedit-layer-responsive", groups: GROUPS_COMMON, fields: RESPONSIVE_ROOT_FIELDS },
    SectionSchema { path_pattern: "dialogue.responsive.layout", title_key: "pkgedit-layer-responsive", groups: GROUPS_COMMON, fields: RESPONSIVE_LAYOUT_FIELDS },
    SectionSchema { path_pattern: "nine_slice", title_key: "pkgedit-layer-frame", groups: GROUPS_COMMON, fields: NINE_SLICE_FIELDS },
    SectionSchema { path_pattern: "gradient", title_key: "pkgedit-opt-gradient", groups: GROUPS_COMMON, fields: GRADIENT_FIELDS },
    SectionSchema { path_pattern: "shadow", title_key: "pkgedit-opt-shadow", groups: GROUPS_COMMON, fields: SHADOW_SINGLE_FIELDS },
    SectionSchema { path_pattern: "stroke", title_key: "pkgedit-opt-stroke", groups: GROUPS_COMMON, fields: STROKE_FIELDS },
    SectionSchema { path_pattern: "history", title_key: "pkgedit-layer-history", groups: GROUPS_COMMON, fields: HISTORY_FIELDS },
    SectionSchema { path_pattern: "history.avatar", title_key: "pkgedit-sec-avatar", groups: GROUPS_COMMON, fields: HISTORY_AVATAR_FIELDS },
    SectionSchema { path_pattern: "history.text", title_key: "pkgedit-layer-text", groups: GROUPS_COMMON, fields: TEXT_FIELDS },
    SectionSchema { path_pattern: "history.name_plate", title_key: "pkgedit-opt-name-plate", groups: GROUPS_COMMON, fields: HISTORY_NAME_PLATE_FIELDS },
    SectionSchema { path_pattern: "history.panel", title_key: "pkgedit-opt-panel", groups: GROUPS_COMMON, fields: HISTORY_PANEL_FIELDS },
    SectionSchema { path_pattern: "history.title", title_key: "pkgedit-opt-title", groups: GROUPS_COMMON, fields: HISTORY_TITLE_FIELDS },
    SectionSchema { path_pattern: "history.chat", title_key: "pkgedit-sec-chat", groups: GROUPS_COMMON, fields: HISTORY_CHAT_FIELDS },
    SectionSchema { path_pattern: "history.event", title_key: "pkgedit-opt-event", groups: GROUPS_COMMON, fields: HISTORY_EVENT_FIELDS },
    SectionSchema { path_pattern: "history.event.badge", title_key: "pkgedit-opt-badge", groups: GROUPS_COMMON, fields: HISTORY_EVENT_BADGE_FIELDS },
    SectionSchema { path_pattern: "history.separator", title_key: "pkgedit-opt-separator", groups: GROUPS_COMMON, fields: HISTORY_SEP_FIELDS },
    SectionSchema { path_pattern: "history.recede", title_key: "pkgedit-opt-recede", groups: GROUPS_COMMON, fields: HISTORY_RECEDE_FIELDS },
    SectionSchema { path_pattern: "history.reply", title_key: "pkgedit-sec-reply", groups: GROUPS_COMMON, fields: REPLY_FIELDS },
    SectionSchema { path_pattern: "mention", title_key: "pkgedit-layer-mention", groups: GROUPS_COMMON, fields: MENTION_FIELDS },
    SectionSchema { path_pattern: "effects", title_key: "pkgedit-layer-effects", groups: GROUPS_COMMON, fields: EFFECTS_FIELDS },
];

fn find_section(pattern: &str) -> Option<&'static SectionSchema> {
    SECTIONS.iter().find(|s| s.path_pattern == pattern)
}

/// Normalize a `skin.toml` path (stripping responsive prefixes and array indices)
/// to its canonical `SectionSchema` pattern.
pub fn normalize_section_path<'a>(path: &'a [String]) -> Option<&'static str> {
    let mut parts: Vec<&str> = path.iter().map(String::as_str).collect();
    // Map `dialogue.responsive.{landscape,portrait,single_line,...}` or
    // `dialogue.responsive.rules.<n>.layout...` onto the equivalent `dialogue...` section.
    if parts.len() >= 3 && parts[0] == "dialogue" && parts[1] == "responsive" {
        if matches!(parts[2], "landscape" | "portrait" | "single_line") {
            let mut mapped = vec!["dialogue"];
            mapped.extend_from_slice(&parts[3..]);
            if mapped.len() == 1 {
                return Some("dialogue.responsive.layout");
            }
            parts = mapped;
        } else if parts.len() >= 5 && parts[2] == "rules" && parts[4] == "layout" {
            let mut mapped = vec!["dialogue"];
            mapped.extend_from_slice(&parts[5..]);
            if mapped.len() == 1 {
                return Some("dialogue.responsive.layout");
            }
            parts = mapped;
        }
    }
    match parts.as_slice() {
        ["chrome"] => Some("chrome"),
        ["fonts"] => Some("fonts"),
        ["fonts", "body" | "name" | "accent" | "latin"] => Some("fonts.role"),
        ["dialogue"] => Some("dialogue"),
        ["dialogue", "box"] => Some("dialogue.box"),
        ["dialogue", "tail"] => Some("dialogue.tail"),
        ["dialogue", "text"] => Some("dialogue.text"),
        ["dialogue", "nameplate"] => Some("dialogue.nameplate"),
        ["dialogue", "nameplate", "typography"] => Some("dialogue.nameplate.typography"),
        ["dialogue", "portrait"] => Some("dialogue.portrait"),
        ["dialogue", "continue"] => Some("dialogue.continue"),
        ["dialogue", "reveal"] => Some("dialogue.reveal"),
        ["dialogue", "reveal", "punct"] => Some("dialogue.reveal.punct"),
        ["dialogue", "reveal", "entrance"] => Some("dialogue.reveal.entrance"),
        ["dialogue", "reveal", "exit"] => Some("dialogue.reveal.exit"),
        ["dialogue", "reveal", "light"] => Some("dialogue.reveal.light"),
        ["dialogue", "reveal", "scramble"] => Some("dialogue.reveal.scramble"),
        ["dialogue" | "history", "decor", _] => Some("dialogue.decor.*"),
        ["dialogue" | "history", "decor", _, "motion"] => Some("dialogue.decor.*.motion"),
        ["dialogue", "reply"] => Some("dialogue.reply"),
        ["dialogue", "sweep"] => Some("dialogue.sweep"),
        ["dialogue", "responsive"] => Some("dialogue.responsive"),
        ["history"] => Some("history"),
        ["history", "avatar"] => Some("history.avatar"),
        ["history", "text"] => Some("history.text"),
        ["history", "name_plate"] => Some("history.name_plate"),
        ["history", "panel"] => Some("history.panel"),
        ["history", "title"] => Some("history.title"),
        ["history", "chat"] => Some("history.chat"),
        ["history", "event"]
        | ["history", "event", "gift" | "super_chat" | "member"] => Some("history.event"),
        ["history", "event", "badge"]
        | ["history", "event", "gift" | "super_chat" | "member", "badge"] => {
            Some("history.event.badge")
        }
        ["history", "separator"] => Some("history.separator"),
        ["history", "recede"] => Some("history.recede"),
        ["history", "reply"] => Some("history.reply"),
        ["mention"] => Some("mention"),
        ["effects"] => Some("effects"),
        _ => match parts.last().copied() {
            Some("frame" | "bubble_frame") => Some("nine_slice"),
            Some("gradient" | "bubble_gradient") => Some("gradient"),
            Some("shadow" | "text_shadow") => Some("shadow"),
            Some("stroke" | "name_stroke") => Some("stroke"),
            _ => None,
        },
    }
}

pub fn section_for(file: &str, path: &[String]) -> Option<&'static SectionSchema> {
    if file != MANIFEST {
        return None;
    }
    normalize_section_path(path).and_then(find_section)
}

/// All new i18n keys introduced by `schema.rs`, `properties.rs`, and `nine_slice.rs`
/// with English default strings for reference/audit.
pub const NEW_I18N_KEYS: &[(&str, &str)] = &[
    // View mode & chrome
    ("pkgedit-mode-artist", "Artist"),
    ("pkgedit-mode-developer", "Developer"),
    ("pkgedit-inherited-parent", "Inherited from parent"),
    ("pkgedit-restore-default", "Restore inherited"),
    ("pkgedit-raw-fields", "Raw fields"),
    ("pkgedit-unknown-fields", "Other fields"),
    ("pkgedit-opt-enable", "Enable"),
    ("pkgedit-opt-remove", "Remove"),
    ("pkgedit-opt-edit", "Edit"),
    ("pkgedit-keep-pos", "Keep visual position"),
    ("pkgedit-link-edges", "Lock all edges"),
    ("pkgedit-unit-px", "px"),
    ("pkgedit-unit-pct", "%"),
    ("pkgedit-add-item", "Add"),
    ("pkgedit-remove-item", "Remove"),
    ("pkgedit-edit-nine-slice", "Edit 9-slice"),
    ("pkgedit-import-asset", "Import"),
    ("pkgedit-create-param", "Create parameter"),
    ("pkgedit-create-param-id", "Parameter ID"),
    ("pkgedit-unbind-now", "Unbind to literal"),
    ("pkgedit-param-bound-chip", "Bound"),
    ("pkgedit-builtin-fonts", "System fonts"),
    ("pkgedit-package-assets", "Package assets"),
    // 9-slice editor
    ("pkgedit-9s-title", "Nine-Slice Editor"),
    ("pkgedit-9s-auto20", "Auto 20%"),
    ("pkgedit-9s-zoom-fit", "Fit"),
    ("pkgedit-9s-preview-wide", "Wide preview (320×90)"),
    ("pkgedit-9s-preview-narrow", "Narrow preview (140×120)"),
    ("pkgedit-9s-no-image", "Select an image to edit 9-slice guides"),
    ("pkgedit-9s-close", "Close"),
    // Group titles
    ("pkgedit-grp-basic", "Basics"),
    ("pkgedit-grp-layout", "Layout & Spacing"),
    ("pkgedit-grp-surface", "Surface & Fill"),
    ("pkgedit-grp-border", "Border"),
    ("pkgedit-grp-typography", "Typography"),
    ("pkgedit-grp-motion", "Motion & Reveal"),
    ("pkgedit-grp-effects", "Effects & Shadows"),
    ("pkgedit-grp-advanced", "Advanced"),
    // Edges & corners
    ("pkgedit-edge-top", "Top"),
    ("pkgedit-edge-right", "Right"),
    ("pkgedit-edge-bottom", "Bottom"),
    ("pkgedit-edge-left", "Left"),
    ("pkgedit-corner-tl", "Top-left"),
    ("pkgedit-corner-tr", "Top-right"),
    ("pkgedit-corner-br", "Bottom-right"),
    ("pkgedit-corner-bl", "Bottom-left"),
    // Color roles
    ("pkgedit-role-box", "Box"),
    ("pkgedit-role-border", "Border"),
    ("pkgedit-role-accent", "Accent"),
    ("pkgedit-role-text", "Text"),
    ("pkgedit-role-name", "Name"),
    ("pkgedit-role-name-text", "Name text"),
    // Sections & optional tables
    ("pkgedit-sec-box", "Box"),
    ("pkgedit-sec-reveal", "Reveal"),
    ("pkgedit-sec-punct", "Punctuation pauses"),
    ("pkgedit-sec-entrance", "Entrance"),
    ("pkgedit-sec-reply", "Reply quote"),
    ("pkgedit-sec-sweep", "Surface sweep"),
    ("pkgedit-sec-avatar", "Avatar"),
    ("pkgedit-sec-chat", "Live chat"),
    ("pkgedit-opt-frame", "9-slice frame"),
    ("pkgedit-opt-gradient", "Gradient"),
    ("pkgedit-opt-shadow", "Shadow"),
    ("pkgedit-opt-text-shadow", "Text shadow"),
    ("pkgedit-opt-stroke", "Text outline"),
    ("pkgedit-opt-tail", "Speech tail"),
    ("pkgedit-opt-responsive", "Responsive layouts"),
    ("pkgedit-opt-fonts-latin", "Latin fallback font"),
    ("pkgedit-opt-exit", "Exit transition"),
    ("pkgedit-opt-light", "Glyph light"),
    ("pkgedit-opt-scramble", "Text scramble"),
    ("pkgedit-opt-decor-motion", "Idle motion"),
    ("pkgedit-opt-typography", "Per-glyph typography"),
    ("pkgedit-opt-name-plate", "Name pill"),
    ("pkgedit-opt-panel", "History panel"),
    ("pkgedit-opt-title", "Panel title"),
    ("pkgedit-opt-event", "Event rows"),
    ("pkgedit-opt-badge", "Amount badge"),
    ("pkgedit-opt-separator", "Speaker separator"),
    ("pkgedit-opt-recede", "Older row fade"),
    // Field labels
    ("pkgedit-field-appearance", "Appearance"),
    ("pkgedit-field-accent", "Accent"),
    ("pkgedit-field-surface", "Surface"),
    ("pkgedit-field-text-color", "Text color"),
    ("pkgedit-field-fill-color", "Fill color"),
    ("pkgedit-field-border-color", "Border color"),
    ("pkgedit-field-inner-border-color", "Inner border color"),
    ("pkgedit-field-glow", "Glow color"),
    ("pkgedit-field-ring-color", "Ring color"),
    ("pkgedit-field-name-color", "Name color"),
    ("pkgedit-field-time-color", "Time color"),
    ("pkgedit-field-bubble-color", "Bubble fill"),
    ("pkgedit-field-icon-color", "Icon color"),
    ("pkgedit-field-initial-color", "Initial color"),
    ("pkgedit-field-font-file", "Font file"),
    ("pkgedit-field-font-families", "Font families"),
    ("pkgedit-field-font-family", "Font family"),
    ("pkgedit-field-font-weight", "Weight"),
    ("pkgedit-field-font-size", "Font size"),
    ("pkgedit-field-font-role", "Font role"),
    ("pkgedit-field-region", "Region size"),
    ("pkgedit-field-overscan", "Overscan"),
    ("pkgedit-field-padding", "Padding"),
    ("pkgedit-field-padding-xy", "Padding (X / Y)"),
    ("pkgedit-field-margin", "Margin"),
    ("pkgedit-field-inset", "Inset"),
    ("pkgedit-field-overflow", "Overflow"),
    ("pkgedit-field-overflow-auto-ms", "Auto page delay"),
    ("pkgedit-field-background", "Background"),
    ("pkgedit-field-width-fraction", "Width fraction"),
    ("pkgedit-field-radius", "Corner radius"),
    ("pkgedit-field-radii", "Corner radii"),
    ("pkgedit-field-contour", "Contour"),
    ("pkgedit-field-border-width", "Border width"),
    ("pkgedit-field-border-widths", "Border widths"),
    ("pkgedit-field-border-style", "Border style"),
    ("pkgedit-field-inner-border-width", "Inner border width"),
    ("pkgedit-field-ring-width", "Ring width"),
    ("pkgedit-field-glow-blur", "Glow blur"),
    ("pkgedit-field-shadows", "Shadows"),
    ("pkgedit-field-material", "Material"),
    ("pkgedit-field-border-material", "Border material"),
    ("pkgedit-field-shader", "Shader"),
    ("pkgedit-field-side", "Side"),
    ("pkgedit-field-tail-at", "Position"),
    ("pkgedit-field-tail-length", "Tail length"),
    ("pkgedit-field-tail-lean", "Tip lean"),
    ("pkgedit-field-tail-shadow", "Mirror shadow"),
    ("pkgedit-field-width", "Width"),
    ("pkgedit-field-height", "Height"),
    ("pkgedit-field-line-height", "Line height"),
    ("pkgedit-field-letter-spacing", "Letter spacing"),
    ("pkgedit-field-align", "Alignment"),
    ("pkgedit-field-visible", "Visible"),
    ("pkgedit-field-enabled", "Enabled"),
    ("pkgedit-field-anchor", "Anchor"),
    ("pkgedit-field-offset", "Offset"),
    ("pkgedit-field-rotate", "Rotation"),
    ("pkgedit-field-opacity", "Opacity"),
    ("pkgedit-field-size", "Size"),
    ("pkgedit-field-image", "Image"),
    ("pkgedit-field-image-size", "Image size"),
    ("pkgedit-field-variants", "Variants"),
    ("pkgedit-field-glyph", "Glyph"),
    ("pkgedit-field-motion", "Motion"),
    ("pkgedit-field-bob-px", "Bob distance"),
    ("pkgedit-field-period-s", "Cycle period"),
    ("pkgedit-field-frames", "Frames"),
    ("pkgedit-field-fps", "FPS"),
    ("pkgedit-field-base-ms", "Base delay"),
    ("pkgedit-field-cjk-factor", "CJK factor"),
    ("pkgedit-field-space-ms", "Space delay"),
    ("pkgedit-field-comma-ms", "Comma pause"),
    ("pkgedit-field-stop-ms", "Period pause"),
    ("pkgedit-field-ellipsis-ms", "Ellipsis pause"),
    ("pkgedit-field-entrance", "Entrance"),
    ("pkgedit-field-scope", "Scope"),
    ("pkgedit-field-duration-ms", "Duration"),
    ("pkgedit-field-ease", "Easing"),
    ("pkgedit-field-intensity", "Intensity"),
    ("pkgedit-field-alphabet", "Alphabet"),
    ("pkgedit-field-interval-ms", "Swap interval"),
    ("pkgedit-field-entrance-ms", "Entrance ms"),
    ("pkgedit-field-exit-hold-ms", "Exit hold ms"),
    ("pkgedit-field-exit-ms", "Exit ms"),
    ("pkgedit-field-layer", "Layer"),
    ("pkgedit-field-when", "Show when"),
    ("pkgedit-field-motif", "Motif"),
    ("pkgedit-field-amplitude", "Amplitude"),
    ("pkgedit-field-phase", "Phase"),
    ("pkgedit-field-aspect-ratio", "Aspect ratio"),
    ("pkgedit-field-max-fraction", "Max fraction"),
    ("pkgedit-field-min-window", "Min window"),
    ("pkgedit-field-polygon", "Polygon"),
    ("pkgedit-field-responsive-rules", "Breakpoint rules"),
    ("pkgedit-field-slice", "Slice insets"),
    ("pkgedit-field-scale", "Scale"),
    ("pkgedit-field-slice-fill", "Fill center"),
    ("pkgedit-field-slice-repeat", "Repeat edges"),
    ("pkgedit-field-layout-inset", "Reserve padding"),
    ("pkgedit-field-gradient-kind", "Gradient type"),
    ("pkgedit-field-angle", "Angle"),
    ("pkgedit-field-center", "Center"),
    ("pkgedit-field-circle", "Circular"),
    ("pkgedit-field-gradient-stops", "Color stops"),
    ("pkgedit-field-dx", "Offset X"),
    ("pkgedit-field-dy", "Offset Y"),
    ("pkgedit-field-blur", "Blur"),
    ("pkgedit-field-history-layout", "Row layout"),
    ("pkgedit-field-group-speakers", "Group speakers"),
    ("pkgedit-field-hide-latest", "Hide live line"),
    ("pkgedit-field-gap", "Row gap"),
    ("pkgedit-field-row-padding", "Row padding"),
    ("pkgedit-field-column-inset", "Column inset"),
    ("pkgedit-field-name-weight", "Name weight"),
    ("pkgedit-field-name-width", "Name column width"),
    ("pkgedit-field-name-format", "Name format"),
    ("pkgedit-field-time-size", "Time size"),
    ("pkgedit-field-time-seconds", "Show seconds"),
    ("pkgedit-field-avatar-shape", "Avatar shape"),
    ("pkgedit-field-title-text", "Title text"),
    ("pkgedit-field-text-scale", "Text scale"),
    ("pkgedit-field-event-layout", "Event layout"),
    ("pkgedit-field-price-color", "Price color target"),
    ("pkgedit-field-fade", "Fade ends"),
    ("pkgedit-field-recede-step", "Fade step"),
    ("pkgedit-field-recede-floor", "Min opacity"),
    ("pkgedit-field-show-avatar", "Show avatar"),
    ("pkgedit-field-initial-scale", "Initial scale"),
    ("pkgedit-field-speaker-initial", "Tint initial only"),
    ("pkgedit-field-glyph-scales", "Glyph scales"),
    ("pkgedit-field-shake-px", "Shake amplitude"),
    ("pkgedit-field-shake-hz", "Shake frequency"),
    ("pkgedit-field-wave-px", "Wave amplitude"),
    ("pkgedit-field-wave-period", "Wave period"),
    ("pkgedit-field-jump-px", "Jump height"),
    ("pkgedit-field-jump-period", "Jump period"),
    ("pkgedit-field-pulse-amount", "Pulse amount"),
    ("pkgedit-field-pulse-period", "Pulse period"),
    ("pkgedit-field-flicker-amount", "Flicker amount"),
    ("pkgedit-field-flicker-hz", "Flicker frequency"),
    ("pkgedit-field-rainbow-period", "Rainbow period"),
    ("pkgedit-field-screen-shake-px", "Screen shake"),
    ("pkgedit-field-contrast-guard", "Contrast guard"),
    // Enum labels
    ("pkgedit-enum-light", "Light"),
    ("pkgedit-enum-dark", "Dark"),
    ("pkgedit-enum-scroll", "Scroll"),
    ("pkgedit-enum-clip", "Clip"),
    ("pkgedit-enum-page", "Page"),
    ("pkgedit-enum-ticker", "Ticker"),
    ("pkgedit-enum-solid", "Solid"),
    ("pkgedit-enum-dashed", "Dashed"),
    ("pkgedit-enum-dotted", "Dotted"),
    ("pkgedit-enum-start", "Start"),
    ("pkgedit-enum-center", "Center"),
    ("pkgedit-enum-end", "End"),
    ("pkgedit-enum-none", "None"),
    ("pkgedit-enum-bob", "Bob"),
    ("pkgedit-enum-blink", "Blink"),
    ("pkgedit-enum-pulse", "Pulse"),
    ("pkgedit-enum-fade", "Fade"),
    ("pkgedit-enum-pop", "Pop"),
    ("pkgedit-enum-slide-up", "Slide up"),
    ("pkgedit-enum-slide-left", "Slide left"),
    ("pkgedit-enum-slide-right", "Slide right"),
    ("pkgedit-enum-drop", "Drop"),
    ("pkgedit-enum-stamp", "Stamp"),
    ("pkgedit-enum-unfold", "Unfold"),
    ("pkgedit-enum-tilt", "Tilt"),
    ("pkgedit-enum-glyph", "Per glyph"),
    ("pkgedit-enum-text", "Whole line"),
    ("pkgedit-enum-below", "Below box"),
    ("pkgedit-enum-above", "Above box"),
    ("pkgedit-enum-always", "Always"),
    ("pkgedit-enum-speaker", "With speaker"),
    ("pkgedit-enum-display", "Display only"),
    ("pkgedit-enum-body", "Body"),
    ("pkgedit-enum-name", "Name"),
    ("pkgedit-enum-accent", "Accent"),
    ("pkgedit-enum-float", "Float"),
    ("pkgedit-enum-breathe", "Breathe"),
    ("pkgedit-enum-linear", "Linear"),
    ("pkgedit-enum-radial", "Radial"),
    ("pkgedit-enum-circle", "Circle"),
    ("pkgedit-enum-square", "Square"),
    ("pkgedit-enum-stack", "Stack"),
    ("pkgedit-enum-inline", "Inline"),
    ("pkgedit-enum-smooth", "Smooth"),
    ("pkgedit-enum-gentle", "Gentle"),
    ("pkgedit-enum-overshoot", "Overshoot"),
    ("pkgedit-enum-bubble", "Bubble"),
    ("pkgedit-enum-card", "Card"),
    ("pkgedit-enum-notice", "Notice"),
    ("pkgedit-enum-fill", "Fill"),
    ("pkgedit-enum-border", "Border"),
    ("pkgedit-enum-badge", "Badge"),
    // Contours
    ("pkgedit-contour-rounded", "Rounded"),
    ("pkgedit-contour-orbit", "Orbit"),
    ("pkgedit-contour-hud", "HUD"),
    ("pkgedit-contour-parchment", "Parchment"),
    ("pkgedit-contour-cinema", "Cinema"),
    ("pkgedit-contour-rpg", "RPG"),
    ("pkgedit-contour-slant", "Slant"),
    ("pkgedit-contour-cloud", "Cloud"),
    ("pkgedit-contour-chat", "Chat"),
    ("pkgedit-contour-comic", "Comic"),
    ("pkgedit-contour-terminal", "Terminal"),
    ("pkgedit-contour-pixel", "Pixel"),
    ("pkgedit-contour-sakura", "Sakura"),
    ("pkgedit-contour-ink", "Ink"),
    ("pkgedit-contour-ribbon", "Ribbon"),
    ("pkgedit-contour-seal", "Seal"),
    // Motifs
    ("pkgedit-motif-rose", "Rose"),
    ("pkgedit-motif-moon", "Moon"),
    ("pkgedit-motif-leaf", "Leaf"),
    ("pkgedit-motif-jellyfish", "Jellyfish"),
    ("pkgedit-motif-lantern", "Lantern"),
    ("pkgedit-motif-citrus-slice", "Citrus slice"),
    ("pkgedit-motif-orbit", "Orbit"),
    ("pkgedit-motif-sparkle", "Sparkle"),
    ("pkgedit-motif-blossom", "Blossom"),
    ("pkgedit-motif-petal", "Petal"),
    ("pkgedit-motif-flourish", "Flourish"),
    ("pkgedit-motif-rays", "Rays"),
    ("pkgedit-motif-halftone", "Halftone"),
    ("pkgedit-motif-fold", "Fold"),
    ("pkgedit-motif-circuit", "Circuit"),
    ("pkgedit-motif-paper", "Paper"),
];

pub fn fallback_t(key: &str) -> Option<&'static str> {
    NEW_I18N_KEYS
        .iter()
        .find(|(k, _)| *k == key)
        .map(|(_, v)| *v)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> Vec<String> {
        s.split('.').map(str::to_owned).collect()
    }

    #[test]
    fn box_order_distinguishes_padding_ltrb_from_margin_trbl() {
        let dialogue = section_for(MANIFEST, &p("dialogue")).unwrap();
        let padding = dialogue.field("padding").unwrap();
        assert!(matches!(
            padding.control,
            ControlKind::BoxFour { order: BoxOrder::Ltrb, .. }
        ));
        assert_eq!(BoxOrder::Ltrb.short_tags(), ["L", "T", "R", "B"]);

        let box_sec = section_for(MANIFEST, &p("dialogue.box")).unwrap();
        let margin = box_sec.field("margin").unwrap();
        assert!(matches!(
            margin.control,
            ControlKind::BoxFour { order: BoxOrder::Trbl, .. }
        ));
        assert_eq!(BoxOrder::Trbl.short_tags(), ["T", "R", "B", "L"]);

        let history = section_for(MANIFEST, &p("history")).unwrap();
        assert!(matches!(
            history.field("padding").unwrap().control,
            ControlKind::BoxFour { order: BoxOrder::Ltrb, .. }
        ));
        assert!(matches!(
            history.field("margin").unwrap().control,
            ControlKind::BoxFour { order: BoxOrder::Trbl, .. }
        ));

        let panel = section_for(MANIFEST, &p("history.panel")).unwrap();
        assert!(matches!(
            panel.field("padding").unwrap().control,
            ControlKind::BoxFour { order: BoxOrder::Ltrb, .. }
        ));
        assert!(matches!(
            panel.field("margin").unwrap().control,
            ControlKind::BoxFour { order: BoxOrder::Trbl, .. }
        ));
    }

    #[test]
    fn wildcard_and_responsive_paths_resolve_to_canonical_schemas() {
        assert_eq!(
            section_for(MANIFEST, &p("dialogue.decor.2")).unwrap().path_pattern,
            "dialogue.decor.*"
        );
        assert_eq!(
            section_for(MANIFEST, &p("history.decor.0")).unwrap().path_pattern,
            "dialogue.decor.*"
        );
        assert_eq!(
            section_for(MANIFEST, &p("dialogue.responsive.portrait.box"))
                .unwrap()
                .path_pattern,
            "dialogue.box"
        );
        assert_eq!(
            section_for(MANIFEST, &p("dialogue.responsive.rules.0.layout"))
                .unwrap()
                .path_pattern,
            "dialogue.responsive.layout"
        );
        assert_eq!(
            section_for(MANIFEST, &p("dialogue.responsive.rules.0.layout.decor.1"))
                .unwrap()
                .path_pattern,
            "dialogue.decor.*"
        );
        assert_eq!(
            section_for(MANIFEST, &p("history.event.super_chat"))
                .unwrap()
                .path_pattern,
            "history.event"
        );
    }

    #[test]
    fn anchor_offset_preservation_keeps_visual_position_constant() {
        let box_size = [760.0_f32, 150.0_f32];
        let elem_size = [120.0_f32, 32.0_f32];
        let old_offset = [24.0_f32, -14.0_f32];
        let new_offset = anchor_offset_preserve_position(
            Anchor::TopLeft,
            Anchor::BottomRight,
            old_offset,
            box_size,
            elem_size,
        );
        // Verify resulting top-left corner matches across both anchors.
        let p_old = nanatype_theme::place(Anchor::TopLeft, old_offset, elem_size.map(Len::Px));
        let p_new = nanatype_theme::place(Anchor::BottomRight, new_offset, elem_size.map(Len::Px));
        let x_old = p_old.left.percent / 100.0 * box_size[0] + p_old.left.px;
        let y_old = p_old.top.percent / 100.0 * box_size[1] + p_old.top.px;
        let x_new = p_new.left.percent / 100.0 * box_size[0] + p_new.left.px;
        let y_new = p_new.top.percent / 100.0 * box_size[1] + p_new.top.px;
        assert!((x_old - x_new).abs() < 0.2, "{x_old} vs {x_new}");
        assert!((y_old - y_new).abs() < 0.2, "{y_old} vs {y_new}");
    }

    #[test]
    fn all_schema_i18n_keys_have_fallback_entries() {
        for order in [BoxOrder::Ltrb, BoxOrder::Trbl, BoxOrder::Corners] {
            for k in order.edge_keys() {
                assert!(fallback_t(k).is_some(), "missing edge key {k}");
            }
        }
        for (_, _, k) in COLOR_ROLES {
            assert!(fallback_t(k).is_some(), "missing color role key {k}");
        }
        for sec in SECTIONS {
            // Section titles can reuse existing pkgedit-layer-* keys or NEW_I18N_KEYS.
            if !sec.title_key.starts_with("pkgedit-layer-") {
                assert!(fallback_t(sec.title_key).is_some(), "missing sec title {}", sec.title_key);
            }
            for grp in sec.groups {
                assert!(fallback_t(grp.title_key).is_some(), "missing group title {}", grp.title_key);
            }
            for field in sec.fields {
                assert!(fallback_t(field.label_key).is_some(), "missing field label {}", field.label_key);
                match field.control {
                    ControlKind::EnumSegmented(items) | ControlKind::EnumSelect(items) => {
                        for item in items {
                            assert!(fallback_t(item.label_key).is_some(), "missing enum key {}", item.label_key);
                        }
                    }
                    _ => {}
                }
            }
        }
    }
}
