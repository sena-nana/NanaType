//! Skin Kit v1: the 12 components a scene template may use, their variants and
//! densities, and what a skin has to declare to draw them.
//!
//! A component's look lives in the skin's `skin.ntcss`. A skin provides a
//! component when its stylesheet, or that of an ancestor, has a rule for it;
//! a missing one is never filled in silently.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use nanatype_model::Rgba8;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::design_system::{DesignSystem, SurfaceSpec, TextStyleSpec, ThemeColor};
use crate::params::{ParamSpec, ParamType};
use crate::style::Edges;

/// Current Skin Kit contract version.
pub const SKIN_KIT_VERSION: u32 = 1;

/// Standard variant names supported across Skin Kit components.
pub const STANDARD_VARIANTS: [&str; 6] =
    ["default", "muted", "accent", "warning", "danger", "subtle"];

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

    /// Canonical CSS type selector for this component.
    pub const fn css_tag_name(self) -> &'static str {
        match self {
            Self::NanaFrame => "nana-frame",
            Self::NanaPanel => "nana-panel",
            Self::NanaCard => "nana-card",
            Self::NanaBadge => "nana-badge",
            Self::NanaProgress => "nana-progress",
            Self::NanaDivider => "nana-divider",
            Self::NanaAvatar => "nana-avatar",
            Self::NanaHeader => "nana-header",
            Self::NanaListItem => "nana-list-item",
            Self::NanaAlert => "nana-alert",
            Self::NanaStat => "nana-stat",
            Self::NanaCanvas => "nana-canvas",
        }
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

/// A Skin Kit component as it is drawn, once its stylesheet rules are applied.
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

impl ResolvedKitStyle {
    /// The component before any stylesheet rule: no paint, no spacing, and the
    /// design system's text roles.
    pub fn unstyled(ds: &DesignSystem) -> Self {
        let transparent = ThemeColor::Rgba(Rgba8::rgba(0, 0, 0, 0));
        Self {
            surface: SurfaceSpec {
                color: transparent,
                border_color: transparent,
                border_width: 0.0,
                radius: 0.0,
                padding: Edges::ZERO,
                ..SurfaceSpec::default()
            },
            heading: ds.typography.heading.clone(),
            body: ds.typography.body.clone(),
            meta: ds.typography.meta.clone(),
            padding: Edges::ZERO,
            gap: 0.0,
            item_gap: 0.0,
            min_width: None,
            max_width: None,
            min_height: None,
            max_height: None,
        }
    }
}

/// Result of strict Skin Kit compatibility verification between a [`Skin`] and a template.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SkinTemplateCompat {
    pub compatible: bool,
    pub missing_components: Vec<KitComponent>,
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
