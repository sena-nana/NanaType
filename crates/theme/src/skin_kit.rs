//! Skin Kit v1 contract, base-kit resolution, and compatibility validation.
//!
//! Skin Kit v1 defines the 14 medium-granularity UI components (`NanaFrame`
//! through `NanaCanvas`), density/variant patching, `[skin.kit]` imports, and
//! `[components.<snake_case_name>]` overrides in `skin.toml`.
//!
//! A skin ONLY provides a component when it explicitly defines
//! `[components.<name>]`, explicitly names it in `[skin.kit].import`, or
//! inherits it from a parent skin (`meta.base`). Missing components are NEVER
//! silently populated onto a skin.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::Arc;

use nanatype_model::Rgba8;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use toml::{Table, Value};

use crate::design_system::{
    DesignSystem, DesignSystemPatch, SurfacePatch, SurfaceSpec, TextRole, TextStylePatch,
    TextStyleSpec, ThemeColor, valid_role_id,
};
use crate::load::{
    BaseResolver, SkinDiagnostic, check_borders, check_decor, check_shape, deep_merge,
};
use crate::manifest::{ColorRole, FileKind, ShapeSpec, Skin};
use crate::params::{ParamSpec, ParamType};

/// Current Skin Kit contract version.
pub const SKIN_KIT_VERSION: u32 = 1;

/// Canonical base-kit import source identifier.
pub const BASE_KIT_SOURCE: &str = "nanatype.base";

const MAX_IMPORT_DEPTH: usize = 8;

/// Standard variant names supported across Skin Kit components.
pub const STANDARD_VARIANTS: [&str; 6] =
    ["default", "muted", "accent", "warning", "danger", "subtle"];

/// Locked set of 14 medium-granularity Skin Kit v1 components.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum KitComponent {
    // Atomic / Container
    NanaFrame,
    NanaPanel,
    NanaCard,
    NanaBadge,
    NanaProgress,
    NanaDivider,
    NanaAvatar,
    // Composite
    NanaHeader,
    NanaListItem,
    NanaAlert,
    NanaStat,
    // Specialized primitives
    NanaDialogue,
    NanaLog,
    NanaCanvas,
}

impl KitComponent {
    /// All 14 Skin Kit v1 components in canonical order.
    pub const ALL: [Self; 14] = [
        Self::NanaFrame,
        Self::NanaPanel,
        Self::NanaCard,
        Self::NanaBadge,
        Self::NanaProgress,
        Self::NanaDivider,
        Self::NanaAvatar,
        Self::NanaHeader,
        Self::NanaListItem,
        Self::NanaAlert,
        Self::NanaStat,
        Self::NanaDialogue,
        Self::NanaLog,
        Self::NanaCanvas,
    ];

    /// Canonical `snake_case` name used in `skin.toml` (`[components.<name>]` and `[skin.kit].import`).
    pub const fn snake_case_name(self) -> &'static str {
        match self {
            Self::NanaFrame => "nana_frame",
            Self::NanaPanel => "nana_panel",
            Self::NanaCard => "nana_card",
            Self::NanaBadge => "nana_badge",
            Self::NanaProgress => "nana_progress",
            Self::NanaDivider => "nana_divider",
            Self::NanaAvatar => "nana_avatar",
            Self::NanaHeader => "nana_header",
            Self::NanaListItem => "nana_list_item",
            Self::NanaAlert => "nana_alert",
            Self::NanaStat => "nana_stat",
            Self::NanaDialogue => "nana_dialogue",
            Self::NanaLog => "nana_log",
            Self::NanaCanvas => "nana_canvas",
        }
    }

    /// Canonical `PascalCase` tag name used in Vue SFC templates (`<NanaCard>`).
    pub const fn pascal_case_name(self) -> &'static str {
        match self {
            Self::NanaFrame => "NanaFrame",
            Self::NanaPanel => "NanaPanel",
            Self::NanaCard => "NanaCard",
            Self::NanaBadge => "NanaBadge",
            Self::NanaProgress => "NanaProgress",
            Self::NanaDivider => "NanaDivider",
            Self::NanaAvatar => "NanaAvatar",
            Self::NanaHeader => "NanaHeader",
            Self::NanaListItem => "NanaListItem",
            Self::NanaAlert => "NanaAlert",
            Self::NanaStat => "NanaStat",
            Self::NanaDialogue => "NanaDialogue",
            Self::NanaLog => "NanaLog",
            Self::NanaCanvas => "NanaCanvas",
        }
    }

    /// Parse a `snake_case` component name (e.g. `"nana_card"`).
    pub fn from_snake_case(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        Self::ALL
            .into_iter()
            .find(|c| c.snake_case_name() == trimmed)
    }

    /// Parse a `PascalCase` component tag name (e.g. `"NanaCard"`).
    pub fn from_pascal_case(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        Self::ALL
            .into_iter()
            .find(|c| c.pascal_case_name() == trimmed)
    }

    /// Parse either `snake_case` or `PascalCase` component name.
    pub fn parse(raw: &str) -> Option<Self> {
        Self::from_snake_case(raw).or_else(|| Self::from_pascal_case(raw))
    }

    /// Parse a template tag in `PascalCase`, `kebab-case`, or `snake_case` (e.g. `<NanaCard>` / `<nana-card>`).
    pub fn from_tag(tag: &str) -> Option<Self> {
        match tag.trim() {
            "NanaFrame" | "nana-frame" | "nana_frame" => Some(Self::NanaFrame),
            "NanaPanel" | "nana-panel" | "nana_panel" => Some(Self::NanaPanel),
            "NanaCard" | "nana-card" | "nana_card" => Some(Self::NanaCard),
            "NanaBadge" | "nana-badge" | "nana_badge" => Some(Self::NanaBadge),
            "NanaProgress" | "nana-progress" | "nana_progress" => Some(Self::NanaProgress),
            "NanaDivider" | "nana-divider" | "nana_divider" => Some(Self::NanaDivider),
            "NanaAvatar" | "nana-avatar" | "nana_avatar" => Some(Self::NanaAvatar),
            "NanaHeader" | "nana-header" | "nana_header" => Some(Self::NanaHeader),
            "NanaListItem" | "nana-list-item" | "nana_list_item" => Some(Self::NanaListItem),
            "NanaAlert" | "nana-alert" | "nana_alert" => Some(Self::NanaAlert),
            "NanaStat" | "nana-stat" | "nana_stat" => Some(Self::NanaStat),
            "NanaDialogue" | "nana-dialogue" | "nana_dialogue" => Some(Self::NanaDialogue),
            "NanaLog" | "nana-log" | "nana_log" => Some(Self::NanaLog),
            "NanaCanvas" | "nana-canvas" | "nana_canvas" => Some(Self::NanaCanvas),
            _ => None,
        }
    }

    /// Alias for [`Self::pascal_case_name`].
    pub const fn tag_name(self) -> &'static str {
        self.pascal_case_name()
    }

    /// Alias for [`Self::snake_case_name`].
    pub const fn snake_name(self) -> &'static str {
        self.snake_case_name()
    }

    /// Whether this component is an atomic/container primitive.
    pub const fn is_atomic(self) -> bool {
        matches!(
            self,
            Self::NanaFrame
                | Self::NanaPanel
                | Self::NanaCard
                | Self::NanaBadge
                | Self::NanaProgress
                | Self::NanaDivider
                | Self::NanaAvatar
        )
    }

    /// Whether this component is a composite component.
    pub const fn is_composite(self) -> bool {
        matches!(
            self,
            Self::NanaHeader | Self::NanaListItem | Self::NanaAlert | Self::NanaStat
        )
    }

    /// Whether this component is a specialized primitive.
    pub const fn is_specialized(self) -> bool {
        matches!(self, Self::NanaDialogue | Self::NanaLog | Self::NanaCanvas)
    }
}

impl fmt::Display for KitComponent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.snake_case_name())
    }
}

impl Serialize for KitComponent {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.snake_case_name())
    }
}

impl<'de> Deserialize<'de> for KitComponent {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        Self::parse(&raw).ok_or_else(|| {
            serde::de::Error::custom(format!(
                "unknown Skin Kit component `{raw}` (expected one of {})",
                Self::ALL
                    .iter()
                    .map(|c| c.snake_case_name())
                    .collect::<Vec<_>>()
                    .join(", ")
            ))
        })
    }
}

/// Density presets for Skin Kit components.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum KitDensity {
    Compact,
    #[default]
    Normal,
    Roomy,
}

impl KitDensity {
    pub const ALL: [Self; 3] = [Self::Compact, Self::Normal, Self::Roomy];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Compact => "compact",
            Self::Normal => "normal",
            Self::Roomy => "roomy",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "compact" => Some(Self::Compact),
            "normal" => Some(Self::Normal),
            "roomy" => Some(Self::Roomy),
            _ => None,
        }
    }
}

impl fmt::Display for KitDensity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Standard visual variants aligned across `@scene-engine` and `@vue-compiler`.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum KitVariant {
    #[default]
    Default,
    Muted,
    Accent,
    Warning,
    Danger,
    Subtle,
}

impl KitVariant {
    pub const ALL: [Self; 6] = [
        Self::Default,
        Self::Muted,
        Self::Accent,
        Self::Warning,
        Self::Danger,
        Self::Subtle,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Muted => "muted",
            Self::Accent => "accent",
            Self::Warning => "warning",
            Self::Danger => "danger",
            Self::Subtle => "subtle",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim() {
            "default" => Some(Self::Default),
            "muted" => Some(Self::Muted),
            "accent" => Some(Self::Accent),
            "warning" => Some(Self::Warning),
            "danger" => Some(Self::Danger),
            "subtle" => Some(Self::Subtle),
            _ => None,
        }
    }
}

impl fmt::Display for KitVariant {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Optional text role or explicit style override for a component text slot (`heading`, `body`, `meta`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct KitTextSlot {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<TextRole>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub style: Option<TextStyleSpec>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<ThemeColor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opacity: Option<f32>,
}

impl KitTextSlot {
    pub fn from_role(role: TextRole) -> Self {
        Self {
            role: Some(role),
            style: None,
            color: None,
            opacity: None,
        }
    }

    pub fn from_style(style: TextStyleSpec) -> Self {
        Self {
            role: None,
            style: Some(style),
            color: None,
            opacity: None,
        }
    }

    pub fn effective_color(&self) -> Option<ThemeColor> {
        self.color.or_else(|| self.style.as_ref().map(|s| s.color))
    }

    /// Resolve this slot against a [`DesignSystem`], falling back to `default_role`.
    pub fn resolve(&self, ds: &DesignSystem, default_role: TextRole) -> TextStyleSpec {
        let mut resolved = if let Some(style) = &self.style {
            style.clone()
        } else {
            let role = self.role.as_ref().unwrap_or(&default_role);
            ds.resolve_text_style(role).cloned().unwrap_or_else(|| {
                ds.resolve_text_style(&default_role)
                    .cloned()
                    .unwrap_or_default()
            })
        };
        if let Some(color) = self.color {
            resolved.color = color;
        }
        if let Some(opacity) = self.opacity {
            resolved.opacity = (resolved.opacity * opacity).clamp(0.0, 1.0);
        }
        resolved
    }
}

/// Layout bounds, padding, and spacing hints for a Skin Kit component.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct KitLayoutHints {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_width: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_width: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_height: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_height: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub padding: Option<[f32; 4]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gap: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub item_gap: Option<f32>,
}

/// Visual patch applied by a component variant (`default`, `muted`, `accent`, `warning`, `danger`, `subtle`, or custom).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct KitVariantPatch {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<ThemeColor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_color: Option<ThemeColor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_width: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub glow: Option<ThemeColor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub heading_color: Option<ThemeColor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body_color: Option<ThemeColor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub meta_color: Option<ThemeColor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opacity: Option<f32>,
}

/// Safe padding/spacing adjustments for a [`KitDensity`] without overriding caller width/height.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct KitDensityPatch {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub padding: Option<[f32; 4]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub padding_scale: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gap: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub item_gap: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spacing_scale: Option<f32>,
}

/// Complete style specification for a Skin Kit v1 component.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct KitComponentStyle {
    pub surface: SurfaceSpec,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub heading: Option<KitTextSlot>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body: Option<KitTextSlot>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub meta: Option<KitTextSlot>,
    #[serde(default)]
    pub layout: KitLayoutHints,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub variants: BTreeMap<String, KitVariantPatch>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub density: BTreeMap<KitDensity, KitDensityPatch>,
}

impl KitComponentStyle {
    /// Return a copy of this style with a named variant patch applied (if declared).
    pub fn apply_variant(&self, variant: &str) -> Self {
        let mut out = self.clone();
        let Some(patch) = self.variants.get(variant) else {
            return out;
        };
        apply_variant_patch(&mut out, patch);
        out
    }

    /// Return a copy of this style with safe padding/spacing density adjustments applied.
    ///
    /// Caller width/height bounds (`min_width`, `max_width`, `min_height`, `max_height`)
    /// are never modified by density patches.
    pub fn apply_density(&self, density: KitDensity) -> Self {
        let mut out = self.clone();
        let Some(patch) = self.density.get(&density) else {
            return out;
        };
        if let Some(padding) = patch.padding {
            out.surface.padding = padding;
            out.layout.padding = Some(padding);
        } else if let Some(scale) = patch.padding_scale {
            let s = scale.max(0.0);
            out.surface.padding = out.surface.padding.map(|v| v * s);
            if let Some(pad) = &mut out.layout.padding {
                *pad = pad.map(|v| v * s);
            }
        }
        if let Some(gap) = patch.gap {
            out.layout.gap = Some(gap);
        } else if let Some(scale) = patch.spacing_scale {
            let s = scale.max(0.0);
            if let Some(gap) = &mut out.layout.gap {
                *gap *= s;
            }
        }
        if let Some(item_gap) = patch.item_gap {
            out.layout.item_gap = Some(item_gap);
        } else if let Some(scale) = patch.spacing_scale {
            let s = scale.max(0.0);
            if let Some(item_gap) = &mut out.layout.item_gap {
                *item_gap *= s;
            }
        }
        out
    }

    /// Resolve a component style with optional variant and density patches applied.
    pub fn resolve(&self, variant: Option<&str>, density: Option<KitDensity>) -> Self {
        let styled = match variant {
            Some(v) => self.apply_variant(v),
            None => self.clone(),
        };
        match density {
            Some(d) => styled.apply_density(d),
            None => styled,
        }
    }

    /// Files referenced by this component's surface (`frame`, `decor`).
    pub fn referenced_files(&self) -> Vec<(&'static str, &str, FileKind)> {
        let mut out = Vec::new();
        if let Some(frame) = &self.surface.frame {
            out.push((
                "components.surface.frame",
                frame.image.as_str(),
                FileKind::NineSlice(frame.slice),
            ));
        }
        for dec in &self.surface.decor {
            if let Some(image) = &dec.image {
                out.push((
                    "components.surface.decor.image",
                    image.as_str(),
                    FileKind::Image,
                ));
            }
        }
        out
    }

    /// Materials referenced by this component's surface or text slots.
    pub fn material_references(&self) -> Vec<(&'static str, &str)> {
        let mut refs = Vec::new();
        if let Some(m) = &self.surface.shape.material {
            refs.push(("components.surface.material", m.as_str()));
        }
        if let Some(m) = &self.surface.shape.border_material {
            refs.push(("components.surface.border_material", m.as_str()));
        }
        for dec in &self.surface.decor {
            if let Some(m) = &dec.shape.material {
                refs.push(("components.surface.decor.material", m.as_str()));
            }
            if let Some(m) = &dec.shape.border_material {
                refs.push(("components.surface.decor.border_material", m.as_str()));
            }
        }
        for slot in [&self.heading, &self.body, &self.meta]
            .into_iter()
            .flatten()
        {
            if let Some(style) = &slot.style
                && let Some(m) = &style.material
            {
                refs.push(("components.text.material", m.as_str()));
            }
        }
        refs
    }
}

fn apply_variant_patch(out: &mut KitComponentStyle, patch: &KitVariantPatch) {
    if let Some(color) = patch.color {
        out.surface.color = color;
    }
    if let Some(border_color) = patch.border_color {
        out.surface.border_color = border_color;
    }
    if let Some(border_width) = patch.border_width {
        out.surface.border_width = border_width;
    }
    if let Some(glow) = patch.glow {
        out.surface.glow = Some(glow);
    }
    apply_slot_color(&mut out.heading, patch.heading_color, TextRole::Heading);
    apply_slot_color(&mut out.body, patch.body_color, TextRole::Body);
    apply_slot_color(&mut out.meta, patch.meta_color, TextRole::Meta);
    if let Some(opacity) = patch.opacity {
        let clamped = opacity.clamp(0.0, 1.0);
        for (slot, default_role) in [
            (&mut out.heading, TextRole::Heading),
            (&mut out.body, TextRole::Body),
            (&mut out.meta, TextRole::Meta),
        ] {
            match slot {
                Some(existing) => {
                    if let Some(style) = &mut existing.style {
                        style.opacity = (style.opacity * clamped).clamp(0.0, 1.0);
                    } else {
                        let next = existing.opacity.unwrap_or(1.0) * clamped;
                        existing.opacity = Some(next.clamp(0.0, 1.0));
                    }
                }
                None => {
                    *slot = Some(KitTextSlot {
                        role: Some(default_role),
                        style: None,
                        color: None,
                        opacity: Some(clamped),
                    });
                }
            }
        }
    }
}

fn apply_slot_color(
    slot: &mut Option<KitTextSlot>,
    color: Option<ThemeColor>,
    default_role: TextRole,
) {
    let Some(color) = color else { return };
    match slot {
        Some(existing) => {
            existing.color = Some(color);
            if let Some(style) = &mut existing.style {
                style.color = color;
            }
        }
        None => {
            *slot = Some(KitTextSlot {
                role: Some(default_role),
                style: None,
                color: Some(color),
                opacity: None,
            });
        }
    }
}

/// Authoritative resolved Skin Kit component style produced by [`resolve_kit_style`].
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedKitStyle {
    pub surface: SurfaceSpec,
    pub heading: TextStyleSpec,
    pub body: TextStyleSpec,
    pub meta: TextStyleSpec,
    pub padding: [f32; 4],
    pub gap: f32,
    pub item_gap: f32,
    pub min_width: Option<f32>,
    pub max_width: Option<f32>,
    pub min_height: Option<f32>,
    pub max_height: Option<f32>,
}

/// Single authoritative Skin Kit component resolver shared by preview, validation,
/// and scene rendering.
///
/// Resolves `variant` (falling back to [`standard_variant_patch`] when `style.variants`
/// omits a standard variant key) and `density` (falling back to [`standard_density_patch`]),
/// normalizes rounding/clamping, and resolves `heading`/`body`/`meta` slots against `ds`
/// without clobbering inherited font or size.
pub fn resolve_kit_style(
    ds: &DesignSystem,
    component: KitComponent,
    style: &KitComponentStyle,
    variant: Option<&str>,
    density: Option<KitDensity>,
) -> ResolvedKitStyle {
    let mut resolved = style.clone();
    if let Some(v_name) = variant {
        if let Some(patch) = style.variants.get(v_name) {
            apply_variant_patch(&mut resolved, patch);
        } else if let Some(std_var) = KitVariant::parse(v_name) {
            let patch = standard_variant_patch(component, std_var);
            apply_variant_patch(&mut resolved, &patch);
        }
    }

    let density = density.unwrap_or(KitDensity::Normal);
    let d_patch = resolved
        .density
        .get(&density)
        .cloned()
        .unwrap_or_else(|| standard_density_patch(density));

    let base_pad = resolved.layout.padding.unwrap_or(resolved.surface.padding);
    let padding = if let Some(pad) = d_patch.padding {
        pad.map(|p| p.max(0.0).round())
    } else {
        let p_scale = d_patch.padding_scale.unwrap_or(1.0).max(0.0);
        base_pad.map(|p| {
            if p > 0.0 {
                (p * p_scale).max(2.0).round()
            } else {
                0.0
            }
        })
    };

    let base_gap = resolved.layout.gap.unwrap_or(ds.spacing.sm).max(0.0);
    let base_item_gap = resolved.layout.item_gap.unwrap_or(ds.spacing.xs).max(0.0);
    let s_scale = d_patch.spacing_scale.unwrap_or(1.0).max(0.0);
    let gap = d_patch
        .gap
        .map(|g| g.max(0.0).round())
        .unwrap_or_else(|| (base_gap * s_scale).max(2.0).round());
    let item_gap = d_patch
        .item_gap
        .map(|g| g.max(0.0).round())
        .unwrap_or_else(|| (base_item_gap * s_scale).max(1.0).round());

    resolved.surface.padding = padding;

    let heading = resolved
        .heading
        .as_ref()
        .map(|s| s.resolve(ds, TextRole::Heading))
        .unwrap_or_else(|| ds.typography.heading.clone());
    let body = resolved
        .body
        .as_ref()
        .map(|s| s.resolve(ds, TextRole::Body))
        .unwrap_or_else(|| ds.typography.body.clone());
    let meta = resolved
        .meta
        .as_ref()
        .map(|s| s.resolve(ds, TextRole::Meta))
        .unwrap_or_else(|| ds.typography.meta.clone());

    ResolvedKitStyle {
        surface: resolved.surface,
        heading,
        body,
        meta,
        padding,
        gap,
        item_gap,
        min_width: resolved.layout.min_width,
        max_width: resolved.layout.max_width,
        min_height: resolved.layout.min_height,
        max_height: resolved.layout.max_height,
    }
}

/// `[skin.kit]` configuration parsed from `skin.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SkinKitConfig {
    pub version: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub import_from: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub import: Vec<KitComponent>,
}

impl Default for SkinKitConfig {
    fn default() -> Self {
        Self {
            version: SKIN_KIT_VERSION,
            import_from: None,
            import: Vec::new(),
        }
    }
}

/// Source of an imported Skin Kit component before local `[components.*]` overrides.
#[derive(Debug, Clone, PartialEq)]
pub enum KitImportSource {
    /// Derived dynamically from the skin's own `resolved_design_system`.
    Base,
    /// Imported from an external skin (`import_from = "<skin_id>"`).
    External(Box<KitComponentStyle>),
}

/// Typed patch for a [`KitTextSlot`] override under `[components.*]`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct KitTextSlotPatch {
    pub role: Option<TextRole>,
    pub style: Option<TextStylePatch>,
    pub color: Option<ThemeColor>,
    pub opacity: Option<f32>,
}

impl KitTextSlotPatch {
    pub fn apply_to(&self, slot: &mut Option<KitTextSlot>, default_role: TextRole) {
        let entry = slot.get_or_insert_with(|| KitTextSlot::from_role(default_role.clone()));
        if let Some(role) = &self.role {
            entry.role = Some(role.clone());
        }
        if let Some(style_patch) = &self.style {
            let role = entry.role.clone().unwrap_or(default_role);
            let st = entry.style.get_or_insert_with(|| TextStyleSpec {
                font: match role {
                    TextRole::Heading => crate::manifest::FontRole::Name,
                    TextRole::Meta => crate::manifest::FontRole::Accent,
                    _ => crate::manifest::FontRole::Body,
                },
                ..TextStyleSpec::default()
            });
            style_patch.apply_to(st);
        }
        if let Some(color) = self.color {
            entry.color = Some(color);
            if let Some(st) = &mut entry.style {
                st.color = color;
            }
        }
        if let Some(opacity) = self.opacity {
            entry.opacity = Some(opacity);
            if let Some(st) = &mut entry.style {
                st.opacity = opacity;
            }
        }
    }
}

/// Typed override patch for `[components.<snake_case_name>]` (Schema 5),
/// replacing raw `toml::Table` overrides and double TOML serialization round-trips.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct KitComponentPatch {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub surface: Option<SurfacePatch>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub heading: Option<KitTextSlotPatch>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body: Option<KitTextSlotPatch>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub meta: Option<KitTextSlotPatch>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layout: Option<KitLayoutHints>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub variants: BTreeMap<String, KitVariantPatch>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub density: BTreeMap<KitDensity, KitDensityPatch>,
}

impl KitComponentPatch {
    pub fn apply_to(&self, dst: &mut KitComponentStyle) {
        if let Some(surf) = &self.surface {
            surf.apply_to(&mut dst.surface);
        }
        if let Some(heading) = &self.heading {
            heading.apply_to(&mut dst.heading, TextRole::Heading);
        }
        if let Some(body) = &self.body {
            body.apply_to(&mut dst.body, TextRole::Body);
        }
        if let Some(meta) = &self.meta {
            meta.apply_to(&mut dst.meta, TextRole::Meta);
        }
        if let Some(layout) = &self.layout {
            if let Some(v) = layout.min_width {
                dst.layout.min_width = Some(v);
            }
            if let Some(v) = layout.max_width {
                dst.layout.max_width = Some(v);
            }
            if let Some(v) = layout.min_height {
                dst.layout.min_height = Some(v);
            }
            if let Some(v) = layout.max_height {
                dst.layout.max_height = Some(v);
            }
            if let Some(v) = layout.padding {
                dst.layout.padding = Some(v);
            }
            if let Some(v) = layout.gap {
                dst.layout.gap = Some(v);
            }
            if let Some(v) = layout.item_gap {
                dst.layout.item_gap = Some(v);
            }
        }
        for (name, vp) in &self.variants {
            let entry = dst.variants.entry(name.clone()).or_default();
            if let Some(v) = vp.color {
                entry.color = Some(v);
            }
            if let Some(v) = vp.border_color {
                entry.border_color = Some(v);
            }
            if let Some(v) = vp.border_width {
                entry.border_width = Some(v);
            }
            if let Some(v) = vp.glow {
                entry.glow = Some(v);
            }
            if let Some(v) = vp.heading_color {
                entry.heading_color = Some(v);
            }
            if let Some(v) = vp.body_color {
                entry.body_color = Some(v);
            }
            if let Some(v) = vp.meta_color {
                entry.meta_color = Some(v);
            }
            if let Some(v) = vp.opacity {
                entry.opacity = Some(v);
            }
        }
        for (&density, dp) in &self.density {
            let entry = dst.density.entry(density).or_default();
            if let Some(v) = dp.padding {
                entry.padding = Some(v);
            }
            if let Some(v) = dp.padding_scale {
                entry.padding_scale = Some(v);
            }
            if let Some(v) = dp.gap {
                entry.gap = Some(v);
            }
            if let Some(v) = dp.item_gap {
                entry.item_gap = Some(v);
            }
            if let Some(v) = dp.spacing_scale {
                entry.spacing_scale = Some(v);
            }
        }
    }
}

/// Parsed Skin Kit overlay specification (`[skin.kit]` imports + explicit
/// `[components.*]` overrides) retained on [`Skin`] so [`crate::finalize_skin`]
/// can recompute `provided_components` whenever `design_system` or
/// component params change.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SkinKitOverlay {
    pub imports: BTreeMap<KitComponent, KitImportSource>,
    pub overrides: BTreeMap<KitComponent, KitComponentPatch>,
}

impl SkinKitOverlay {
    pub fn is_empty(&self) -> bool {
        self.imports.is_empty() && self.overrides.is_empty()
    }

    pub fn resolve(
        &self,
        effective_ds: &DesignSystem,
    ) -> (
        BTreeMap<KitComponent, KitComponentStyle>,
        BTreeMap<KitComponent, KitComponentStyle>,
    ) {
        let mut provided = BTreeMap::new();
        for (&comp, source) in &self.imports {
            let style = match source {
                KitImportSource::Base => resolve_base_kit_component(effective_ds, comp),
                KitImportSource::External(style) => (**style).clone(),
            };
            provided.insert(comp, style);
        }
        let mut resolved_overrides = BTreeMap::new();
        for (&comp, patch) in &self.overrides {
            let mut style = provided
                .get(&comp)
                .cloned()
                .unwrap_or_else(|| resolve_base_kit_component(effective_ds, comp));
            patch.apply_to(&mut style);
            provided.insert(comp, style.clone());
            resolved_overrides.insert(comp, style);
        }
        (provided, resolved_overrides)
    }
}

/// Result of strict Skin Kit compatibility verification between a [`Skin`] and a template.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SkinTemplateCompat {
    pub compatible: bool,
    pub missing_components: Vec<KitComponent>,
    /// `(found_version, expected_version)` when `[skin.kit].version != SKIN_KIT_VERSION`.
    pub kit_version_mismatch: Option<(u32, u32)>,
    pub reasons: Vec<String>,
}

pub const fn density_padding_scale(density: KitDensity) -> f32 {
    match density {
        KitDensity::Compact => 0.75,
        KitDensity::Normal => 1.0,
        KitDensity::Roomy => 1.25,
    }
}

pub const fn density_spacing_scale(density: KitDensity) -> f32 {
    match density {
        KitDensity::Compact => 0.75,
        KitDensity::Normal => 1.0,
        KitDensity::Roomy => 1.25,
    }
}

pub fn standard_density_patch(density: KitDensity) -> KitDensityPatch {
    KitDensityPatch {
        padding_scale: Some(density_padding_scale(density)),
        spacing_scale: Some(density_spacing_scale(density)),
        ..KitDensityPatch::default()
    }
}

pub fn standard_variant_patch(component: KitComponent, variant: KitVariant) -> KitVariantPatch {
    match variant {
        KitVariant::Default => KitVariantPatch::default(),
        KitVariant::Muted => {
            if component == KitComponent::NanaProgress {
                KitVariantPatch {
                    heading_color: Some(ThemeColor::TextMuted),
                    body_color: Some(ThemeColor::TextMuted),
                    meta_color: Some(ThemeColor::TextMuted),
                    ..KitVariantPatch::default()
                }
            } else {
                KitVariantPatch {
                    color: Some(ThemeColor::SurfaceSubtle),
                    heading_color: Some(ThemeColor::TextMuted),
                    body_color: Some(ThemeColor::TextMuted),
                    meta_color: Some(ThemeColor::TextMuted),
                    ..KitVariantPatch::default()
                }
            }
        }
        KitVariant::Accent => match component {
            KitComponent::NanaBadge => KitVariantPatch {
                color: Some(ThemeColor::Legacy(ColorRole::Accent)),
                border_color: Some(ThemeColor::Legacy(ColorRole::Accent)),
                heading_color: Some(ThemeColor::TextOnAccent),
                body_color: Some(ThemeColor::TextOnAccent),
                meta_color: Some(ThemeColor::TextOnAccent),
                ..KitVariantPatch::default()
            },
            KitComponent::NanaProgress => KitVariantPatch::default(),
            _ => KitVariantPatch {
                border_color: Some(ThemeColor::Legacy(ColorRole::Accent)),
                border_width: Some(1.5),
                ..KitVariantPatch::default()
            },
        },
        KitVariant::Warning => match component {
            KitComponent::NanaBadge => KitVariantPatch {
                color: Some(ThemeColor::Warning),
                border_color: Some(ThemeColor::Warning),
                body_color: Some(ThemeColor::TextOnAccent),
                meta_color: Some(ThemeColor::TextOnAccent),
                ..KitVariantPatch::default()
            },
            KitComponent::NanaProgress => KitVariantPatch::default(),
            _ => KitVariantPatch {
                color: Some(ThemeColor::SurfaceAlt),
                border_color: Some(ThemeColor::Warning),
                border_width: Some(1.5),
                heading_color: Some(ThemeColor::Warning),
                ..KitVariantPatch::default()
            },
        },
        KitVariant::Danger => match component {
            KitComponent::NanaBadge => KitVariantPatch {
                color: Some(ThemeColor::Danger),
                border_color: Some(ThemeColor::Danger),
                body_color: Some(ThemeColor::TextOnAccent),
                meta_color: Some(ThemeColor::TextOnAccent),
                ..KitVariantPatch::default()
            },
            KitComponent::NanaProgress => KitVariantPatch::default(),
            _ => KitVariantPatch {
                color: Some(ThemeColor::SurfaceAlt),
                border_color: Some(ThemeColor::Danger),
                border_width: Some(1.5),
                heading_color: Some(ThemeColor::Danger),
                ..KitVariantPatch::default()
            },
        },
        KitVariant::Subtle => {
            if component == KitComponent::NanaProgress {
                KitVariantPatch {
                    opacity: Some(0.92),
                    ..KitVariantPatch::default()
                }
            } else {
                KitVariantPatch {
                    color: Some(ThemeColor::SurfaceSubtle),
                    border_width: Some(0.0),
                    opacity: Some(0.92),
                    ..KitVariantPatch::default()
                }
            }
        }
    }
}

fn standard_variants_for(component: KitComponent) -> BTreeMap<String, KitVariantPatch> {
    KitVariant::ALL
        .into_iter()
        .map(|variant| {
            (
                variant.as_str().into(),
                standard_variant_patch(component, variant),
            )
        })
        .collect()
}

fn standard_densities() -> BTreeMap<KitDensity, KitDensityPatch> {
    KitDensity::ALL
        .into_iter()
        .map(|density| (density, standard_density_patch(density)))
        .collect()
}

/// Derive a canonical base-kit [`KitComponentStyle`] for `component` from `ds`.
///
/// Note: This is an explicit resolver used when `[skin.kit].import` or
/// `[components.<name>]` resolves against `nanatype.base`. It is NEVER
/// silently populated onto skins that did not declare or inherit the component.
pub fn resolve_base_kit_component(ds: &DesignSystem, component: KitComponent) -> KitComponentStyle {
    let variants = standard_variants_for(component);
    let density = standard_densities();

    match component {
        KitComponent::NanaFrame => KitComponentStyle {
            surface: ds.surfaces.primary.clone(),
            heading: Some(KitTextSlot::from_role(TextRole::Heading)),
            body: Some(KitTextSlot::from_role(TextRole::Body)),
            meta: Some(KitTextSlot::from_role(TextRole::Meta)),
            layout: KitLayoutHints {
                padding: Some(ds.surfaces.primary.padding),
                gap: Some(ds.spacing.md),
                item_gap: Some(ds.spacing.sm),
                ..KitLayoutHints::default()
            },
            variants,
            density,
        },
        KitComponent::NanaPanel => KitComponentStyle {
            surface: ds.surfaces.panel.clone(),
            heading: Some(KitTextSlot::from_role(TextRole::Heading)),
            body: Some(KitTextSlot::from_role(TextRole::Body)),
            meta: Some(KitTextSlot::from_role(TextRole::Meta)),
            layout: KitLayoutHints {
                padding: Some(ds.surfaces.panel.padding),
                gap: Some(ds.spacing.md),
                item_gap: Some(ds.spacing.sm),
                ..KitLayoutHints::default()
            },
            variants,
            density,
        },
        KitComponent::NanaCard => KitComponentStyle {
            surface: ds.surfaces.card.clone(),
            heading: Some(KitTextSlot::from_role(TextRole::Heading)),
            body: Some(KitTextSlot::from_role(TextRole::Body)),
            meta: Some(KitTextSlot::from_role(TextRole::Meta)),
            layout: KitLayoutHints {
                padding: Some(ds.surfaces.card.padding),
                gap: Some(ds.spacing.sm),
                item_gap: Some(ds.spacing.xs),
                ..KitLayoutHints::default()
            },
            variants,
            density,
        },
        KitComponent::NanaBadge => KitComponentStyle {
            surface: ds.surfaces.pill.clone(),
            heading: None,
            body: Some(KitTextSlot::from_role(TextRole::Caption)),
            meta: Some(KitTextSlot::from_role(TextRole::Meta)),
            layout: KitLayoutHints {
                padding: Some(ds.surfaces.pill.padding),
                gap: Some(ds.spacing.xs),
                ..KitLayoutHints::default()
            },
            variants,
            density,
        },
        KitComponent::NanaProgress => KitComponentStyle {
            surface: ds.surfaces.track.clone(),
            heading: None,
            body: None,
            meta: Some(KitTextSlot::from_role(TextRole::Meta)),
            layout: KitLayoutHints {
                min_height: Some(6.0),
                gap: Some(ds.spacing.xs),
                ..KitLayoutHints::default()
            },
            variants,
            density,
        },
        KitComponent::NanaDivider => KitComponentStyle {
            surface: SurfaceSpec {
                color: ThemeColor::Legacy(ColorRole::Border),
                border_color: ThemeColor::Rgba(Rgba8::TRANSPARENT),
                border_width: 0.0,
                radius: 0.0,
                padding: [0.0; 4],
                ..SurfaceSpec::default()
            },
            heading: None,
            body: None,
            meta: None,
            layout: KitLayoutHints {
                min_height: Some(1.0),
                gap: Some(ds.spacing.sm),
                ..KitLayoutHints::default()
            },
            variants,
            density,
        },
        KitComponent::NanaAvatar => KitComponentStyle {
            surface: SurfaceSpec {
                color: ThemeColor::SurfaceSubtle,
                border_color: ThemeColor::Legacy(ColorRole::Accent),
                border_width: 1.5,
                radius: 999.0,
                padding: [0.0; 4],
                ..SurfaceSpec::default()
            },
            heading: None,
            body: None,
            meta: Some(KitTextSlot::from_role(TextRole::Meta)),
            layout: KitLayoutHints {
                min_width: Some(24.0),
                min_height: Some(24.0),
                ..KitLayoutHints::default()
            },
            variants,
            density,
        },
        KitComponent::NanaHeader => {
            let padding = [0.0, ds.spacing.xs, 0.0, ds.spacing.sm];
            KitComponentStyle {
                surface: SurfaceSpec {
                    color: ThemeColor::Rgba(Rgba8::TRANSPARENT),
                    border_color: ThemeColor::Legacy(ColorRole::Border),
                    border_width: 0.0,
                    radius: 0.0,
                    padding,
                    ..SurfaceSpec::default()
                },
                heading: Some(KitTextSlot::from_role(TextRole::Heading)),
                body: Some(KitTextSlot::from_role(TextRole::Caption)),
                meta: Some(KitTextSlot::from_role(TextRole::Meta)),
                layout: KitLayoutHints {
                    padding: Some(padding),
                    gap: Some(ds.spacing.sm),
                    item_gap: Some(ds.spacing.xs),
                    ..KitLayoutHints::default()
                },
                variants,
                density,
            }
        }
        KitComponent::NanaListItem => {
            let hx = ds.spacing.md.clamp(10.0, 14.0);
            let padding = [hx, ds.spacing.sm, hx, ds.spacing.sm];
            KitComponentStyle {
                surface: SurfaceSpec {
                    radius: ds.spacing.radius_sm,
                    padding,
                    ..ds.surfaces.card.clone()
                },
                heading: Some(KitTextSlot::from_role(TextRole::Heading)),
                body: Some(KitTextSlot::from_role(TextRole::Body)),
                meta: Some(KitTextSlot::from_role(TextRole::Meta)),
                layout: KitLayoutHints {
                    padding: Some(padding),
                    gap: Some(ds.spacing.sm),
                    item_gap: Some(ds.spacing.xs),
                    ..KitLayoutHints::default()
                },
                variants,
                density,
            }
        }
        KitComponent::NanaAlert => {
            let hx = ds.spacing.md.clamp(10.0, 14.0);
            let padding = [hx, ds.spacing.sm, hx, ds.spacing.sm];
            KitComponentStyle {
                surface: SurfaceSpec {
                    color: ThemeColor::SurfaceAlt,
                    border_color: ThemeColor::Legacy(ColorRole::Accent),
                    border_width: 1.5,
                    radius: ds.spacing.radius_md,
                    padding,
                    ..ds.surfaces.card.clone()
                },
                heading: Some(KitTextSlot::from_role(TextRole::Heading)),
                body: Some(KitTextSlot::from_role(TextRole::Body)),
                meta: Some(KitTextSlot::from_role(TextRole::Meta)),
                layout: KitLayoutHints {
                    padding: Some(padding),
                    gap: Some(ds.spacing.xs),
                    item_gap: Some(ds.spacing.xs),
                    ..KitLayoutHints::default()
                },
                variants,
                density,
            }
        }
        KitComponent::NanaStat => KitComponentStyle {
            surface: ds.surfaces.card.clone(),
            heading: Some(KitTextSlot::from_role(TextRole::Heading)),
            body: Some(KitTextSlot::from_role(TextRole::Caption)),
            meta: Some(KitTextSlot::from_role(TextRole::Meta)),
            layout: KitLayoutHints {
                padding: Some(ds.surfaces.card.padding),
                gap: Some(ds.spacing.xs),
                ..KitLayoutHints::default()
            },
            variants,
            density,
        },
        KitComponent::NanaDialogue => KitComponentStyle {
            surface: ds.surfaces.primary.clone(),
            heading: Some(KitTextSlot::from_role(TextRole::Heading)),
            body: Some(KitTextSlot::from_role(TextRole::Body)),
            meta: Some(KitTextSlot::from_role(TextRole::Caption)),
            layout: KitLayoutHints {
                padding: Some(ds.surfaces.primary.padding),
                gap: Some(ds.spacing.sm),
                item_gap: Some(ds.spacing.xs),
                ..KitLayoutHints::default()
            },
            variants,
            density,
        },
        KitComponent::NanaLog => KitComponentStyle {
            surface: ds.surfaces.panel.clone(),
            heading: Some(KitTextSlot::from_role(TextRole::Heading)),
            body: Some(KitTextSlot::from_role(TextRole::Body)),
            meta: Some(KitTextSlot::from_role(TextRole::Meta)),
            layout: KitLayoutHints {
                padding: Some(ds.surfaces.panel.padding),
                gap: Some(ds.spacing.sm),
                item_gap: Some(ds.spacing.xs),
                ..KitLayoutHints::default()
            },
            variants,
            density,
        },
        KitComponent::NanaCanvas => KitComponentStyle {
            surface: SurfaceSpec {
                color: ThemeColor::SurfaceSubtle,
                border_color: ThemeColor::Legacy(ColorRole::Border),
                border_width: 0.0,
                radius: ds.spacing.radius_sm,
                padding: [0.0; 4],
                ..SurfaceSpec::default()
            },
            heading: None,
            body: None,
            meta: Some(KitTextSlot::from_role(TextRole::Meta)),
            layout: KitLayoutHints {
                padding: Some([0.0; 4]),
                gap: Some(0.0),
                ..KitLayoutHints::default()
            },
            variants,
            density,
        },
    }
}

/// Resolve all 14 base-kit component styles from `ds`.
pub fn all_base_kit_components(ds: &DesignSystem) -> BTreeMap<KitComponent, KitComponentStyle> {
    KitComponent::ALL
        .into_iter()
        .map(|component| (component, resolve_base_kit_component(ds, component)))
        .collect()
}

/// Strictly verify whether `skin` satisfies all Skin Kit components used by a template.
///
/// Enforces strict zero-fallback compatibility: any used component missing from
/// `skin.provided_components` sets `compatible = false`.
pub fn check_skin_template_compat(
    skin: &Skin,
    used_components: &[KitComponent],
) -> SkinTemplateCompat {
    let mut reasons = Vec::new();
    let mut kit_version_mismatch = None;

    if let Some(cfg) = &skin.skin_kit
        && cfg.version != SKIN_KIT_VERSION
    {
        kit_version_mismatch = Some((cfg.version, SKIN_KIT_VERSION));
        reasons.push(format!(
            "skin kit version {} does not match supported version {}",
            cfg.version, SKIN_KIT_VERSION
        ));
    }

    let unique_used: BTreeSet<KitComponent> = used_components.iter().copied().collect();
    let mut missing_components = Vec::new();
    for component in unique_used {
        if !skin.provided_components.contains_key(&component) {
            missing_components.push(component);
        }
    }

    if !missing_components.is_empty() {
        let names = missing_components
            .iter()
            .map(|c| c.snake_case_name())
            .collect::<Vec<_>>()
            .join(", ");
        reasons.push(format!("skin is missing required kit components: {names}"));
    }

    let compatible = kit_version_mismatch.is_none() && missing_components.is_empty();
    SkinTemplateCompat {
        compatible,
        missing_components,
        kit_version_mismatch,
        reasons,
    }
}

/// Validate superset compatibility when a template overrides a base template's params.
///
/// Every param in `base_params` must exist in `override_params` with matching [`ParamType`],
/// and for [`ParamType::Enum`] params, every option `id` in `base_params` must be present
/// in `override_params`. Extra params and extra enum options are permitted.
pub fn validate_override_params(
    base_params: &BTreeMap<String, ParamSpec>,
    override_params: &BTreeMap<String, ParamSpec>,
) -> Result<(), Vec<String>> {
    let mut errors = Vec::new();

    for (id, base_spec) in base_params {
        let Some(over_spec) = override_params.get(id) else {
            errors.push(format!("missing required base param `{id}`"));
            continue;
        };
        if over_spec.kind != base_spec.kind {
            errors.push(format!(
                "param `{id}` type mismatch: expected `{}`, got `{}`",
                param_type_name(base_spec.kind),
                param_type_name(over_spec.kind),
            ));
            continue;
        }
        if base_spec.kind == ParamType::Enum {
            let over_options: BTreeSet<&str> =
                over_spec.options.iter().map(|o| o.id.as_str()).collect();
            for opt in &base_spec.options {
                if !over_options.contains(opt.id.as_str()) {
                    errors.push(format!(
                        "enum param `{id}` missing required base option `{}`",
                        opt.id
                    ));
                }
            }
        }
    }

    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

fn param_type_name(kind: ParamType) -> &'static str {
    match kind {
        ParamType::Number => "number",
        ParamType::Color => "color",
        ParamType::Bool => "bool",
        ParamType::Enum => "enum",
        ParamType::Text => "text",
    }
}

/// Parse `[skin.kit]` from a raw manifest table, emitting diagnostics for malformed fields.
pub(crate) fn extract_skin_kit_table(
    merged: &mut Table,
    out: &mut Vec<SkinDiagnostic>,
) -> Option<SkinKitConfig> {
    let skin_val = merged.remove("skin")?;
    let Value::Table(mut skin_tbl) = skin_val else {
        out.push(SkinDiagnostic::error("skin", "`[skin]` must be a table"));
        return None;
    };
    let kit_val = skin_tbl.remove("kit");
    for extra_key in skin_tbl.keys() {
        out.push(SkinDiagnostic::warning(
            format!("skin.{extra_key}"),
            "unknown field is ignored",
        ));
    }
    let kit_val = kit_val?;
    let Value::Table(kit_tbl) = kit_val else {
        out.push(SkinDiagnostic::error(
            "skin.kit",
            "`[skin.kit]` must be a table",
        ));
        return None;
    };
    for extra_key in kit_tbl.keys() {
        if !matches!(extra_key.as_str(), "version" | "import_from" | "import") {
            out.push(SkinDiagnostic::warning(
                format!("skin.kit.{extra_key}"),
                "unknown field is ignored",
            ));
        }
    }
    match Value::Table(kit_tbl).try_into::<SkinKitConfig>() {
        Ok(cfg) => Some(cfg),
        Err(e) => {
            out.push(SkinDiagnostic::error(
                "skin.kit",
                e.to_string().trim().to_owned(),
            ));
            None
        }
    }
}

/// Remove `[components]` from `merged` and validate its top-level component keys.
pub(crate) fn extract_components_table(
    merged: &mut Table,
    out: &mut Vec<SkinDiagnostic>,
) -> BTreeMap<KitComponent, KitComponentPatch> {
    let mut parsed = BTreeMap::new();
    let Some(val) = merged.remove("components") else {
        return parsed;
    };
    let Value::Table(tbl) = val else {
        out.push(SkinDiagnostic::error(
            "components",
            "`[components]` must be a table",
        ));
        return parsed;
    };
    for (key, value) in tbl {
        let Some(component) = KitComponent::from_snake_case(&key) else {
            out.push(SkinDiagnostic::error(
                format!("components.{key}"),
                format!("unknown or non-snake_case Skin Kit component `{key}`"),
            ));
            continue;
        };
        if matches!(
            component,
            KitComponent::NanaDialogue | KitComponent::NanaLog
        ) {
            out.push(SkinDiagnostic::error(
                format!("components.{key}"),
                format!(
                    "`[components.{key}]` is removed in Schema 5; use `[dialogue]` / `[history]` and `[design_system]` instead"
                ),
            ));
            continue;
        }
        let Value::Table(comp_tbl) = value else {
            out.push(SkinDiagnostic::error(
                format!("components.{key}"),
                format!("`[components.{key}]` must be a table"),
            ));
            continue;
        };
        match Value::Table(comp_tbl).try_into::<KitComponentPatch>() {
            Ok(patch) => {
                parsed.insert(component, patch);
            }
            Err(e) => {
                out.push(SkinDiagnostic::error(
                    format!("components.{key}"),
                    e.to_string().trim().to_owned(),
                ));
            }
        }
    }
    parsed
}

/// Resolve `[skin.kit]` and `[components.<name>]` for `skin` without silently adding missing components.
pub(crate) fn resolve_skin_kit_for_load(
    skin: &mut Skin,
    skin_kit: Option<SkinKitConfig>,
    explicit_components: BTreeMap<KitComponent, KitComponentPatch>,
    chain: &[Table],
    effective_ds: &DesignSystem,
    resolver: &dyn BaseResolver,
    out: &mut Vec<SkinDiagnostic>,
) {
    let mut visited = BTreeSet::new();
    if !skin.meta.id.is_empty() {
        visited.insert(skin.meta.id.clone());
    }

    let mut provided = BTreeMap::new();
    let mut overlay = SkinKitOverlay::default();

    // 1. Replay ancestor layers (excluding `chain[0]` which is the skin itself) from root down
    //    so inherited `[skin.kit].import` declarations are preserved even if a child overrides
    //    `[skin.kit].import`.
    for ancestor in chain.iter().skip(1).rev() {
        if let Some(cfg) = parse_skin_kit_lenient(ancestor) {
            resolve_imports_into(
                &cfg,
                effective_ds,
                resolver,
                &mut visited,
                &mut provided,
                Some(&mut overlay.imports),
                out,
                false,
            );
        }
    }

    // 2. Apply this skin's `[skin.kit]` (or inherited `[skin.kit]` if child omitted it).
    if let Some(cfg) = &skin_kit {
        if cfg.version != SKIN_KIT_VERSION {
            out.push(SkinDiagnostic::error(
                "skin.kit.version",
                format!(
                    "unsupported skin kit version {} (expected {})",
                    cfg.version, SKIN_KIT_VERSION
                ),
            ));
        }
        let overwrite_with_source = cfg
            .import_from
            .as_deref()
            .is_some_and(|s| s != BASE_KIT_SOURCE);
        resolve_imports_into(
            cfg,
            effective_ds,
            resolver,
            &mut visited,
            &mut provided,
            Some(&mut overlay.imports),
            out,
            overwrite_with_source,
        );
    }

    // 3. Merge explicit `[components.<snake_case_name>]` overrides (already deep-merged across `chain`).
    let mut resolved_overrides = BTreeMap::new();
    for (component, patch) in explicit_components {
        let mut style = provided
            .get(&component)
            .cloned()
            .unwrap_or_else(|| resolve_base_kit_component(effective_ds, component));
        patch.apply_to(&mut style);
        provided.insert(component, style.clone());
        resolved_overrides.insert(component, style);
        overlay.overrides.insert(component, patch);
    }

    skin.skin_kit = skin_kit;
    skin.kit_overlay = overlay;
    skin.components = resolved_overrides;
    skin.provided_components = Arc::new(provided);
}

fn parse_skin_kit_lenient(table: &Table) -> Option<SkinKitConfig> {
    let kit_val = table.get("skin")?.as_table()?.get("kit")?;
    kit_val.clone().try_into::<SkinKitConfig>().ok()
}

#[allow(clippy::too_many_arguments)]
fn resolve_imports_into(
    cfg: &SkinKitConfig,
    effective_ds: &DesignSystem,
    resolver: &dyn BaseResolver,
    visited: &mut BTreeSet<String>,
    provided: &mut BTreeMap<KitComponent, KitComponentStyle>,
    mut import_sources: Option<&mut BTreeMap<KitComponent, KitImportSource>>,
    out: &mut Vec<SkinDiagnostic>,
    overwrite_existing: bool,
) {
    if cfg.import.is_empty() {
        if let Some(source) = cfg.import_from.as_deref()
            && source != BASE_KIT_SOURCE
            && resolver.base(source).is_none()
        {
            out.push(SkinDiagnostic::error(
                "skin.kit.import_from",
                format!("skin `{source}` is not installed"),
            ));
        }
        return;
    }

    let source = cfg.import_from.as_deref().unwrap_or(BASE_KIT_SOURCE);
    if source == BASE_KIT_SOURCE {
        for &comp in &cfg.import {
            if overwrite_existing || !provided.contains_key(&comp) {
                provided.insert(comp, resolve_base_kit_component(effective_ds, comp));
                if let Some(sources) = import_sources.as_deref_mut() {
                    sources.insert(comp, KitImportSource::Base);
                }
            }
        }
        return;
    }

    let Some(source_components) = resolve_external_skin_components(source, resolver, visited, out)
    else {
        return;
    };
    for &comp in &cfg.import {
        if let Some(style) = source_components.get(&comp) {
            if overwrite_existing || !provided.contains_key(&comp) {
                provided.insert(comp, style.clone());
                if let Some(sources) = import_sources.as_deref_mut() {
                    sources.insert(comp, KitImportSource::External(Box::new(style.clone())));
                }
            }
        } else {
            out.push(SkinDiagnostic::error(
                "skin.kit.import",
                format!(
                    "skin `{source}` does not provide component `{}`",
                    comp.snake_case_name()
                ),
            ));
        }
    }
}

fn resolve_external_skin_components(
    source_id: &str,
    resolver: &dyn BaseResolver,
    visited: &mut BTreeSet<String>,
    out: &mut Vec<SkinDiagnostic>,
) -> Option<BTreeMap<KitComponent, KitComponentStyle>> {
    if visited.contains(source_id) || visited.len() >= MAX_IMPORT_DEPTH {
        out.push(SkinDiagnostic::error(
            "skin.kit.import_from",
            format!("skin kit import cycle or depth > {MAX_IMPORT_DEPTH}: `{source_id}`"),
        ));
        return None;
    }
    let Some((raw, _)) = resolver.base(source_id) else {
        out.push(SkinDiagnostic::error(
            "skin.kit.import_from",
            format!("skin `{source_id}` is not installed"),
        ));
        return None;
    };
    visited.insert(source_id.to_owned());

    // Collect `meta.base` chain for the source skin.
    let mut chain = vec![raw];
    let mut next_base = chain[0]
        .get("meta")
        .and_then(Value::as_table)
        .and_then(|m| m.get("base"))
        .and_then(Value::as_str)
        .map(str::to_owned);
    let mut seen_bases = BTreeSet::new();
    while let Some(base_id) = next_base.take() {
        if seen_bases.contains(&base_id) || seen_bases.len() >= MAX_IMPORT_DEPTH {
            break;
        }
        seen_bases.insert(base_id.clone());
        let Some((base_raw, _)) = resolver.base(&base_id) else {
            break;
        };
        next_base = base_raw
            .get("meta")
            .and_then(Value::as_table)
            .and_then(|m| m.get("base"))
            .and_then(Value::as_str)
            .map(str::to_owned);
        chain.push(base_raw);
    }

    let mut merged = Table::new();
    for layer in chain.iter().rev() {
        deep_merge(&mut merged, layer);
    }
    let mut dummy_diags = Vec::new();
    let cfg = extract_skin_kit_table(&mut merged, &mut dummy_diags);
    let explicit_comps = extract_components_table(&mut merged, &mut dummy_diags);
    let ds = merged
        .remove("design_system")
        .and_then(|v| v.try_into::<DesignSystemPatch>().ok())
        .map(|patch| {
            let mut base = Value::Table(merged.clone())
                .try_into::<Skin>()
                .ok()
                .map(|skin| crate::lower::lower_design_system(&skin))
                .unwrap_or_default();
            let mut dummy = Vec::new();
            patch.apply_to(&mut base, &mut dummy);
            base
        })
        .or_else(|| {
            Value::Table(merged.clone())
                .try_into::<Skin>()
                .ok()
                .map(|skin| crate::lower::lower_design_system(&skin))
        })
        .unwrap_or_default();

    let mut result = BTreeMap::new();
    for ancestor in chain.iter().skip(1).rev() {
        if let Some(anc_cfg) = parse_skin_kit_lenient(ancestor) {
            resolve_imports_into(
                &anc_cfg,
                &ds,
                resolver,
                visited,
                &mut result,
                None,
                out,
                false,
            );
        }
    }
    if let Some(cfg) = &cfg {
        resolve_imports_into(cfg, &ds, resolver, visited, &mut result, None, out, true);
    }
    for (comp, patch) in explicit_comps {
        let mut style = result
            .get(&comp)
            .cloned()
            .unwrap_or_else(|| resolve_base_kit_component(&ds, comp));
        patch.apply_to(&mut style);
        result.insert(comp, style);
    }

    visited.remove(source_id);
    Some(result)
}

/// Validate a resolved [`KitComponentStyle`] and emit diagnostics for invalid values.
pub(crate) fn validate_component_style(
    component: KitComponent,
    style: &KitComponentStyle,
    out: &mut Vec<SkinDiagnostic>,
) {
    let prefix = format!("components.{}", component.snake_case_name());
    let surf_prefix = format!("{prefix}.surface");

    if !style
        .surface
        .padding
        .iter()
        .all(|v| in_range(*v, 0.0, 1024.0))
    {
        out.push(SkinDiagnostic::error(
            format!("{surf_prefix}.padding"),
            "must be 0–1024",
        ));
    }
    if !in_range(style.surface.glow_blur, 0.0, 200.0) {
        out.push(SkinDiagnostic::error(
            format!("{surf_prefix}.glow_blur"),
            "must be 0–200",
        ));
    }
    let shape: &ShapeSpec = &style.surface.shape;
    check_shape(
        &surf_prefix,
        shape,
        style.surface.radius,
        style.surface.border_width,
        &shape.shadows,
        out,
    );
    check_borders(
        &format!("{surf_prefix}.inner_border_width"),
        [style.surface.inner_border_width; 4],
        out,
    );
    check_decor(&format!("{surf_prefix}.decor"), &style.surface.decor, out);

    for (slot_name, slot) in [
        ("heading", &style.heading),
        ("body", &style.body),
        ("meta", &style.meta),
    ] {
        let Some(slot) = slot else { continue };
        if let Some(ts) = &slot.style {
            let sp = format!("{prefix}.{slot_name}.style");
            if !in_range(ts.size, 4.0, 400.0) {
                out.push(SkinDiagnostic::error(
                    format!("{sp}.size"),
                    "font size must be 4–400",
                ));
            }
            if !in_range(ts.line_height, 0.8, 4.0) {
                out.push(SkinDiagnostic::error(
                    format!("{sp}.line_height"),
                    "must be 0.8–4",
                ));
            }
            if !in_range(ts.opacity, 0.0, 1.0) {
                out.push(SkinDiagnostic::error(
                    format!("{sp}.opacity"),
                    "must be 0–1",
                ));
            }
        }
    }

    let l = &style.layout;
    for (field, val, hi) in [
        ("min_width", l.min_width, 8192.0),
        ("max_width", l.max_width, 8192.0),
        ("min_height", l.min_height, 8192.0),
        ("max_height", l.max_height, 8192.0),
        ("gap", l.gap, 1024.0),
        ("item_gap", l.item_gap, 1024.0),
    ] {
        if let Some(v) = val
            && !in_range(v, 0.0, hi)
        {
            out.push(SkinDiagnostic::error(
                format!("{prefix}.layout.{field}"),
                format!("must be 0–{hi}"),
            ));
        }
    }
    if l.padding
        .is_some_and(|p| !p.iter().all(|v| in_range(*v, 0.0, 1024.0)))
    {
        out.push(SkinDiagnostic::error(
            format!("{prefix}.layout.padding"),
            "must be 0–1024",
        ));
    }

    for (variant_name, patch) in &style.variants {
        let vp = format!("{prefix}.variants.{variant_name}");
        if !valid_role_id(variant_name) {
            out.push(SkinDiagnostic::error(
                &vp,
                "variant id must be 1–32 chars of a-z, 0-9, `_`, `-`",
            ));
        }
        if patch.border_width.is_some_and(|w| !in_range(w, 0.0, 64.0)) {
            out.push(SkinDiagnostic::error(
                format!("{vp}.border_width"),
                "border width must be 0–64",
            ));
        }
        if patch.opacity.is_some_and(|o| !in_range(o, 0.0, 1.0)) {
            out.push(SkinDiagnostic::error(
                format!("{vp}.opacity"),
                "must be 0–1",
            ));
        }
    }

    for (density, patch) in &style.density {
        let dp = format!("{prefix}.density.{}", density.as_str());
        if patch
            .padding
            .is_some_and(|p| !p.iter().all(|v| in_range(*v, 0.0, 1024.0)))
        {
            out.push(SkinDiagnostic::error(
                format!("{dp}.padding"),
                "must be 0–1024",
            ));
        }
        for (field, val, hi) in [
            ("padding_scale", patch.padding_scale, 4.0),
            ("gap", patch.gap, 1024.0),
            ("item_gap", patch.item_gap, 1024.0),
            ("spacing_scale", patch.spacing_scale, 4.0),
        ] {
            if let Some(v) = val
                && !in_range(v, 0.0, hi)
            {
                out.push(SkinDiagnostic::error(
                    format!("{dp}.{field}"),
                    format!("must be 0–{hi}"),
                ));
            }
        }
    }
}

fn in_range(v: f32, lo: f32, hi: f32) -> bool {
    v.is_finite() && (lo..=hi).contains(&v)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::Arc;

    use super::*;
    use crate::files::MemoryFiles;
    use crate::load::{SkinOrigin, load};
    use crate::params::EnumOption;

    #[test]
    fn kit_component_tags_roundtrip_all_14() {
        assert_eq!(KitComponent::ALL.len(), 14);
        let mut snake_seen = BTreeSet::new();
        let mut pascal_seen = BTreeSet::new();
        for comp in KitComponent::ALL {
            let snake = comp.snake_case_name();
            let pascal = comp.pascal_case_name();
            assert!(snake_seen.insert(snake), "duplicate snake_case {snake}");
            assert!(pascal_seen.insert(pascal), "duplicate PascalCase {pascal}");
            assert_eq!(KitComponent::from_snake_case(snake), Some(comp));
            assert_eq!(KitComponent::from_pascal_case(pascal), Some(comp));
            assert_eq!(KitComponent::parse(snake), Some(comp));
            assert_eq!(KitComponent::parse(pascal), Some(comp));
        }
    }

    #[test]
    fn base_kit_resolves_all_14_and_applies_variant_and_density_safely() {
        let ds = DesignSystem::default();
        let all = all_base_kit_components(&ds);
        assert_eq!(all.len(), 14);

        let card = resolve_base_kit_component(&ds, KitComponent::NanaCard);
        for v in STANDARD_VARIANTS {
            assert!(
                card.variants.contains_key(v),
                "missing standard variant {v}"
            );
        }
        let accent = card.resolve(Some("accent"), Some(KitDensity::Compact));
        assert_eq!(
            accent.surface.border_color,
            ThemeColor::Legacy(ColorRole::Accent)
        );
        assert_eq!(accent.surface.color, card.surface.color);
        assert_eq!(
            accent.surface.padding,
            card.surface.padding.map(|p| p * 0.75)
        );
        // Density must not invent or override caller width/height bounds.
        assert_eq!(accent.layout.min_width, card.layout.min_width);
        assert_eq!(accent.layout.max_width, card.layout.max_width);
        assert_eq!(accent.layout.min_height, card.layout.min_height);
        assert_eq!(accent.layout.max_height, card.layout.max_height);

        let badge = resolve_base_kit_component(&ds, KitComponent::NanaBadge);
        let badge_accent = badge.resolve(Some("accent"), None);
        assert_eq!(
            badge_accent.surface.color,
            ThemeColor::Legacy(ColorRole::Accent)
        );
        assert_eq!(
            badge_accent
                .body
                .as_ref()
                .and_then(|s| s.effective_color()),
            Some(ThemeColor::TextOnAccent),
        );

        let progress = resolve_base_kit_component(&ds, KitComponent::NanaProgress);
        let progress_accent = progress.resolve(Some("accent"), None);
        assert_ne!(
            progress_accent.surface.color,
            ThemeColor::Legacy(ColorRole::Accent)
        );

        let list_item = resolve_base_kit_component(&ds, KitComponent::NanaListItem);
        assert!(list_item.surface.padding[0] >= list_item.surface.padding[1]);
        let alert = resolve_base_kit_component(&ds, KitComponent::NanaAlert);
        assert!(alert.surface.padding[0] >= alert.surface.padding[1]);
    }

    fn skin_files(id: &str, skin_toml: &'static [u8]) -> MemoryFiles {
        let pkg = format!(
            "format = 1\nschema = 5\nid = \"{id}\"\nversion = \"1.0.0\"\ncapabilities = [\"skin\"]\n"
        );
        let pkg_bytes: &'static [u8] = Box::leak(pkg.into_bytes().into_boxed_slice());
        MemoryFiles::new(&[("package.toml", pkg_bytes), ("skin.toml", skin_toml)])
    }

    #[test]
    fn skin_kit_explicit_imports_never_silently_populate_missing_components() {
        let files = skin_files(
            "user.kit_partial",
            br#"
[meta]
schema = 5
id = "user.kit_partial"
version = "1.0.0"

[skin.kit]
version = 1
import = ["nana_card", "nana_badge"]

[components.nana_card.surface]
radius = 22
"#,
        );
        let loaded = load(Arc::new(files), SkinOrigin::Builtin, &(), "0.1.0").unwrap();
        assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
        let skin = &loaded.skin;
        assert_eq!(skin.provided_components.len(), 2);
        assert!(
            skin.provided_components
                .contains_key(&KitComponent::NanaCard)
        );
        assert!(
            skin.provided_components
                .contains_key(&KitComponent::NanaBadge)
        );
        assert!(
            !skin
                .provided_components
                .contains_key(&KitComponent::NanaAlert)
        );
        assert_eq!(
            skin.provided_components[&KitComponent::NanaCard]
                .surface
                .radius,
            22.0
        );

        let ok =
            check_skin_template_compat(skin, &[KitComponent::NanaCard, KitComponent::NanaBadge]);
        assert!(ok.compatible);
        assert!(ok.missing_components.is_empty());

        let fail =
            check_skin_template_compat(skin, &[KitComponent::NanaCard, KitComponent::NanaAlert]);
        assert!(!fail.compatible);
        assert_eq!(fail.missing_components, vec![KitComponent::NanaAlert]);

        // Standalone manifest preserves [skin.kit] and [components.*].
        let standalone = crate::load::standalone_manifest(skin).unwrap();
        assert!(standalone.get("skin").and_then(|s| s.get("kit")).is_some());
        assert!(
            standalone
                .get("components")
                .and_then(|c| c.get("nana_card"))
                .is_some()
        );
    }

    #[test]
    fn skin_without_kit_config_loads_empty_provided_components_and_fails_strict_compat() {
        let files = skin_files(
            "user.no_kit",
            br#"
[meta]
schema = 5
id = "user.no_kit"
version = "1.0.0"
"#,
        );
        let loaded = load(Arc::new(files), SkinOrigin::Builtin, &(), "0.1.0").unwrap();
        assert!(loaded.skin.skin_kit.is_none());
        assert!(loaded.skin.provided_components.is_empty());

        let compat = check_skin_template_compat(&loaded.skin, &[KitComponent::NanaPanel]);
        assert!(!compat.compatible);
        assert_eq!(compat.missing_components, vec![KitComponent::NanaPanel]);
        assert!(compat.kit_version_mismatch.is_none());
    }

    #[test]
    fn skin_kit_rejects_bad_version_and_unknown_component() {
        let bad_ver = skin_files(
            "user.bad_kit_ver",
            br#"
[meta]
schema = 5
id = "user.bad_kit_ver"
version = "1.0.0"

[skin.kit]
version = 2
import = ["nana_card"]
"#,
        );
        let errs = load(Arc::new(bad_ver), SkinOrigin::Builtin, &(), "0.1.0").unwrap_err();
        assert!(errs.iter().any(|d| d.field == "skin.kit.version"));

        let bad_comp = skin_files(
            "user.bad_comp",
            br#"
[meta]
schema = 5
id = "user.bad_comp"
version = "1.0.0"

[components.nana_unknown]
"#,
        );
        let errs = load(Arc::new(bad_comp), SkinOrigin::Builtin, &(), "0.1.0").unwrap_err();
        assert!(errs.iter().any(|d| d.field == "components.nana_unknown"));
    }

    #[test]
    fn compat_reports_kit_version_mismatch() {
        let mut provided_components = BTreeMap::new();
        provided_components.insert(
            KitComponent::NanaCard,
            resolve_base_kit_component(&DesignSystem::default(), KitComponent::NanaCard),
        );
        let skin = Skin {
            skin_kit: Some(SkinKitConfig {
                version: 99,
                import_from: None,
                import: vec![KitComponent::NanaCard],
            }),
            provided_components: Arc::new(provided_components),
            ..Skin::default()
        };
        let compat = check_skin_template_compat(&skin, &[KitComponent::NanaCard]);
        assert!(!compat.compatible);
        assert_eq!(compat.kit_version_mismatch, Some((99, SKIN_KIT_VERSION)));
        assert!(compat.missing_components.is_empty());
    }

    struct MapResolver(BTreeMap<String, (Table, Arc<dyn crate::SkinFiles>)>);
    impl BaseResolver for MapResolver {
        fn base(&self, id: &str) -> Option<(Table, Arc<dyn crate::SkinFiles>)> {
            self.0.get(id).cloned()
        }
    }

    #[test]
    fn child_skin_inherits_parent_provided_components_without_silent_extras() {
        let parent_toml: &'static str = r#"
[meta]
schema = 5
id = "user.parent_kit"
version = "1.0.0"

[skin.kit]
version = 1
import = ["nana_card"]

[components.nana_card.surface]
radius = 18
"#;
        let child_toml: &'static str = r#"
[meta]
schema = 5
id = "user.child_kit"
base = "user.parent_kit"
version = "1.0.0"

[skin.kit]
version = 1
import = ["nana_badge"]
"#;
        let parent_files: Arc<dyn crate::SkinFiles> =
            Arc::new(skin_files("user.parent_kit", parent_toml.as_bytes()));
        let parent_tbl: Table = parent_toml.parse().unwrap();
        let resolver = MapResolver(BTreeMap::from([(
            "user.parent_kit".into(),
            (parent_tbl, parent_files),
        )]));

        let child_files = Arc::new(skin_files("user.child_kit", child_toml.as_bytes()));
        let loaded = load(child_files, SkinOrigin::Builtin, &resolver, "0.1.0").unwrap();
        let skin = &loaded.skin;

        assert!(
            skin.provided_components
                .contains_key(&KitComponent::NanaCard)
        );
        assert!(
            skin.provided_components
                .contains_key(&KitComponent::NanaBadge)
        );
        assert!(
            !skin
                .provided_components
                .contains_key(&KitComponent::NanaDialogue)
        );
        assert_eq!(
            skin.provided_components[&KitComponent::NanaCard]
                .surface
                .radius,
            18.0
        );
    }

    #[test]
    fn import_from_external_skin_succeeds_and_rejects_missing_component() {
        let source_toml: &'static str = r#"
[meta]
schema = 5
id = "user.source_kit"
version = "1.0.0"

[skin.kit]
version = 1
import = ["nana_alert"]

[components.nana_alert.surface]
radius = 14
"#;
        let ok_toml: &'static str = r#"
[meta]
schema = 5
id = "user.consumer_ok"
version = "1.0.0"

[skin.kit]
version = 1
import_from = "user.source_kit"
import = ["nana_alert"]
"#;
        let missing_toml: &'static str = r#"
[meta]
schema = 5
id = "user.consumer_missing"
version = "1.0.0"

[skin.kit]
version = 1
import_from = "user.source_kit"
import = ["nana_card"]
"#;
        let source_files: Arc<dyn crate::SkinFiles> =
            Arc::new(skin_files("user.source_kit", source_toml.as_bytes()));
        let source_tbl: Table = source_toml.parse().unwrap();
        let resolver = MapResolver(BTreeMap::from([(
            "user.source_kit".into(),
            (source_tbl, source_files),
        )]));

        let loaded = load(
            Arc::new(skin_files("user.consumer_ok", ok_toml.as_bytes())),
            SkinOrigin::Builtin,
            &resolver,
            "0.1.0",
        )
        .unwrap();
        assert_eq!(
            loaded.skin.provided_components[&KitComponent::NanaAlert]
                .surface
                .radius,
            14.0
        );

        let errs = load(
            Arc::new(skin_files("user.consumer_missing", missing_toml.as_bytes())),
            SkinOrigin::Builtin,
            &resolver,
            "0.1.0",
        )
        .unwrap_err();
        assert!(errs.iter().any(|d| d.field == "skin.kit.import"));
    }

    #[test]
    fn validate_override_params_enforces_superset_and_enum_options() {
        let mut base = BTreeMap::new();
        base.insert(
            "mode".into(),
            ParamSpec {
                kind: ParamType::Enum,
                options: vec![
                    EnumOption {
                        id: "compact".into(),
                        ..Default::default()
                    },
                    EnumOption {
                        id: "full".into(),
                        ..Default::default()
                    },
                ],
                ..Default::default()
            },
        );
        base.insert(
            "show_cover".into(),
            ParamSpec {
                kind: ParamType::Bool,
                ..Default::default()
            },
        );

        // Superset with extra param and extra enum option succeeds.
        let mut ok_override = base.clone();
        ok_override
            .get_mut("mode")
            .unwrap()
            .options
            .push(EnumOption {
                id: "ultra".into(),
                ..Default::default()
            });
        ok_override.insert(
            "accent_glow".into(),
            ParamSpec {
                kind: ParamType::Number,
                ..Default::default()
            },
        );
        assert!(validate_override_params(&base, &ok_override).is_ok());

        // Missing base param fails.
        let mut missing_param = base.clone();
        missing_param.remove("show_cover");
        let err = validate_override_params(&base, &missing_param).unwrap_err();
        assert!(err.iter().any(|e| e.contains("show_cover")));

        // Type mismatch fails.
        let mut wrong_type = base.clone();
        wrong_type.get_mut("show_cover").unwrap().kind = ParamType::Number;
        let err = validate_override_params(&base, &wrong_type).unwrap_err();
        assert!(err.iter().any(|e| e.contains("type mismatch")));

        // Missing enum option fails.
        let mut missing_opt = base.clone();
        missing_opt.get_mut("mode").unwrap().options.pop();
        let err = validate_override_params(&base, &missing_opt).unwrap_err();
        assert!(err.iter().any(|e| e.contains("full")));
    }

    #[test]
    fn finalize_skin_recomputes_provided_components_from_design_system() {
        let reg = crate::SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
        let mut skin = (*reg.load("nanatype.halo").unwrap().skin).clone();
        let new_accent = Rgba8::rgb(12, 198, 134);
        skin.design_system_mut().palette.accent = new_accent;
        crate::finalize_skin(&mut skin);

        let ds_resolved = skin.effective_design_system();
        assert_eq!(ds_resolved.palette.accent, new_accent);
        let badge = skin
            .provided_components
            .get(&KitComponent::NanaBadge)
            .expect("halo provides NanaBadge");
        assert_eq!(badge, &skin.components[&KitComponent::NanaBadge]);
    }

    #[test]
    fn schema5_rejects_components_nana_dialogue_and_nana_log() {
        let bad_dialogue = skin_files(
            "user.bad_nana_dialogue",
            br#"
[meta]
schema = 5
id = "user.bad_nana_dialogue"
version = "1.0.0"

[components.nana_dialogue.surface]
radius = 8
"#,
        );
        let errs = load(Arc::new(bad_dialogue), SkinOrigin::Builtin, &(), "0.1.0").unwrap_err();
        assert!(errs.iter().any(|d| d.field == "components.nana_dialogue"));

        let bad_log = skin_files(
            "user.bad_nana_log",
            br#"
[meta]
schema = 5
id = "user.bad_nana_log"
version = "1.0.0"

[components.nana_log.surface]
radius = 8
"#,
        );
        let errs = load(Arc::new(bad_log), SkinOrigin::Builtin, &(), "0.1.0").unwrap_err();
        assert!(errs.iter().any(|d| d.field == "components.nana_log"));
    }

    #[test]
    fn resolve_kit_style_preserves_slot_font_and_falls_back_to_standard_variant() {
        let mut ds = DesignSystem::default();
        ds.typography.heading.font = crate::manifest::FontRole::Name;
        ds.typography.heading.size = 22.0;

        let mut card = resolve_base_kit_component(&ds, KitComponent::NanaCard);
        card.variants.remove("accent");
        let resolved = resolve_kit_style(
            &ds,
            KitComponent::NanaCard,
            &card,
            Some("accent"),
            Some(KitDensity::Compact),
        );
        assert_eq!(resolved.surface.border_color, ThemeColor::Legacy(ColorRole::Accent));
        assert_eq!(resolved.heading.font, crate::manifest::FontRole::Name);
        assert_eq!(resolved.heading.size, 22.0);
        assert_eq!(resolved.padding, [9.0, 8.0, 9.0, 8.0]);
    }
}
