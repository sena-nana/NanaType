//! Skin Kit v1 contract, base-kit resolution, and compatibility validation.
//!
//! Skin Kit v1 defines the 12 medium-granularity UI components (`NanaFrame`
//! through `NanaCanvas`), density/variant patching, `[skin.kit]` imports, and
//! `[components.<snake_case_name>]` overrides in `skin.toml`.
//!
//! A skin ONLY provides a component when it explicitly defines
//! `[components.<name>]`, explicitly names it in `[skin.kit].import`, or
//! inherits it from a parent skin (`meta.base`). Missing components are NEVER
//! silently populated onto a skin.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::OnceLock;

use nanatype_model::Rgba8;
use nanatype_pkg::SkinDiagnostic;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::design_system::{
    DesignSystem, SurfaceSpec, TextRole, TextStyleSpec, ThemeColor, valid_role_id,
};
use crate::params::{ParamSpec, ParamType};
use crate::style::{
    Anchor, DecorLayer, DecorSpec, Edges, FileKind, Len, MotifPreset, ShadowSpec, ShapeSpec,
    check_decor, check_shape, in_range,
};

/// Current Skin Kit contract version.
pub const SKIN_KIT_VERSION: u32 = 1;

/// Canonical base-kit import source identifier.
pub const BASE_KIT_SOURCE: &str = "nanatype.base";
const COMPONENT_CATALOGUE_JSON: &str = include_str!("../component_catalogue.json");

/// Standard variant names supported across Skin Kit components.
pub const STANDARD_VARIANTS: [&str; 6] =
    ["default", "muted", "accent", "warning", "danger", "subtle"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum ComponentProfile {
    Window,
    Panel,
    Card,
    Badge,
    Progress,
    Divider,
    Avatar,
    Header,
    ListItem,
    Alert,
    Stat,
    Canvas,
}

impl ComponentProfile {
    const ALL: [Self; 12] = [
        Self::Window,
        Self::Panel,
        Self::Card,
        Self::Badge,
        Self::Progress,
        Self::Divider,
        Self::Avatar,
        Self::Header,
        Self::ListItem,
        Self::Alert,
        Self::Stat,
        Self::Canvas,
    ];

    fn as_str(self) -> &'static str {
        match self {
            Self::Window => "window",
            Self::Panel => "panel",
            Self::Card => "card",
            Self::Badge => "badge",
            Self::Progress => "progress",
            Self::Divider => "divider",
            Self::Avatar => "avatar",
            Self::Header => "header",
            Self::ListItem => "list_item",
            Self::Alert => "alert",
            Self::Stat => "stat",
            Self::Canvas => "canvas",
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
enum RecipeRadius {
    Number(f32),
    Token(String),
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
struct DecorRecipe {
    anchor: Option<Anchor>,
    offset: Option<[f32; 2]>,
    inset: Option<[f32; 4]>,
    size: Option<[Len; 2]>,
    color: Option<String>,
    border_color: Option<String>,
    border_width: f32,
    radius: Option<RecipeRadius>,
    opacity: f32,
    layer: DecorLayer,
    polygon: Vec<[f32; 2]>,
    motif: Option<String>,
    text: String,
    text_color: Option<String>,
    text_size: f32,
}

impl Default for DecorRecipe {
    fn default() -> Self {
        Self {
            anchor: None,
            offset: None,
            inset: None,
            size: None,
            color: None,
            border_color: None,
            border_width: 0.0,
            radius: None,
            opacity: 1.0,
            layer: DecorLayer::Above,
            polygon: Vec::new(),
            motif: None,
            text: String::new(),
            text_color: None,
            text_size: 16.0,
        }
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct SurfaceRecipe {
    color: Option<String>,
    border_color: Option<String>,
    border_width: Option<f32>,
    radius: Option<RecipeRadius>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct ProfileRecipe {
    decor_source: Option<String>,
    decor: Vec<DecorRecipe>,
    variant_decor: BTreeMap<String, Vec<DecorRecipe>>,
    variant_glyphs: BTreeMap<String, String>,
    surface: SurfaceRecipe,
    #[allow(dead_code)]
    preserve_existing: bool,
}

#[derive(Debug, Deserialize)]
struct ComponentCatalogueEntry {
    name: String,
    profile: ComponentProfile,
    #[serde(default)]
    variants: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct ComponentCatalogue {
    version: u32,
    profiles: BTreeMap<String, ProfileRecipe>,
    components: Vec<ComponentCatalogueEntry>,
}

fn validate_decor_recipes(field: &str, recipes: &[DecorRecipe]) -> Result<(), String> {
    if recipes.len() > 16 {
        return Err(format!("{field}: at most 16 decorations"));
    }
    for (index, recipe) in recipes.iter().enumerate() {
        let at = format!("{field}.{index}");
        for (name, color) in [
            ("color", recipe.color.as_deref()),
            ("border_color", recipe.border_color.as_deref()),
            ("text_color", recipe.text_color.as_deref()),
        ] {
            if color.is_some_and(|color| ThemeColor::parse(color).is_none()) {
                return Err(format!("{at}.{name}: invalid theme colour"));
            }
        }
        if let Some(motif) = recipe.motif.as_deref()
            && !matches!(motif, "$primary" | "$secondary" | "$tertiary")
        {
            return Err(format!("{at}.motif: unknown motif role `{motif}`"));
        }
        if let Some(RecipeRadius::Token(token)) = &recipe.radius
            && !matches!(token.as_str(), "radius_sm" | "radius_md" | "radius_lg")
        {
            return Err(format!("{at}.radius: unknown radius token `{token}`"));
        }
        if !(0.0..=1.0).contains(&recipe.opacity)
            || !recipe.border_width.is_finite()
            || recipe.border_width < 0.0
            || !recipe.text_size.is_finite()
            || recipe.text_size <= 0.0
        {
            return Err(format!("{at}: invalid opacity, border or text size"));
        }
        if !recipe.polygon.is_empty() && !(3..=8).contains(&recipe.polygon.len()) {
            return Err(format!("{at}.polygon: expected 3–8 points"));
        }
        if recipe.text.chars().count() > 8 {
            return Err(format!("{at}.text: at most 8 characters"));
        }
    }
    Ok(())
}

impl ComponentCatalogue {
    fn parse(raw: &str) -> Result<Self, String> {
        let catalogue: Self =
            serde_json::from_str(raw).map_err(|error| format!("component catalogue: {error}"))?;
        if catalogue.version != 2 {
            return Err(format!(
                "component catalogue: unsupported version {}",
                catalogue.version
            ));
        }
        for profile in ComponentProfile::ALL {
            let Some(recipe) = catalogue.profiles.get(profile.as_str()) else {
                return Err(format!(
                    "component catalogue: missing profile `{}`",
                    profile.as_str()
                ));
            };
            if let Some(source) = recipe.decor_source.as_deref()
                && !matches!(source, "primary" | "panel")
            {
                return Err(format!(
                    "component catalogue: profile `{}` has unknown decor source `{source}`",
                    profile.as_str()
                ));
            }
            if recipe.decor_source.is_none() && recipe.decor.is_empty() {
                return Err(format!(
                    "component catalogue: profile `{}` has no decoration recipe",
                    profile.as_str()
                ));
            }
            validate_decor_recipes(
                &format!("profiles.{}.decor", profile.as_str()),
                &recipe.decor,
            )?;
            for (name, color) in [
                ("color", recipe.surface.color.as_deref()),
                ("border_color", recipe.surface.border_color.as_deref()),
            ] {
                if color.is_some_and(|color| ThemeColor::parse(color).is_none()) {
                    return Err(format!(
                        "component catalogue: profile `{}` surface.{name} is invalid",
                        profile.as_str()
                    ));
                }
            }
            if recipe
                .surface
                .border_width
                .is_some_and(|width| !width.is_finite() || width < 0.0)
            {
                return Err(format!(
                    "component catalogue: profile `{}` surface.border_width is invalid",
                    profile.as_str()
                ));
            }
            if let Some(RecipeRadius::Token(token)) = &recipe.surface.radius
                && !matches!(token.as_str(), "radius_sm" | "radius_md" | "radius_lg")
            {
                return Err(format!(
                    "component catalogue: profile `{}` surface.radius token `{token}` is unknown",
                    profile.as_str()
                ));
            }
            for (variant, decor) in &recipe.variant_decor {
                if !valid_role_id(variant) {
                    return Err(format!(
                        "component catalogue: profile `{}` has invalid variant `{variant}`",
                        profile.as_str()
                    ));
                }
                validate_decor_recipes(
                    &format!("profiles.{}.variant_decor.{variant}", profile.as_str()),
                    decor,
                )?;
            }
            for (variant, glyph) in &recipe.variant_glyphs {
                if !valid_role_id(variant) || glyph.chars().count() > 8 {
                    return Err(format!(
                        "component catalogue: profile `{}` has invalid glyph variant `{variant}`",
                        profile.as_str()
                    ));
                }
            }
        }
        if catalogue.components.len() != KitComponent::ALL.len() {
            return Err(format!(
                "component catalogue: expected {} entries, found {}",
                KitComponent::ALL.len(),
                catalogue.components.len()
            ));
        }
        let mut seen = BTreeSet::new();
        for entry in &catalogue.components {
            let component = KitComponent::from_snake_case(&entry.name).ok_or_else(|| {
                format!("component catalogue: unknown component `{}`", entry.name)
            })?;
            if !seen.insert(component) {
                return Err(format!(
                    "component catalogue: duplicate component `{}`",
                    entry.name
                ));
            }
            let mut variants = BTreeSet::new();
            for variant in &entry.variants {
                if !valid_role_id(variant) || !variants.insert(variant.as_str()) {
                    return Err(format!(
                        "component catalogue: invalid or duplicate variant `{variant}` on `{}`",
                        entry.name
                    ));
                }
                let recipe = catalogue
                    .profiles
                    .get(entry.profile.as_str())
                    .expect("validated profile");
                if !recipe.variant_decor.contains_key(variant)
                    && !recipe.variant_glyphs.contains_key(variant)
                {
                    return Err(format!(
                        "component catalogue: variant `{variant}` on `{}` has no profile recipe",
                        entry.name
                    ));
                }
            }
        }
        if seen.len() != KitComponent::ALL.len() {
            return Err("component catalogue: components are incomplete".into());
        }
        Ok(catalogue)
    }

    fn entry(&self, component: KitComponent) -> &ComponentCatalogueEntry {
        self.components
            .iter()
            .find(|entry| entry.name == component.snake_case_name())
            .expect("validated component catalogue contains every KitComponent")
    }

    fn profile(&self, component: KitComponent) -> &ProfileRecipe {
        let entry = self.entry(component);
        self.profiles
            .get(entry.profile.as_str())
            .expect("validated component catalogue contains every profile")
    }
}

fn component_catalogue() -> &'static ComponentCatalogue {
    static CATALOGUE: OnceLock<ComponentCatalogue> = OnceLock::new();
    CATALOGUE.get_or_init(|| {
        ComponentCatalogue::parse(COMPONENT_CATALOGUE_JSON)
            .expect("embedded component catalogue must be valid")
    })
}

/// Locked set of 12 medium-granularity Skin Kit v1 components.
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
    // Specialized primitive
    NanaCanvas,
}

impl KitComponent {
    /// All 12 Skin Kit v1 components in canonical order.
    pub const ALL: [Self; 12] = [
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
        matches!(self, Self::NanaCanvas)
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
    pub padding: Option<Edges>,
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
    pub shadows: Option<Vec<ShadowSpec>>,
    /// Replaces the component's surface decoration list for this variant.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub decor: Option<Vec<DecorSpec>>,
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
    pub padding: Option<Edges>,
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
        for patch in self.variants.values() {
            for dec in patch.decor.iter().flatten() {
                if let Some(image) = &dec.image {
                    out.push((
                        "components.variant.decor.image",
                        image.as_str(),
                        FileKind::Image,
                    ));
                }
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
        for patch in self.variants.values() {
            for dec in patch.decor.iter().flatten() {
                if let Some(m) = &dec.shape.material {
                    refs.push(("components.variant.decor.material", m.as_str()));
                }
                if let Some(m) = &dec.shape.border_material {
                    refs.push(("components.variant.decor.border_material", m.as_str()));
                }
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
    if let Some(shadows) = &patch.shadows {
        out.surface.shape.shadows = shadows.clone();
    }
    if let Some(decor) = &patch.decor {
        out.surface.decor = decor.clone();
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
    pub padding: Edges,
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

/// Select the authored or universal base style for one component.
pub fn kit_component_base_style(
    ds: &DesignSystem,
    provided: &BTreeMap<KitComponent, KitComponentStyle>,
    component: KitComponent,
    force_universal: bool,
) -> KitComponentStyle {
    provided.get(&component).cloned().unwrap_or_else(|| {
        if force_universal {
            resolve_base_kit_component(ds, component)
        } else {
            KitComponentStyle::default()
        }
    })
}

/// Resolve one Skin Kit component against a prepared skin's provided styles,
/// including the shared `force_universal` fallback policy.
pub fn resolve_component_style(
    ds: &DesignSystem,
    provided: &BTreeMap<KitComponent, KitComponentStyle>,
    component: KitComponent,
    variant: Option<&str>,
    density: KitDensity,
    force_universal: bool,
) -> ResolvedKitStyle {
    let base = kit_component_base_style(ds, provided, component, force_universal);
    resolve_kit_style(ds, component, &base, variant, Some(density))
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
                color: Some(ThemeColor::Accent),
                border_color: Some(ThemeColor::Accent),
                heading_color: Some(ThemeColor::TextOnAccent),
                body_color: Some(ThemeColor::TextOnAccent),
                meta_color: Some(ThemeColor::TextOnAccent),
                ..KitVariantPatch::default()
            },
            KitComponent::NanaProgress => KitVariantPatch::default(),
            _ => KitVariantPatch {
                border_color: Some(ThemeColor::Accent),
                border_width: Some(1.5),
                ..KitVariantPatch::default()
            },
        },
        KitVariant::Warning => match component {
            KitComponent::NanaBadge => KitVariantPatch {
                color: Some(ThemeColor::Warning),
                border_color: Some(ThemeColor::Warning),
                body_color: Some(ThemeColor::Surface),
                meta_color: Some(ThemeColor::Surface),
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
                body_color: Some(ThemeColor::Surface),
                meta_color: Some(ThemeColor::Surface),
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

struct RecipeContext {
    primary: MotifPreset,
    secondary: MotifPreset,
    tertiary: MotifPreset,
    glyph: String,
}

fn secondary_motif(motif: MotifPreset) -> MotifPreset {
    match motif {
        MotifPreset::Blossom => MotifPreset::Petal,
        MotifPreset::Petal => MotifPreset::Blossom,
        MotifPreset::Sparkle => MotifPreset::Rays,
        MotifPreset::Rays => MotifPreset::Sparkle,
        MotifPreset::Circuit => MotifPreset::Orbit,
        MotifPreset::Orbit => MotifPreset::Circuit,
        MotifPreset::Moon => MotifPreset::Sparkle,
        MotifPreset::Paper => MotifPreset::Leaf,
        MotifPreset::Leaf => MotifPreset::Paper,
        MotifPreset::Flourish => MotifPreset::Moon,
        MotifPreset::Rose => MotifPreset::Flourish,
        MotifPreset::Lantern => MotifPreset::Sparkle,
        _ => MotifPreset::Sparkle,
    }
}

fn tertiary_motif(motif: MotifPreset) -> MotifPreset {
    match motif {
        MotifPreset::Blossom | MotifPreset::Petal => MotifPreset::Rays,
        MotifPreset::Sparkle | MotifPreset::Rays => MotifPreset::Blossom,
        MotifPreset::Circuit | MotifPreset::Orbit => MotifPreset::Rays,
        MotifPreset::Moon => MotifPreset::Petal,
        MotifPreset::Paper | MotifPreset::Leaf => MotifPreset::Blossom,
        MotifPreset::Flourish | MotifPreset::Rose => MotifPreset::Sparkle,
        MotifPreset::Lantern => MotifPreset::Rays,
        _ => MotifPreset::Sparkle,
    }
}

fn recipe_context(ds: &DesignSystem) -> RecipeContext {
    let primary = ds
        .all_surfaces()
        .flat_map(|(_, surface)| surface.decor.iter())
        .find_map(|decor| decor.motif)
        .unwrap_or(MotifPreset::Sparkle);
    let glyph = ds
        .all_surfaces()
        .flat_map(|(_, surface)| surface.decor.iter())
        .map(|decor| decor.text.as_str())
        .find(|text| !text.is_empty())
        .unwrap_or("◆")
        .to_owned();
    RecipeContext {
        primary,
        secondary: secondary_motif(primary),
        tertiary: tertiary_motif(primary),
        glyph,
    }
}

fn materialize_decor(
    recipes: &[DecorRecipe],
    ds: &DesignSystem,
    context: &RecipeContext,
) -> Vec<DecorSpec> {
    recipes
        .iter()
        .map(|recipe| {
            let radius = match &recipe.radius {
                Some(RecipeRadius::Number(value)) => *value,
                Some(RecipeRadius::Token(token)) => match token.as_str() {
                    "radius_sm" => ds.spacing.radius_sm,
                    "radius_md" => ds.spacing.radius_md,
                    "radius_lg" => ds.spacing.radius_lg,
                    _ => 0.0,
                },
                None => 0.0,
            };
            let motif = recipe.motif.as_deref().map(|token| match token {
                "$primary" => context.primary,
                "$secondary" => context.secondary,
                "$tertiary" => context.tertiary,
                _ => context.primary,
            });
            let text = if recipe.text == "$glyph" {
                context.glyph.clone()
            } else {
                recipe.text.clone()
            };
            DecorSpec {
                anchor: recipe.anchor.unwrap_or(Anchor::TopLeft),
                offset: recipe.offset.unwrap_or([0.0, 0.0]),
                inset: recipe
                    .inset
                    .map(|edges| Edges::trbl(edges[0], edges[1], edges[2], edges[3])),
                size: recipe.size.unwrap_or([Len::Px(16.0), Len::Px(16.0)]),
                color: recipe.color.as_deref().and_then(ThemeColor::parse),
                border_color: recipe.border_color.as_deref().and_then(ThemeColor::parse),
                border_width: recipe.border_width,
                radius,
                opacity: recipe.opacity,
                layer: recipe.layer,
                polygon: recipe.polygon.clone(),
                motif,
                text,
                text_color: recipe
                    .text_color
                    .as_deref()
                    .and_then(ThemeColor::parse)
                    .unwrap_or(ThemeColor::Text),
                text_size: recipe.text_size,
                ..DecorSpec::default()
            }
        })
        .collect()
}

fn profile_decor(profile: &ProfileRecipe, ds: &DesignSystem) -> Vec<DecorSpec> {
    if let Some(source) = profile.decor_source.as_deref() {
        let inherited = match source {
            "primary" => ds.surfaces.primary.decor.clone(),
            "panel" => ds.surfaces.panel.decor.clone(),
            _ => Vec::new(),
        };
        if !inherited.is_empty() {
            return inherited;
        }
    }
    materialize_decor(&profile.decor, ds, &recipe_context(ds))
}

fn variant_decor(
    profile: &ProfileRecipe,
    base_decor: &[DecorSpec],
    variant: &str,
    ds: &DesignSystem,
) -> Option<Vec<DecorSpec>> {
    if let Some(recipe) = profile.variant_decor.get(variant) {
        return Some(materialize_decor(recipe, ds, &recipe_context(ds)));
    }
    let glyph = profile.variant_glyphs.get(variant)?;
    let mut decor = base_decor.to_vec();
    if let Some(item) = decor
        .iter_mut()
        .find(|item| item.anchor == Anchor::Top && !item.text.is_empty())
    {
        item.text = glyph.clone();
    }
    Some(decor)
}

fn standard_densities() -> BTreeMap<KitDensity, KitDensityPatch> {
    KitDensity::ALL
        .into_iter()
        .map(|density| (density, standard_density_patch(density)))
        .collect()
}

fn with_fallback_decor(mut surface: SurfaceSpec, decor: &[DecorSpec]) -> SurfaceSpec {
    if surface.decor.is_empty() {
        surface.decor = decor.to_vec();
    }
    surface
}

fn with_distinct_component_decor(mut surface: SurfaceSpec, decor: &[DecorSpec]) -> SurfaceSpec {
    surface.decor.clear();
    with_fallback_decor(surface, decor)
}

/// Derive a canonical base-kit [`KitComponentStyle`] for `component` from `ds`.
///
/// Note: This is an explicit resolver used when `[skin.kit].import` or
/// `[components.<name>]` resolves against `nanatype.base`. It is NEVER
/// silently populated onto skins that did not declare or inherit the component.
pub fn resolve_base_kit_component(ds: &DesignSystem, component: KitComponent) -> KitComponentStyle {
    let catalogue = component_catalogue();
    let entry = catalogue.entry(component);
    let profile = catalogue.profile(component);
    let base_decor = profile_decor(profile, ds);
    let mut variants = standard_variants_for(component);
    for variant in &entry.variants {
        if let Some(decor) = variant_decor(profile, &base_decor, variant, ds) {
            variants.entry(variant.clone()).or_default().decor = Some(decor);
        }
    }
    let density = standard_densities();

    let mut style = match entry.profile {
        ComponentProfile::Window => KitComponentStyle {
            surface: with_fallback_decor(ds.surfaces.primary.clone(), &base_decor),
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
        ComponentProfile::Panel => KitComponentStyle {
            surface: with_fallback_decor(ds.surfaces.panel.clone(), &base_decor),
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
        ComponentProfile::Card => KitComponentStyle {
            surface: with_fallback_decor(ds.surfaces.card.clone(), &base_decor),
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
        ComponentProfile::Badge => KitComponentStyle {
            surface: with_fallback_decor(ds.surfaces.pill.clone(), &base_decor),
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
        ComponentProfile::Progress => KitComponentStyle {
            surface: with_fallback_decor(ds.surfaces.track.clone(), &base_decor),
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
        ComponentProfile::Divider => KitComponentStyle {
            surface: with_fallback_decor(
                SurfaceSpec {
                    color: ThemeColor::Border,
                    border_color: ThemeColor::Rgba(Rgba8::TRANSPARENT),
                    border_width: 0.0,
                    radius: 0.0,
                    padding: Edges::ZERO,
                    ..SurfaceSpec::default()
                },
                &base_decor,
            ),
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
        ComponentProfile::Avatar => KitComponentStyle {
            surface: with_fallback_decor(
                SurfaceSpec {
                    color: ThemeColor::SurfaceSubtle,
                    border_color: ThemeColor::Accent,
                    border_width: 1.5,
                    radius: 999.0,
                    padding: Edges::ZERO,
                    ..SurfaceSpec::default()
                },
                &base_decor,
            ),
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
        ComponentProfile::Header => {
            let padding = Edges::ltrb(0.0, ds.spacing.xs, 0.0, ds.spacing.sm);
            KitComponentStyle {
                surface: with_fallback_decor(
                    SurfaceSpec {
                        color: ThemeColor::Rgba(Rgba8::TRANSPARENT),
                        border_color: ThemeColor::Border,
                        border_width: 0.0,
                        radius: 0.0,
                        padding,
                        ..SurfaceSpec::default()
                    },
                    &base_decor,
                ),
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
        ComponentProfile::ListItem => {
            let hx = ds.spacing.md.clamp(10.0, 14.0);
            let padding = Edges::vh(ds.spacing.sm, hx);
            KitComponentStyle {
                surface: with_distinct_component_decor(
                    SurfaceSpec {
                        radius: ds.spacing.radius_sm,
                        padding,
                        ..ds.surfaces.card.clone()
                    },
                    &base_decor,
                ),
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
        ComponentProfile::Alert => {
            let hx = ds.spacing.md.clamp(10.0, 14.0);
            let padding = Edges::vh(ds.spacing.sm, hx);
            KitComponentStyle {
                surface: with_distinct_component_decor(
                    SurfaceSpec {
                        color: ThemeColor::SurfaceAlt,
                        border_color: ThemeColor::Accent,
                        border_width: 1.5,
                        radius: ds.spacing.radius_md,
                        padding,
                        ..ds.surfaces.card.clone()
                    },
                    &base_decor,
                ),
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
        ComponentProfile::Stat => KitComponentStyle {
            surface: with_distinct_component_decor(ds.surfaces.card.clone(), &base_decor),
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
        ComponentProfile::Canvas => KitComponentStyle {
            surface: with_fallback_decor(
                SurfaceSpec {
                    color: ThemeColor::SurfaceSubtle,
                    border_color: ThemeColor::Border,
                    border_width: 0.0,
                    radius: ds.spacing.radius_sm,
                    padding: Edges::ZERO,
                    ..SurfaceSpec::default()
                },
                &base_decor,
            ),
            heading: None,
            body: None,
            meta: Some(KitTextSlot::from_role(TextRole::Meta)),
            layout: KitLayoutHints {
                padding: Some(Edges::ZERO),
                gap: Some(0.0),
                ..KitLayoutHints::default()
            },
            variants,
            density,
        },
    };
    if let Some(color) = profile.surface.color.as_deref().and_then(ThemeColor::parse) {
        style.surface.color = color;
    }
    if let Some(color) = profile
        .surface
        .border_color
        .as_deref()
        .and_then(ThemeColor::parse)
    {
        style.surface.border_color = color;
    }
    if let Some(width) = profile.surface.border_width {
        style.surface.border_width = width;
    }
    if let Some(radius) = &profile.surface.radius {
        style.surface.radius = match radius {
            RecipeRadius::Number(value) => *value,
            RecipeRadius::Token(token) => match token.as_str() {
                "radius_sm" => ds.spacing.radius_sm,
                "radius_md" => ds.spacing.radius_md,
                "radius_lg" => ds.spacing.radius_lg,
                _ => style.surface.radius,
            },
        };
    }
    style
}

/// Resolve all 12 base-kit component styles from `ds`.
pub fn all_base_kit_components(ds: &DesignSystem) -> BTreeMap<KitComponent, KitComponentStyle> {
    KitComponent::ALL
        .into_iter()
        .map(|component| (component, resolve_base_kit_component(ds, component)))
        .collect()
}

/// Strictly verify whether a skin's Skin Kit configuration and provided
/// components satisfy all Skin Kit components used by a template.
///
/// Enforces strict zero-fallback compatibility: any used component missing from
/// `provided_components` sets `compatible = false`.
pub fn check_kit_compatibility(
    skin_kit_version: Option<u32>,
    provided_components: &BTreeMap<KitComponent, KitComponentStyle>,
    used_components: &[KitComponent],
) -> SkinTemplateCompat {
    let mut reasons = Vec::new();
    let mut kit_version_mismatch = None;

    if let Some(version) = skin_kit_version
        && version != SKIN_KIT_VERSION
    {
        kit_version_mismatch = Some((version, SKIN_KIT_VERSION));
        reasons.push(format!(
            "skin kit version {version} does not match supported version {SKIN_KIT_VERSION}"
        ));
    }

    let unique_used: BTreeSet<KitComponent> = used_components.iter().copied().collect();
    let mut missing_components = Vec::new();
    for component in unique_used {
        if !provided_components.contains_key(&component) {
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

/// Validate a resolved [`KitComponentStyle`] and emit diagnostics for invalid values.
pub fn validate_component_style(
    component: KitComponent,
    style: &KitComponentStyle,
    out: &mut Vec<SkinDiagnostic>,
) {
    let prefix = format!("components.{}", component.snake_case_name());
    let surf_prefix = format!("{prefix}.surface");

    if !style.surface.padding.all_in_range(0.0, 1024.0) {
        out.push(SkinDiagnostic::error(
            format!("{surf_prefix}.padding"),
            "must be 0–1024",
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
    if l.padding.is_some_and(|p| !p.all_in_range(0.0, 1024.0)) {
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
        if let Some(decor) = &patch.decor {
            check_decor(&format!("{vp}.decor"), decor, out);
        }
    }

    for (density, patch) in &style.density {
        let dp = format!("{prefix}.density.{}", density.as_str());
        if patch.padding.is_some_and(|p| !p.all_in_range(0.0, 1024.0)) {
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

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::params::EnumOption;

    #[test]
    fn kit_component_tags_roundtrip_all_12() {
        assert_eq!(KitComponent::ALL.len(), 12);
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
        assert_eq!(KitComponent::parse("nana_dialogue"), None);
        assert_eq!(KitComponent::parse("nana_log"), None);
    }

    #[test]
    fn component_catalogue_matches_kit_enum_order_and_profiles() {
        let catalogue =
            ComponentCatalogue::parse(COMPONENT_CATALOGUE_JSON).expect("embedded catalogue");
        let names: Vec<_> = catalogue
            .components
            .iter()
            .map(|entry| KitComponent::from_snake_case(&entry.name).unwrap())
            .collect();
        assert_eq!(names, KitComponent::ALL);
        assert_eq!(
            catalogue.entry(KitComponent::NanaProgress).profile,
            ComponentProfile::Progress
        );
        assert_eq!(
            catalogue.entry(KitComponent::NanaAlert).variants,
            ["warning", "danger"]
        );
    }

    #[test]
    fn base_kit_resolves_all_12_and_applies_variant_and_density_safely() {
        let ds = DesignSystem::default();
        let all = all_base_kit_components(&ds);
        assert_eq!(all.len(), 12);
        for (component, style) in &all {
            assert!(
                !style.surface.decor.is_empty(),
                "{} needs a component-specific base decoration",
                component.snake_case_name()
            );
        }

        let card = resolve_base_kit_component(&ds, KitComponent::NanaCard);
        assert!(
            card.variants["accent"].decor.is_some(),
            "catalogue variant decor must reach the Rust base style"
        );
        for v in STANDARD_VARIANTS {
            assert!(
                card.variants.contains_key(v),
                "missing standard variant {v}"
            );
        }
        let accent = resolve_kit_style(
            &ds,
            KitComponent::NanaCard,
            &card,
            Some("accent"),
            Some(KitDensity::Compact),
        );
        assert_eq!(accent.surface.border_color, ThemeColor::Accent);
        assert_eq!(accent.surface.color, card.surface.color);
        assert_eq!(
            accent.surface.padding,
            card.surface.padding.map(|p| (p * 0.75).max(2.0).round())
        );
        // Density must not invent or override caller width/height bounds.
        assert_eq!(accent.min_width, card.layout.min_width);
        assert_eq!(accent.max_width, card.layout.max_width);
        assert_eq!(accent.min_height, card.layout.min_height);
        assert_eq!(accent.max_height, card.layout.max_height);

        let badge = resolve_base_kit_component(&ds, KitComponent::NanaBadge);
        assert!(badge.variants["warning"].decor.is_some());
        let badge_accent =
            resolve_kit_style(&ds, KitComponent::NanaBadge, &badge, Some("accent"), None);
        assert_eq!(badge_accent.surface.color, ThemeColor::Accent);
        assert_eq!(badge_accent.body.color, ThemeColor::TextOnAccent);

        let progress = resolve_base_kit_component(&ds, KitComponent::NanaProgress);
        let progress_accent = resolve_kit_style(
            &ds,
            KitComponent::NanaProgress,
            &progress,
            Some("accent"),
            None,
        );
        assert_ne!(progress_accent.surface.color, ThemeColor::Accent);

        let list_item = resolve_base_kit_component(&ds, KitComponent::NanaListItem);
        assert_eq!(list_item.surface.color, ThemeColor::SurfaceAlt);
        assert!(list_item.surface.padding.left >= list_item.surface.padding.top);
        let alert = resolve_base_kit_component(&ds, KitComponent::NanaAlert);
        assert!(alert.surface.padding.left >= alert.surface.padding.top);

        let mut decorated_card = card.clone();
        let variant_decor = profile_decor(
            component_catalogue()
                .profiles
                .get("stat")
                .expect("stat profile"),
            &ds,
        );
        decorated_card.variants.get_mut("accent").unwrap().decor = Some(variant_decor.clone());
        let accent_card = resolve_kit_style(
            &ds,
            KitComponent::NanaCard,
            &decorated_card,
            Some("accent"),
            None,
        );
        assert_eq!(accent_card.surface.decor, variant_decor);
    }

    #[test]
    fn compat_reports_kit_version_mismatch() {
        let mut provided_components = BTreeMap::new();
        provided_components.insert(
            KitComponent::NanaCard,
            resolve_base_kit_component(&DesignSystem::default(), KitComponent::NanaCard),
        );
        let compat =
            check_kit_compatibility(Some(99), &provided_components, &[KitComponent::NanaCard]);
        assert!(!compat.compatible);
        assert_eq!(compat.kit_version_mismatch, Some((99, SKIN_KIT_VERSION)));
        assert!(compat.missing_components.is_empty());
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
}
