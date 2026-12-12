//! Skin Kit v1 host authoritative renderers.
//!
//! Renders the 13 medium-granularity Skin Kit v1 components using the active
//! skin's [`DesignSystem`], [`Surface`], and [`apply_text_style`] primitives,
//! reusing host [`dialogue`], [`avatar`], and [`shader_effects`] helpers.
//!
//! All types mirror `nanatype_theme::skin_kit` (`SKIN_KIT_VERSION = 1`) so Wave 2
//! integration can bind [`nanatype_theme::KitComponentStyle`] directly.

use std::collections::{BTreeMap, HashMap};
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use nana_ui::runtime::view::{AnyView, IntoView, widget};
use nana_ui::runtime::{
    BoxPaint, LayoutBox, NodeStyle, PaintContext, PaintPath, Painter, Stack, Text,
};
use nana_ui_core::{
    AlignSpec, BackgroundImage, BackgroundImageFit, JustifySpec, LayoutStyle, LengthSpec,
    OverflowSpec, PointerEventsSpec, PositionSpec, WhiteSpaceSpec,
};
use nanatype_model::Rgba8;
use nanatype_plugins::DrawCommand;
use nanatype_theme::{
    ColorRole, DecorLayer, DesignSystem, NodeLayout, ProgressVariant, SizeSpec, Skin, SurfaceRole,
    SurfaceSpec, TextAlign, TextRole, TextStyleSpec, ThemeColor,
};

use super::super::avatar::{asset_avatar, reactive_picture};
use super::super::dialogue::{self, DialogueScope, Source as DialogueSource};
use super::super::shader_effects;
use super::super::surface::{Surface, apply_text_style};
use super::super::{Stage, c, tnum};
use super::renderer::{RingPainter, apply_node_layout};

pub const SKIN_KIT_VERSION: u32 = 1;

pub const STANDARD_VARIANTS: [&str; 6] =
    ["default", "muted", "accent", "warning", "danger", "subtle"];

/// The 13 medium-granularity Skin Kit v1 components.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum KitComponent {
    NanaFrame,
    NanaPanel,
    NanaCard,
    NanaBadge,
    NanaProgress,
    NanaDivider,
    NanaAvatar,
    NanaHeader,
    NanaListItem,
    NanaAlert,
    NanaStat,
    NanaDialogue,
    NanaCanvas,
}

impl KitComponent {
    pub const ALL: [Self; 13] = [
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
        Self::NanaCanvas,
    ];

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
            Self::NanaCanvas => "NanaCanvas",
        }
    }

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
            Self::NanaCanvas => "nana_canvas",
        }
    }

    pub fn from_pascal_case(raw: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|c| c.pascal_case_name() == raw.trim())
    }

    pub fn from_snake_case(raw: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|c| c.snake_case_name() == raw.trim())
    }

    pub fn parse(raw: &str) -> Option<Self> {
        Self::from_pascal_case(raw).or_else(|| Self::from_snake_case(raw))
    }
}

/// Density preset for Skin Kit components. Adjusts spacing/padding safely
/// without ever overriding caller-specified `width` or `height`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum KitDensity {
    Compact,
    #[default]
    Normal,
    Roomy,
}

impl KitDensity {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "compact" => Some(Self::Compact),
            "normal" => Some(Self::Normal),
            "roomy" => Some(Self::Roomy),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Compact => "compact",
            Self::Normal => "normal",
            Self::Roomy => "roomy",
        }
    }

    pub const fn padding_scale(self) -> f32 {
        match self {
            Self::Compact => 0.72,
            Self::Normal => 1.0,
            Self::Roomy => 1.30,
        }
    }

    pub const fn spacing_scale(self) -> f32 {
        match self {
            Self::Compact => 0.75,
            Self::Normal => 1.0,
            Self::Roomy => 1.25,
        }
    }

    pub fn scale_padding(self, pad: [f32; 4]) -> [f32; 4] {
        let s = self.padding_scale();
        pad.map(|p| if p > 0.0 { (p * s).max(2.0).round() } else { 0.0 })
    }

    pub fn scale_gap(self, gap: f32) -> f32 {
        if gap > 0.0 {
            (gap * self.spacing_scale()).max(2.0).round()
        } else {
            0.0
        }
    }
}

/// Standard Skin Kit semantic variants.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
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
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "default" => Some(Self::Default),
            "muted" => Some(Self::Muted),
            "accent" => Some(Self::Accent),
            "warning" => Some(Self::Warning),
            "danger" => Some(Self::Danger),
            "subtle" => Some(Self::Subtle),
            _ => None,
        }
    }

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
}

/// Typography slot assignment for a Skin Kit component.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct KitTextSlot {
    pub role: Option<TextRole>,
    pub style: Option<TextStyleSpec>,
}

impl KitTextSlot {
    pub fn role(role: TextRole) -> Self {
        Self {
            role: Some(role),
            style: None,
        }
    }

    pub fn resolve(&self, ds: &DesignSystem, fallback: TextRole) -> TextStyleSpec {
        if let Some(style) = &self.style {
            return style.clone();
        }
        let role = self.role.as_ref().unwrap_or(&fallback);
        ds.resolve_text_style(role).cloned().unwrap_or_default()
    }
}

/// Layout hints for a Skin Kit component; never overrides explicit caller `width`/`height`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct KitLayoutHints {
    pub min_width: Option<f32>,
    pub max_width: Option<f32>,
    pub min_height: Option<f32>,
    pub max_height: Option<f32>,
    pub padding: Option<[f32; 4]>,
    pub gap: Option<f32>,
    pub item_gap: Option<f32>,
}

/// Per-variant token adjustments for a Skin Kit component.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct KitVariantPatch {
    pub color: Option<ThemeColor>,
    pub border_color: Option<ThemeColor>,
    pub border_width: Option<f32>,
    pub text_color: Option<ThemeColor>,
}

/// Per-density spacing/padding adjustments for a Skin Kit component.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct KitDensityPatch {
    pub padding: Option<[f32; 4]>,
    pub padding_scale: Option<f32>,
    pub gap: Option<f32>,
    pub item_gap: Option<f32>,
    pub spacing_scale: Option<f32>,
}

/// Style contract for one Skin Kit component (ready to bind `nanatype_theme::KitComponentStyle`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct KitComponentStyle {
    pub surface: SurfaceSpec,
    pub heading: Option<KitTextSlot>,
    pub body: Option<KitTextSlot>,
    pub meta: Option<KitTextSlot>,
    pub layout: KitLayoutHints,
    pub variants: BTreeMap<String, KitVariantPatch>,
    pub density: BTreeMap<KitDensity, KitDensityPatch>,
}

/// Resolved visual tokens for rendering a Skin Kit component instance.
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

impl KitComponentStyle {
    /// Resolve base Skin Kit style tokens for `component` from `DesignSystem`.
    pub fn default_for(ds: &DesignSystem, component: KitComponent) -> Self {
        let sp = &ds.spacing;
        let surf = |role: SurfaceRole| ds.resolve_surface(&role).cloned().unwrap_or_default();
        match component {
            KitComponent::NanaFrame => Self {
                surface: surf(SurfaceRole::Primary),
                heading: Some(KitTextSlot::role(TextRole::Heading)),
                body: Some(KitTextSlot::role(TextRole::Body)),
                meta: Some(KitTextSlot::role(TextRole::Meta)),
                layout: KitLayoutHints {
                    gap: Some(sp.md),
                    item_gap: Some(sp.sm),
                    ..Default::default()
                },
                ..Default::default()
            },
            KitComponent::NanaPanel => Self {
                surface: surf(SurfaceRole::Panel),
                heading: Some(KitTextSlot::role(TextRole::Heading)),
                body: Some(KitTextSlot::role(TextRole::Body)),
                meta: Some(KitTextSlot::role(TextRole::Caption)),
                layout: KitLayoutHints {
                    gap: Some(sp.md),
                    item_gap: Some(sp.sm),
                    ..Default::default()
                },
                ..Default::default()
            },
            KitComponent::NanaCard => Self {
                surface: surf(SurfaceRole::Card),
                heading: Some(KitTextSlot::role(TextRole::Heading)),
                body: Some(KitTextSlot::role(TextRole::Body)),
                meta: Some(KitTextSlot::role(TextRole::Caption)),
                layout: KitLayoutHints {
                    gap: Some(sp.sm),
                    item_gap: Some(sp.xs),
                    ..Default::default()
                },
                ..Default::default()
            },
            KitComponent::NanaBadge => Self {
                surface: surf(SurfaceRole::Pill),
                heading: Some(KitTextSlot::role(TextRole::Caption)),
                body: Some(KitTextSlot::role(TextRole::Caption)),
                meta: Some(KitTextSlot::role(TextRole::Meta)),
                layout: KitLayoutHints {
                    padding: Some([sp.sm, sp.xs, sp.sm, sp.xs]),
                    gap: Some(sp.xs),
                    item_gap: Some(sp.xs),
                    ..Default::default()
                },
                ..Default::default()
            },
            KitComponent::NanaProgress => Self {
                surface: surf(SurfaceRole::Track),
                heading: Some(KitTextSlot::role(TextRole::Caption)),
                body: Some(KitTextSlot::role(TextRole::Meta)),
                meta: Some(KitTextSlot::role(TextRole::Meta)),
                layout: KitLayoutHints {
                    padding: Some([0.0; 4]),
                    gap: Some(sp.xs),
                    item_gap: Some(sp.xs),
                    min_height: Some(6.0),
                    ..Default::default()
                },
                ..Default::default()
            },
            KitComponent::NanaDivider => Self {
                surface: SurfaceSpec {
                    color: ThemeColor::Legacy(ColorRole::Border),
                    border_width: 0.0,
                    radius: 0.0,
                    padding: [0.0; 4],
                    ..Default::default()
                },
                layout: KitLayoutHints {
                    padding: Some([0.0; 4]),
                    gap: Some(sp.sm),
                    item_gap: Some(0.0),
                    ..Default::default()
                },
                ..Default::default()
            },
            KitComponent::NanaAvatar => Self {
                surface: SurfaceSpec {
                    color: ThemeColor::Legacy(ColorRole::Accent),
                    border_color: ThemeColor::Legacy(ColorRole::Border),
                    border_width: 0.0,
                    radius: 999.0,
                    padding: [0.0; 4],
                    ..Default::default()
                },
                heading: Some(KitTextSlot::role(TextRole::Heading)),
                body: Some(KitTextSlot::role(TextRole::Body)),
                meta: Some(KitTextSlot::role(TextRole::Meta)),
                layout: KitLayoutHints {
                    padding: Some([0.0; 4]),
                    gap: Some(0.0),
                    item_gap: Some(0.0),
                    ..Default::default()
                },
                ..Default::default()
            },
            KitComponent::NanaHeader => Self {
                surface: SurfaceSpec {
                    color: ThemeColor::Rgba(Rgba8::rgba(0, 0, 0, 0)),
                    border_color: ThemeColor::Legacy(ColorRole::Border),
                    border_width: 0.0,
                    radius: 0.0,
                    padding: [0.0, 0.0, 0.0, sp.xs],
                    ..Default::default()
                },
                heading: Some(KitTextSlot::role(TextRole::Heading)),
                body: Some(KitTextSlot::role(TextRole::Caption)),
                meta: Some(KitTextSlot::role(TextRole::Meta)),
                layout: KitLayoutHints {
                    gap: Some(sp.sm),
                    item_gap: Some(sp.xs),
                    ..Default::default()
                },
                ..Default::default()
            },
            KitComponent::NanaListItem => Self {
                surface: SurfaceSpec {
                    color: ThemeColor::SurfaceAlt,
                    border_color: ThemeColor::Legacy(ColorRole::Border),
                    border_width: 0.0,
                    radius: sp.radius_sm,
                    padding: [sp.md, sp.sm, sp.md, sp.sm],
                    ..Default::default()
                },
                heading: Some(KitTextSlot::role(TextRole::Body)),
                body: Some(KitTextSlot::role(TextRole::Caption)),
                meta: Some(KitTextSlot::role(TextRole::Meta)),
                layout: KitLayoutHints {
                    gap: Some(sp.sm),
                    item_gap: Some(sp.xs),
                    ..Default::default()
                },
                ..Default::default()
            },
            KitComponent::NanaAlert => Self {
                surface: SurfaceSpec {
                    color: ThemeColor::SurfaceAlt,
                    border_color: ThemeColor::Legacy(ColorRole::Accent),
                    border_width: 1.0,
                    radius: sp.radius_md,
                    padding: [sp.md, sp.sm, sp.md, sp.sm],
                    ..Default::default()
                },
                heading: Some(KitTextSlot::role(TextRole::Heading)),
                body: Some(KitTextSlot::role(TextRole::Body)),
                meta: Some(KitTextSlot::role(TextRole::Meta)),
                layout: KitLayoutHints {
                    gap: Some(sp.sm),
                    item_gap: Some(sp.xs),
                    ..Default::default()
                },
                ..Default::default()
            },
            KitComponent::NanaStat => Self {
                surface: surf(SurfaceRole::Card),
                heading: Some(KitTextSlot::role(TextRole::Heading)),
                body: Some(KitTextSlot::role(TextRole::Body)),
                meta: Some(KitTextSlot::role(TextRole::Meta)),
                layout: KitLayoutHints {
                    gap: Some(sp.xs),
                    item_gap: Some(sp.xs),
                    ..Default::default()
                },
                ..Default::default()
            },
            KitComponent::NanaDialogue => Self {
                surface: surf(SurfaceRole::Primary),
                heading: Some(KitTextSlot::role(TextRole::Heading)),
                body: Some(KitTextSlot::role(TextRole::Body)),
                meta: Some(KitTextSlot::role(TextRole::Meta)),
                layout: KitLayoutHints {
                    gap: Some(sp.sm),
                    item_gap: Some(sp.xs),
                    ..Default::default()
                },
                ..Default::default()
            },
            KitComponent::NanaCanvas => Self {
                surface: SurfaceSpec {
                    color: ThemeColor::Rgba(Rgba8::rgba(0, 0, 0, 0)),
                    border_width: 0.0,
                    radius: sp.radius_sm,
                    padding: [0.0; 4],
                    ..Default::default()
                },
                layout: KitLayoutHints {
                    padding: Some([0.0; 4]),
                    gap: Some(0.0),
                    item_gap: Some(0.0),
                    ..Default::default()
                },
                ..Default::default()
            },
        }
    }

    /// Resolve surface, typography, padding, and spacing for `density` and `variant`.
    pub fn resolve(
        &self,
        ds: &DesignSystem,
        component: KitComponent,
        density: KitDensity,
        variant: Option<&str>,
    ) -> ResolvedKitStyle {
        let mut surface = self.surface.clone();
        let mut heading = self
            .heading
            .as_ref()
            .map_or_else(|| ds.typography.heading.clone(), |s| s.resolve(ds, TextRole::Heading));
        let mut body = self
            .body
            .as_ref()
            .map_or_else(|| ds.typography.body.clone(), |s| s.resolve(ds, TextRole::Body));
        let mut meta = self
            .meta
            .as_ref()
            .map_or_else(|| ds.typography.meta.clone(), |s| s.resolve(ds, TextRole::Meta));

        if let Some(v_name) = variant.map(str::trim).filter(|s| !s.is_empty()) {
            if let Some(patch) = self.variants.get(v_name) {
                apply_variant_patch(&mut surface, &mut heading, &mut body, &mut meta, patch);
            } else if let Some(std_var) = KitVariant::parse(v_name) {
                apply_standard_variant(component, std_var, &mut surface, &mut heading, &mut body, &mut meta);
            }
        }

        let base_pad = self.layout.padding.unwrap_or(surface.padding);
        let base_gap = self.layout.gap.unwrap_or(ds.spacing.sm);
        let base_item_gap = self.layout.item_gap.unwrap_or(ds.spacing.xs);

        let (padding, gap, item_gap) = if let Some(patch) = self.density.get(&density) {
            let p_scale = patch.padding_scale.unwrap_or_else(|| density.padding_scale());
            let s_scale = patch.spacing_scale.unwrap_or_else(|| density.spacing_scale());
            let pad = patch.padding.unwrap_or_else(|| {
                base_pad.map(|p| if p > 0.0 { (p * p_scale).max(2.0).round() } else { 0.0 })
            });
            let g = patch.gap.unwrap_or_else(|| {
                if base_gap > 0.0 { (base_gap * s_scale).max(2.0).round() } else { 0.0 }
            });
            let ig = patch.item_gap.unwrap_or_else(|| {
                if base_item_gap > 0.0 { (base_item_gap * s_scale).max(1.0).round() } else { 0.0 }
            });
            (pad, g, ig)
        } else {
            (
                density.scale_padding(base_pad),
                density.scale_gap(base_gap),
                density.scale_gap(base_item_gap),
            )
        };
        surface.padding = padding;

        ResolvedKitStyle {
            surface,
            heading,
            body,
            meta,
            padding,
            gap,
            item_gap,
            min_width: self.layout.min_width,
            max_width: self.layout.max_width,
            min_height: self.layout.min_height,
            max_height: self.layout.max_height,
        }
    }
}

fn apply_variant_patch(
    surface: &mut SurfaceSpec,
    heading: &mut TextStyleSpec,
    body: &mut TextStyleSpec,
    meta: &mut TextStyleSpec,
    patch: &KitVariantPatch,
) {
    if let Some(c) = patch.color {
        surface.color = c;
    }
    if let Some(bc) = patch.border_color {
        surface.border_color = bc;
    }
    if let Some(bw) = patch.border_width {
        surface.border_width = bw;
    }
    if let Some(tc) = patch.text_color {
        heading.color = tc;
        body.color = tc;
        meta.color = tc;
    }
}

fn apply_standard_variant(
    component: KitComponent,
    variant: KitVariant,
    surface: &mut SurfaceSpec,
    heading: &mut TextStyleSpec,
    body: &mut TextStyleSpec,
    meta: &mut TextStyleSpec,
) {
    match variant {
        KitVariant::Default => {}
        KitVariant::Muted => {
            surface.color = ThemeColor::SurfaceSubtle;
            heading.color = ThemeColor::TextMuted;
            body.color = ThemeColor::TextMuted;
            meta.color = ThemeColor::TextMuted;
        }
        KitVariant::Subtle => {
            surface.color = ThemeColor::SurfaceSubtle;
            surface.border_width = 0.0;
        }
        KitVariant::Accent => {
            if matches!(component, KitComponent::NanaBadge | KitComponent::NanaProgress) {
                surface.color = ThemeColor::Legacy(ColorRole::Accent);
                heading.color = ThemeColor::TextOnAccent;
                body.color = ThemeColor::TextOnAccent;
                meta.color = ThemeColor::TextOnAccent;
            } else {
                surface.border_color = ThemeColor::Legacy(ColorRole::Accent);
                surface.border_width = surface.border_width.max(1.0);
            }
        }
        KitVariant::Warning => {
            if matches!(component, KitComponent::NanaBadge) {
                surface.color = ThemeColor::Warning;
                body.color = ThemeColor::TextOnAccent;
                meta.color = ThemeColor::TextOnAccent;
            } else {
                surface.border_color = ThemeColor::Warning;
                surface.border_width = surface.border_width.max(1.0);
                heading.color = ThemeColor::Warning;
            }
        }
        KitVariant::Danger => {
            if matches!(component, KitComponent::NanaBadge) {
                surface.color = ThemeColor::Danger;
                body.color = ThemeColor::TextOnAccent;
                meta.color = ThemeColor::TextOnAccent;
            } else {
                surface.border_color = ThemeColor::Danger;
                surface.border_width = surface.border_width.max(1.0);
                heading.color = ThemeColor::Danger;
            }
        }
    }
}

/// Shared host context passed to Skin Kit renderers.
#[derive(Clone)]
pub struct KitContext {
    pub skin: Arc<Skin>,
    pub ds: Arc<DesignSystem>,
    pub urls: Arc<HashMap<String, String>>,
    pub materials_enabled: bool,
    pub dynamic_accent: Option<Rgba8>,
    pub stage: Option<Stage>,
    pub dialogue: Option<DialogueScope>,
    pub dialogue_source: DialogueSource,
    pub overrides: BTreeMap<KitComponent, KitComponentStyle>,
}

impl KitContext {
    pub fn new(skin: Arc<Skin>) -> Self {
        let ds = Arc::new(skin.effective_design_system().clone());
        Self {
            skin,
            ds,
            urls: Arc::new(HashMap::new()),
            materials_enabled: false,
            dynamic_accent: None,
            stage: None,
            dialogue: None,
            dialogue_source: DialogueSource::Display,
            overrides: BTreeMap::new(),
        }
    }

    pub fn resolve_component(
        &self,
        component: KitComponent,
        density: KitDensity,
        variant: Option<&str>,
    ) -> ResolvedKitStyle {
        let base = self
            .overrides
            .get(&component)
            .cloned()
            .unwrap_or_else(|| KitComponentStyle::default_for(&self.ds, component));
        base.resolve(&self.ds, component, density, variant)
    }

    fn resolve_color(&self, color: ThemeColor) -> Rgba8 {
        self.ds
            .resolve_color_with_dynamic(color, self.dynamic_accent, Some(&self.skin))
    }

    fn text_style(&self, spec: &TextStyleSpec, override_size: Option<f32>, align: Option<TextAlign>) -> NodeStyle {
        let mut st = NodeStyle::default();
        let l = Arc::make_mut(&mut st.layout);
        l.min_width = Some(LengthSpec::Px(0.0));
        apply_text_style(
            l,
            &self.skin,
            &self.ds,
            spec,
            self.dynamic_accent,
            None,
            override_size,
            align,
        );
        st
    }
}

/// Standard slots accepted by Skin Kit components (`#default`, `#decor`, `#title`, `#trailing`, etc.).
#[derive(Default)]
pub struct KitSlots {
    pub default: Vec<AnyView>,
    pub decor: Vec<AnyView>,
    pub title: Option<AnyView>,
    pub subtitle: Option<AnyView>,
    pub leading: Option<AnyView>,
    pub trailing: Option<AnyView>,
    pub footer: Option<AnyView>,
}

impl KitSlots {
    /// Build [`KitSlots`] from a named slot map (e.g. Wave 2 `TemplateNode::KitComponent.slots`).
    pub fn from_map(mut map: BTreeMap<String, Vec<AnyView>>) -> Self {
        let take_first = |map: &mut BTreeMap<String, Vec<AnyView>>, name: &str| {
            map.remove(name).and_then(|mut v| {
                if v.is_empty() {
                    None
                } else if v.len() == 1 {
                    Some(v.remove(0))
                } else {
                    Some(widget(Stack::row(0.0)).children(v).into_any())
                }
            })
        };
        let default = map.remove("default").unwrap_or_default();
        let decor = map.remove("decor").unwrap_or_default();
        let title = take_first(&mut map, "title");
        let subtitle = take_first(&mut map, "subtitle");
        let leading = take_first(&mut map, "leading");
        let trailing = take_first(&mut map, "trailing");
        let footer = take_first(&mut map, "footer");
        Self {
            default,
            decor,
            title,
            subtitle,
            leading,
            trailing,
            footer,
        }
    }
}

/// Standard props accepted by Skin Kit components.
#[derive(Debug, Clone, Default)]
pub struct KitProps {
    pub id: Option<String>,
    pub layout: NodeLayout,
    pub density: KitDensity,
    pub variant: Option<String>,
    pub title: Option<String>,
    pub subtitle: Option<String>,
    pub label: Option<String>,
    pub value: Option<String>,
    pub text: Option<String>,
    pub delta: Option<String>,
    pub avatar_url: Option<String>,
    pub avatar_name: Option<String>,
    pub progress: Option<f32>,
    pub progress_variant: ProgressVariant,
    pub thickness: Option<f32>,
    pub vertical: bool,
    pub size: Option<f32>,
    pub active: bool,
    pub draw: Vec<DrawCommand>,
}

impl KitProps {
    /// Apply one evaluated prop value by name.
    pub fn apply_binding(&mut self, name: &str, val: &super::context::BindingValue) {
        use super::context::BindingValue;
        match name {
            "density" => {
                if let Some(d) = KitDensity::parse(&val.as_text()) {
                    self.density = d;
                }
            }
            "variant" => self.variant = Some(val.as_text()),
            "title" => self.title = Some(val.as_text()),
            "subtitle" => self.subtitle = Some(val.as_text()),
            "label" => self.label = Some(val.as_text()),
            "value" => {
                if matches!(val, BindingValue::Number(_)) && self.progress.is_none() {
                    self.progress = val.as_number().map(|n| n as f32);
                }
                self.value = Some(val.as_text());
            }
            "text" => self.text = Some(val.as_text()),
            "delta" => self.delta = Some(val.as_text()),
            "avatar" | "avatar_url" | "src" => {
                let s = val.as_text();
                if !s.is_empty() {
                    self.avatar_url = Some(s);
                }
            }
            "avatar_name" | "name" => self.avatar_name = Some(val.as_text()),
            "progress" => self.progress = val.as_number().map(|n| n as f32),
            "progress_variant" => {
                self.progress_variant = if val.as_text().eq_ignore_ascii_case("ring") {
                    ProgressVariant::Ring
                } else {
                    ProgressVariant::Bar
                };
            }
            "thickness" => self.thickness = val.as_number().map(|n| n as f32),
            "vertical" => self.vertical = val.is_truthy(),
            "size" => self.size = val.as_number().map(|n| n as f32),
            "active" => self.active = val.is_truthy(),
            _ => {}
        }
    }
}

/// Clamp padding/min-size hints against caller-specified `width`/`height` so
/// Skin Kit components never overflow or produce negative inner dimensions.
pub fn apply_kit_layout_safety(
    l: &mut LayoutStyle,
    nl: &NodeLayout,
    default_padding: [f32; 4],
    min_w: Option<f32>,
    max_w: Option<f32>,
    min_h: Option<f32>,
    max_h: Option<f32>,
) {
    let [mut pad_l, mut pad_t, mut pad_r, mut pad_b] = nl.padding.unwrap_or(default_padding);
    if let Some(SizeSpec::Px(w)) = nl.width {
        let w = w.max(0.0);
        let horiz = pad_l + pad_r;
        if horiz > w && horiz > 0.0 {
            let scale = w / horiz;
            pad_l *= scale;
            pad_r *= scale;
        }
    }
    if let Some(SizeSpec::Px(h)) = nl.height {
        let h = h.max(0.0);
        let vert = pad_t + pad_b;
        if vert > h && vert > 0.0 {
            let scale = h / vert;
            pad_t *= scale;
            pad_b *= scale;
        }
    }

    l.padding_left = Some(LengthSpec::Px(pad_l));
    l.padding_top = Some(LengthSpec::Px(pad_t));
    l.padding_right = Some(LengthSpec::Px(pad_r));
    l.padding_bottom = Some(LengthSpec::Px(pad_b));

    if let Some(mw) = min_w {
        let clamped = match nl.width {
            Some(SizeSpec::Px(w)) => mw.min(w.max(0.0)),
            _ => mw,
        };
        l.min_width = Some(LengthSpec::Px(clamped));
    } else {
        l.min_width = Some(LengthSpec::Px(0.0));
    }
    if let Some(xw) = max_w {
        l.max_width = Some(LengthSpec::Px(xw));
    }
    if let Some(mh) = min_h {
        let clamped = match nl.height {
            Some(SizeSpec::Px(h)) => mh.min(h.max(0.0)),
            _ => mh,
        };
        l.min_height = Some(LengthSpec::Px(clamped));
    } else {
        l.min_height = Some(LengthSpec::Px(0.0));
    }
    if let Some(xh) = max_h {
        l.max_height = Some(LengthSpec::Px(xh));
    }

    apply_node_layout(l, nl);
}

fn attach_id_and_children(
    stack: Stack,
    id: Option<&str>,
    children: impl IntoView,
) -> AnyView {
    let mut el = widget(stack);
    if let Some(k) = id {
        el = el.key(k.to_owned());
    }
    el.children(children).into_any()
}

fn surface_from_spec(ctx: &KitContext, spec: &SurfaceSpec) -> Surface {
    let frame_url = spec
        .frame
        .as_ref()
        .and_then(|f| ctx.urls.get(&format!("skin:{}", f.image)).cloned());
    Surface::from_design_surface(
        &ctx.skin,
        &ctx.ds,
        spec,
        ctx.dynamic_accent,
        frame_url,
        ctx.materials_enabled,
    )
}

fn decor_overlay_views(
    ctx: &KitContext,
    spec: &SurfaceSpec,
    layer: DecorLayer,
) -> Vec<AnyView> {
    spec.decor
        .iter()
        .filter(|d| d.layer == layer)
        .map(|d| {
            let image_url = d
                .image
                .as_deref()
                .and_then(|p| ctx.urls.get(&format!("skin:{p}")).cloned());
            dialogue::decor(
                &ctx.skin,
                d,
                None::<fn() -> bool>,
                image_url,
                ctx.materials_enabled,
            )
        })
        .collect()
}

fn shader_overlay_views(
    ctx: &KitContext,
    spec: &SurfaceSpec,
    surf: &Surface,
    border_layer: bool,
) -> Vec<AnyView> {
    let Some(stage) = ctx.stage else {
        return Vec::new();
    };
    spec.shader_effects
        .iter()
        .filter(|fx| {
            let is_border = matches!(fx.target, nanatype_theme::ShaderTarget::Border);
            is_border == border_layer
        })
        .filter_map(|fx| {
            shader_effects::scene_shader_view(
                stage,
                &ctx.skin,
                &fx.shader,
                surf.clone(),
                fx.target,
                [None, None],
                &[],
            )
        })
        .collect()
}

fn wrap_decor_slot(views: Vec<AnyView>) -> Option<AnyView> {
    if views.is_empty() {
        return None;
    }
    Some(
        widget(Stack::overlay_layer().with_layout(|l| {
            l.pointer_events = Some(PointerEventsSpec::None);
        }))
        .children(views)
        .into_any(),
    )
}

/// Shared surface container builder for Skin Kit components: builds the
/// [`Surface`]-styled stack, applies layout safety bounds, and attaches
/// `ShaderEffect` / `DecorSpec` / `#decor` overlay layers.
fn build_surface_container(
    ctx: &KitContext,
    resolved: &ResolvedKitStyle,
    base_stack: Stack,
    props: &KitProps,
    decor_slot: Vec<AnyView>,
    content: Vec<AnyView>,
) -> AnyView {
    let surf = surface_from_spec(ctx, &resolved.surface);
    let below_shaders = shader_overlay_views(ctx, &resolved.surface, &surf, false);
    let above_shaders = shader_overlay_views(ctx, &resolved.surface, &surf, true);
    let below_decor = decor_overlay_views(ctx, &resolved.surface, DecorLayer::Below);
    let above_decor = decor_overlay_views(ctx, &resolved.surface, DecorLayer::Above);

    let nl = props.layout.clone();
    let pad = resolved.padding;
    let (min_w, max_w, min_h, max_h) = (
        resolved.min_width,
        resolved.max_width,
        resolved.min_height,
        resolved.max_height,
    );
    let stack = surf.stack(base_stack).with_layout(move |l| {
        l.position = PositionSpec::Relative;
        apply_kit_layout_safety(l, &nl, pad, min_w, max_w, min_h, max_h);
    });

    let mut all_children: Vec<AnyView> = Vec::new();
    all_children.extend(below_decor);
    all_children.extend(below_shaders);
    all_children.extend(content);
    all_children.extend(above_shaders);
    all_children.extend(above_decor);
    if let Some(slot_layer) = wrap_decor_slot(decor_slot) {
        all_children.push(slot_layer);
    }

    attach_id_and_children(stack, props.id.as_deref(), all_children)
}

fn single_line_text(text: impl Into<String>, style: NodeStyle, truncating: bool) -> AnyView {
    let mut t = Text::new(text.into()).style(style);
    if truncating {
        t = t.truncating();
    }
    widget(t).into_any()
}

fn variant_accent_color(ctx: &KitContext, variant: Option<&str>) -> Rgba8 {
    let tc = match variant.and_then(KitVariant::parse) {
        Some(KitVariant::Warning) => ThemeColor::Warning,
        Some(KitVariant::Danger) => ThemeColor::Danger,
        Some(KitVariant::Muted) => ThemeColor::TextMuted,
        _ => ThemeColor::Legacy(ColorRole::Accent),
    };
    ctx.resolve_color(tc)
}

/// Render any of the 13 Skin Kit v1 components using `ctx`, `props`, and `slots`.
pub fn render_kit_component(
    component: KitComponent,
    ctx: &KitContext,
    props: &KitProps,
    slots: KitSlots,
) -> AnyView {
    match component {
        KitComponent::NanaFrame => render_nana_frame(ctx, props, slots),
        KitComponent::NanaPanel => render_nana_panel(ctx, props, slots),
        KitComponent::NanaCard => render_nana_card(ctx, props, slots),
        KitComponent::NanaBadge => render_nana_badge(ctx, props, slots),
        KitComponent::NanaProgress => render_nana_progress(ctx, props, slots),
        KitComponent::NanaDivider => render_nana_divider(ctx, props),
        KitComponent::NanaAvatar => render_nana_avatar(ctx, props),
        KitComponent::NanaHeader => render_nana_header(ctx, props, slots),
        KitComponent::NanaListItem => render_nana_list_item(ctx, props, slots),
        KitComponent::NanaAlert => render_nana_alert(ctx, props, slots),
        KitComponent::NanaStat => render_nana_stat(ctx, props, slots),
        KitComponent::NanaDialogue => render_nana_dialogue(ctx, props, slots),
        KitComponent::NanaCanvas => render_nana_canvas(ctx, props, slots),
    }
}

/// 1. `NanaFrame`: top-level skin-backed frame supporting shaders, nine-slice, and `#decor`.
pub fn render_nana_frame(ctx: &KitContext, props: &KitProps, slots: KitSlots) -> AnyView {
    let resolved = ctx.resolve_component(
        KitComponent::NanaFrame,
        props.density,
        props.variant.as_deref(),
    );
    let stack = Stack::column(resolved.gap);
    build_surface_container(ctx, &resolved, stack, props, slots.decor, slots.default)
}

/// 2. `NanaPanel`: structured surface panel with optional `#title`, `#default`, `#footer`, `#decor`.
pub fn render_nana_panel(ctx: &KitContext, props: &KitProps, slots: KitSlots) -> AnyView {
    let resolved = ctx.resolve_component(
        KitComponent::NanaPanel,
        props.density,
        props.variant.as_deref(),
    );
    let mut children = Vec::new();
    if let Some(title_view) = slots.title {
        children.push(title_view);
    } else if let Some(title) = &props.title {
        children.push(single_line_text(
            title.clone(),
            ctx.text_style(&resolved.heading, None, None),
            true,
        ));
    }
    children.extend(slots.default);
    if let Some(footer) = slots.footer {
        children.push(footer);
    }
    let stack = Stack::column(resolved.gap);
    build_surface_container(ctx, &resolved, stack, props, slots.decor, children)
}

/// 3. `NanaCard`: elevated/bordered card with optional header (`#leading`, `#title`, `#trailing`), body, `#footer`, `#decor`.
pub fn render_nana_card(ctx: &KitContext, props: &KitProps, slots: KitSlots) -> AnyView {
    let resolved = ctx.resolve_component(
        KitComponent::NanaCard,
        props.density,
        props.variant.as_deref(),
    );
    let mut children = Vec::new();
    let has_header = slots.leading.is_some()
        || slots.title.is_some()
        || props.title.is_some()
        || slots.trailing.is_some();
    if has_header {
        let mut hdr = Vec::new();
        if let Some(leading) = slots.leading {
            hdr.push(leading);
        }
        let title_el = slots.title.or_else(|| {
            props.title.as_ref().map(|t| {
                single_line_text(t.clone(), ctx.text_style(&resolved.heading, None, None), true)
            })
        });
        if let Some(tv) = title_el {
            hdr.push(
                widget(Stack::column(0.0).with_layout(|l| {
                    l.flex_grow = Some(1.0);
                    l.flex_shrink = Some(1.0);
                    l.min_width = Some(LengthSpec::Px(0.0));
                }))
                .children(tv)
                .into_any(),
            );
        }
        if let Some(trailing) = slots.trailing {
            hdr.push(trailing);
        }
        children.push(
            widget(
                Stack::row(resolved.item_gap)
                    .align(AlignSpec::Center)
                    .with_layout(|l| {
                        l.width = Some(LengthSpec::Fill);
                        l.min_width = Some(LengthSpec::Px(0.0));
                    }),
            )
            .children(hdr)
            .into_any(),
        );
    }
    children.extend(slots.default);
    if let Some(footer) = slots.footer {
        children.push(footer);
    }
    let stack = Stack::column(resolved.gap);
    build_surface_container(ctx, &resolved, stack, props, slots.decor, children)
}

/// 4. `NanaBadge`: compact pill/tag using `pill` surface & `caption`/`meta` text roles.
pub fn render_nana_badge(ctx: &KitContext, props: &KitProps, slots: KitSlots) -> AnyView {
    let resolved = ctx.resolve_component(
        KitComponent::NanaBadge,
        props.density,
        props.variant.as_deref(),
    );
    let mut children = Vec::new();
    if let Some(leading) = slots.leading {
        children.push(leading);
    }
    if !slots.default.is_empty() {
        children.extend(slots.default);
    } else if let Some(label) = props.label.as_ref().or(props.text.as_ref()).or(props.title.as_ref()) {
        let mut st = ctx.text_style(&resolved.body, None, None);
        Arc::make_mut(&mut st.layout).white_space = WhiteSpaceSpec::Nowrap;
        children.push(single_line_text(label.clone(), st, true));
    }
    let stack = Stack::row(resolved.item_gap).align(AlignSpec::Center);
    build_surface_container(ctx, &resolved, stack, props, slots.decor, children)
}

/// 5. `NanaProgress`: linear bar or circular ring progress meter, clamped to caller bounds.
pub fn render_nana_progress(ctx: &KitContext, props: &KitProps, _slots: KitSlots) -> AnyView {
    let resolved = ctx.resolve_component(
        KitComponent::NanaProgress,
        props.density,
        props.variant.as_deref(),
    );
    let frac = props.progress.unwrap_or(0.0).clamp(0.0, 1.0);
    let thickness = props.thickness.unwrap_or_else(|| match props.density {
        KitDensity::Compact => 4.0,
        KitDensity::Normal => 6.0,
        KitDensity::Roomy => 8.0,
    });
    let nl = props.layout.clone();

    match props.progress_variant {
        ProgressVariant::Bar => {
            let track_surf = surface_from_spec(ctx, &resolved.surface);
            let mut fill_spec = ctx
                .ds
                .resolve_surface(&SurfaceRole::Fill)
                .cloned()
                .unwrap_or_default();
            if let Some(v) = props.variant.as_deref().and_then(KitVariant::parse) {
                match v {
                    KitVariant::Warning => fill_spec.color = ThemeColor::Warning,
                    KitVariant::Danger => fill_spec.color = ThemeColor::Danger,
                    KitVariant::Muted => fill_spec.color = ThemeColor::TextMuted,
                    _ => {}
                }
            }
            let fill_surf = surface_from_spec(ctx, &fill_spec);
            let fill_el = widget(fill_surf.stack(Stack::column(0.0)).with_layout(move |l| {
                l.height = Some(LengthSpec::Fill);
                l.width = Some(LengthSpec::Percent(frac * 100.0));
            }));

            let track_stack = track_surf.stack(Stack::row(0.0)).with_layout(move |l| {
                l.width = Some(LengthSpec::Fill);
                l.height = Some(LengthSpec::Px(thickness));
                l.overflow_x = OverflowSpec::Hidden;
                l.overflow_y = OverflowSpec::Hidden;
                apply_kit_layout_safety(l, &nl, [0.0; 4], None, None, Some(thickness), None);
            });
            attach_id_and_children(track_stack, props.id.as_deref(), fill_el)
        }
        ProgressVariant::Ring => {
            let track_rgba = ctx.resolve_color(resolved.surface.color);
            let fill_rgba = variant_accent_color(ctx, props.variant.as_deref());
            let default_side = match props.density {
                KitDensity::Compact => 24.0,
                KitDensity::Normal => 32.0,
                KitDensity::Roomy => 40.0,
            };
            let stack = Stack::column(0.0)
                .width(LengthSpec::Px(default_side))
                .height(LengthSpec::Px(default_side))
                .with_layout(move |l| {
                    apply_kit_layout_safety(l, &nl, [0.0; 4], None, None, None, None);
                })
                .painter(RingPainter {
                    progress: frac,
                    thickness,
                    track: c(track_rgba),
                    fill: c(fill_rgba),
                });
            attach_id_and_children(stack, props.id.as_deref(), ())
        }
    }
}

/// 6. `NanaDivider`: horizontal or vertical hairline separator.
pub fn render_nana_divider(ctx: &KitContext, props: &KitProps) -> AnyView {
    let resolved = ctx.resolve_component(
        KitComponent::NanaDivider,
        props.density,
        props.variant.as_deref(),
    );
    let thickness = props.thickness.unwrap_or(1.0).max(0.5);
    let vertical = props.vertical;
    let color = ctx.resolve_color(resolved.surface.color);
    let nl = props.layout.clone();

    let stack = Stack::column(0.0).with_layout(move |l| {
        if vertical {
            l.width = Some(LengthSpec::Px(thickness));
            l.height = Some(LengthSpec::Fill);
        } else {
            l.width = Some(LengthSpec::Fill);
            l.height = Some(LengthSpec::Px(thickness));
        }
        l.paint_colors.background = Some(nana_ui_core::PaintColor::srgb(c(color)));
        apply_kit_layout_safety(l, &nl, [0.0; 4], None, None, None, None);
    });
    attach_id_and_children(stack, props.id.as_deref(), ())
}

/// 7. `NanaAvatar`: circular/rounded avatar with image & initial fallback,
/// reusing [`asset_avatar`] when a [`Stage`] is mounted.
pub fn render_nana_avatar(ctx: &KitContext, props: &KitProps) -> AnyView {
    let resolved = ctx.resolve_component(
        KitComponent::NanaAvatar,
        props.density,
        props.variant.as_deref(),
    );
    let default_side = match props.density {
        KitDensity::Compact => 28.0,
        KitDensity::Normal => 36.0,
        KitDensity::Roomy => 48.0,
    };
    let side = props.size.unwrap_or(default_side).max(8.0);
    let name = props
        .avatar_name
        .as_deref()
        .or(props.title.as_deref())
        .or(props.label.as_deref())
        .unwrap_or("");
    let accent = c(ctx.resolve_color(resolved.surface.color));
    let nl = props.layout.clone();
    let has_custom_bounds = nl.width.is_some()
        || nl.height.is_some()
        || nl.position != nanatype_theme::PositionMode::Flow
        || nl.margin.is_some();

    let inner = if let Some(stage) = ctx.stage {
        if nl.width.is_none() && nl.height.is_none() && resolved.surface.radius >= 999.0 {
            let av = asset_avatar(stage, props.avatar_url.clone(), name, side, accent);
            if !has_custom_bounds && props.id.is_none() {
                return av;
            }
            let stack = Stack::row(0.0).with_layout(move |l| {
                l.flex_shrink = Some(0.0);
                apply_kit_layout_safety(l, &nl, [0.0; 4], None, None, None, None);
            });
            return attach_id_and_children(stack, props.id.as_deref(), av);
        }
        reactive_picture(stage, props.avatar_url.clone(), resolved.surface.radius)
    } else {
        widget(Stack::row(0.0).with_layout(|l| {
            l.position = PositionSpec::Absolute;
            l.offset_left = Some(LengthSpec::Px(0.0));
            l.offset_top = Some(LengthSpec::Px(0.0));
            l.offset_right = Some(LengthSpec::Px(0.0));
            l.offset_bottom = Some(LengthSpec::Px(0.0));
            l.pointer_events = Some(PointerEventsSpec::None);
        }))
        .into_any()
    };

    let initial: String = name.chars().next().map(String::from).unwrap_or_default();
    let mut initial_style = ctx.text_style(&resolved.heading, Some((side * 0.48).round().max(10.0)), None);
    Arc::make_mut(&mut initial_style.layout).paint_colors.color =
        Some(nana_ui_core::PaintColor::srgb(c(ctx.resolve_color(ThemeColor::TextOnAccent))));

    let url = props.avatar_url.as_ref().and_then(|raw| {
        ctx.urls.get(raw).cloned().or_else(|| {
            (raw.contains("://") || raw.starts_with("data:")).then(|| raw.clone())
        })
    });

    let stack = Stack::row(0.0)
        .width(LengthSpec::Px(side))
        .height(LengthSpec::Px(side))
        .align(AlignSpec::Center)
        .justify(JustifySpec::Center)
        .with_layout(move |l| {
            l.position = PositionSpec::Relative;
            l.flex_shrink = Some(0.0);
            l.border_radius = Some(resolved.surface.radius);
            l.overflow_x = OverflowSpec::Hidden;
            l.overflow_y = OverflowSpec::Hidden;
            l.paint_colors.background = Some(nana_ui_core::PaintColor::srgb(accent));
            if ctx.stage.is_none()
                && let Some(u) = &url
            {
                l.paint.background_layers =
                    vec![BackgroundImage::url_with_fit(u.clone(), BackgroundImageFit::Cover)];
            }
            apply_kit_layout_safety(l, &nl, [0.0; 4], None, None, None, None);
        });

    let initial_view = widget(Text::new(initial).decorative().style(initial_style));
    let children: Vec<AnyView> = if ctx.stage.is_some() {
        vec![initial_view.into_any(), inner]
    } else {
        vec![initial_view.into_any()]
    };
    attach_id_and_children(stack, props.id.as_deref(), children)
}

/// 8. `NanaHeader`: composite header with `#leading`, `#title`/`#subtitle`, and `#trailing`.
pub fn render_nana_header(ctx: &KitContext, props: &KitProps, slots: KitSlots) -> AnyView {
    let resolved = ctx.resolve_component(
        KitComponent::NanaHeader,
        props.density,
        props.variant.as_deref(),
    );
    let mut row_children = Vec::new();
    if let Some(leading) = slots.leading {
        row_children.push(leading);
    }

    let mut title_col = Vec::new();
    if let Some(title_view) = slots.title {
        title_col.push(title_view);
    } else if let Some(title) = &props.title {
        let mut st = ctx.text_style(&resolved.heading, None, None);
        Arc::make_mut(&mut st.layout).white_space = WhiteSpaceSpec::Nowrap;
        title_col.push(single_line_text(title.clone(), st, true));
    }
    if let Some(sub_view) = slots.subtitle {
        title_col.push(sub_view);
    } else if let Some(sub) = &props.subtitle {
        let mut st = ctx.text_style(&resolved.meta, None, None);
        Arc::make_mut(&mut st.layout).white_space = WhiteSpaceSpec::Nowrap;
        title_col.push(single_line_text(sub.clone(), st, true));
    }
    title_col.extend(slots.default);

    row_children.push(
        widget(Stack::column(resolved.item_gap).with_layout(|l| {
            l.flex_grow = Some(1.0);
            l.flex_shrink = Some(1.0);
            l.min_width = Some(LengthSpec::Px(0.0));
            l.overflow_x = OverflowSpec::Hidden;
        }))
        .children(title_col)
        .into_any(),
    );

    if let Some(trailing) = slots.trailing {
        row_children.push(trailing);
    }

    let stack = Stack::row(resolved.gap)
        .align(AlignSpec::Center)
        .justify(JustifySpec::SpaceBetween)
        .with_layout(|l| {
            l.width = Some(LengthSpec::Fill);
        });
    build_surface_container(ctx, &resolved, stack, props, slots.decor, row_children)
}

/// 9. `NanaListItem`: composite list row with `#leading`, title/subtitle/`#default`, `#trailing`.
pub fn render_nana_list_item(ctx: &KitContext, props: &KitProps, slots: KitSlots) -> AnyView {
    let mut resolved = ctx.resolve_component(
        KitComponent::NanaListItem,
        props.density,
        props.variant.as_deref(),
    );
    if props.active {
        resolved.surface.border_color = ThemeColor::Legacy(ColorRole::Accent);
        resolved.surface.border_width = resolved.surface.border_width.max(1.0);
    }
    let mut row_children = Vec::new();
    if let Some(leading) = slots.leading {
        row_children.push(leading);
    }

    let mut center_col = Vec::new();
    if let Some(title_view) = slots.title {
        center_col.push(title_view);
    } else if let Some(title) = &props.title {
        center_col.push(single_line_text(
            title.clone(),
            ctx.text_style(&resolved.heading, None, None),
            true,
        ));
    }
    if let Some(sub_view) = slots.subtitle {
        center_col.push(sub_view);
    } else if let Some(sub) = &props.subtitle {
        center_col.push(single_line_text(
            sub.clone(),
            ctx.text_style(&resolved.meta, None, None),
            true,
        ));
    }
    center_col.extend(slots.default);

    row_children.push(
        widget(Stack::column(resolved.item_gap).with_layout(|l| {
            l.flex_grow = Some(1.0);
            l.flex_shrink = Some(1.0);
            l.min_width = Some(LengthSpec::Px(0.0));
        }))
        .children(center_col)
        .into_any(),
    );

    if let Some(trailing) = slots.trailing {
        row_children.push(trailing);
    }

    let stack = Stack::row(resolved.gap)
        .align(AlignSpec::Center)
        .with_layout(|l| {
            l.width = Some(LengthSpec::Fill);
        });
    build_surface_container(ctx, &resolved, stack, props, slots.decor, row_children)
}

/// 10. `NanaAlert`: composite callout/alert banner with tone stripe, `#leading`, `#title`, `#default`, `#trailing`.
pub fn render_nana_alert(ctx: &KitContext, props: &KitProps, slots: KitSlots) -> AnyView {
    let resolved = ctx.resolve_component(
        KitComponent::NanaAlert,
        props.density,
        props.variant.as_deref(),
    );
    let stripe_color = variant_accent_color(ctx, props.variant.as_deref());
    let stripe = widget(Stack::column(0.0).with_layout(move |l| {
        l.width = Some(LengthSpec::Px(3.0));
        l.height = Some(LengthSpec::Fill);
        l.min_height = Some(LengthSpec::Px(16.0));
        l.flex_shrink = Some(0.0);
        l.border_radius = Some(2.0);
        l.paint_colors.background = Some(nana_ui_core::PaintColor::srgb(c(stripe_color)));
    }))
    .into_any();

    let mut row_children = vec![stripe];
    if let Some(leading) = slots.leading {
        row_children.push(leading);
    }

    let mut body_col = Vec::new();
    if let Some(title_view) = slots.title {
        body_col.push(title_view);
    } else if let Some(title) = &props.title {
        body_col.push(single_line_text(
            title.clone(),
            ctx.text_style(&resolved.heading, None, None),
            true,
        ));
    }
    if let Some(text) = &props.text {
        body_col.push(single_line_text(
            text.clone(),
            ctx.text_style(&resolved.body, None, None),
            false,
        ));
    }
    body_col.extend(slots.default);

    row_children.push(
        widget(Stack::column(resolved.item_gap).with_layout(|l| {
            l.flex_grow = Some(1.0);
            l.flex_shrink = Some(1.0);
            l.min_width = Some(LengthSpec::Px(0.0));
        }))
        .children(body_col)
        .into_any(),
    );

    if let Some(trailing) = slots.trailing {
        row_children.push(trailing);
    }

    let stack = Stack::row(resolved.gap)
        .align(AlignSpec::Center)
        .with_layout(|l| {
            l.width = Some(LengthSpec::Fill);
        });
    build_surface_container(ctx, &resolved, stack, props, slots.decor, row_children)
}

/// 11. `NanaStat`: composite metric/KPI display using tabular figures (`tnum`).
pub fn render_nana_stat(ctx: &KitContext, props: &KitProps, slots: KitSlots) -> AnyView {
    let resolved = ctx.resolve_component(
        KitComponent::NanaStat,
        props.density,
        props.variant.as_deref(),
    );
    let mut children = Vec::new();
    if let Some(title_view) = slots.title {
        children.push(title_view);
    } else if let Some(label) = props.label.as_ref().or(props.title.as_ref()) {
        children.push(single_line_text(
            label.clone(),
            ctx.text_style(&resolved.meta, None, None),
            true,
        ));
    }

    let mut val_row = Vec::new();
    if let Some(val) = &props.value {
        let mut st = ctx.text_style(&resolved.heading, None, None);
        tnum(Arc::make_mut(&mut st.layout));
        val_row.push(single_line_text(val.clone(), st, true));
    }
    if let Some(delta) = &props.delta {
        let mut st = ctx.text_style(&resolved.meta, None, None);
        tnum(Arc::make_mut(&mut st.layout));
        val_row.push(single_line_text(delta.clone(), st, true));
    }
    if let Some(trailing) = slots.trailing {
        val_row.push(trailing);
    }
    if !val_row.is_empty() {
        children.push(
            widget(
                Stack::row(resolved.item_gap)
                    .align(AlignSpec::End)
                    .with_layout(|l| l.min_width = Some(LengthSpec::Px(0.0))),
            )
            .children(val_row)
            .into_any(),
        );
    }
    children.extend(slots.default);

    let stack = Stack::column(resolved.gap);
    build_surface_container(ctx, &resolved, stack, props, slots.decor, children)
}

/// 12. `NanaDialogue`: specialized primitive delegating to the host's authoritative
/// [`dialogue`] module without duplicating layout/typewriter/shader logic.
pub fn render_nana_dialogue(ctx: &KitContext, props: &KitProps, slots: KitSlots) -> AnyView {
    let nl = props.layout.clone();
    let wrap_bounds = |inner: AnyView| -> AnyView {
        if nl == NodeLayout::default() && props.id.is_none() {
            return inner;
        }
        let stack = Stack::column(0.0).with_layout(move |l| {
            apply_kit_layout_safety(l, &nl, [0.0; 4], None, None, None, None);
        });
        attach_id_and_children(stack, props.id.as_deref(), inner)
    };

    if let Some(scope) = &ctx.dialogue {
        let mut content_children = Vec::new();
        if let Some(title) = slots.title {
            content_children.push(title);
        } else {
            content_children.push(dialogue::dialogue_nameplate(
                scope,
                nanatype_theme::NameplatePlacement::ColumnStart,
            ));
        }
        content_children.push(dialogue::dialogue_reply(scope));
        if slots.default.is_empty() {
            content_children.push(dialogue::dialogue_text(scope));
        } else {
            content_children.extend(slots.default);
        }
        let surface_view = dialogue::dialogue_surface(
            scope,
            vec![dialogue::dialogue_content(scope, content_children)],
        );
        return wrap_bounds(surface_view);
    }

    if let Some(stage) = ctx.stage {
        let frame = dialogue::dialogue_frame(stage, ctx.dialogue_source, move |scope| {
            vec![
                dialogue::dialogue_decor(scope, DecorLayer::Below),
                dialogue::dialogue_tail(scope, DecorLayer::Below),
                dialogue::dialogue_shaders(scope, DecorLayer::Below),
                dialogue::dialogue_surface(
                    scope,
                    vec![
                        dialogue::dialogue_sweep(scope),
                        dialogue::dialogue_shaders(scope, DecorLayer::Above),
                        dialogue::dialogue_content(
                            scope,
                            vec![
                                dialogue::dialogue_reply(scope),
                                dialogue::dialogue_text(scope),
                            ],
                        ),
                    ],
                ),
                dialogue::dialogue_tail(scope, DecorLayer::Above),
                dialogue::dialogue_decor(scope, DecorLayer::Above),
                dialogue::dialogue_portrait(scope),
                dialogue::dialogue_nameplate(scope, nanatype_theme::NameplatePlacement::Anchored),
                dialogue::dialogue_continue(scope),
            ]
        });
        let has_extra =
            slots.title.is_some() || !slots.default.is_empty() || !slots.decor.is_empty();
        if !has_extra {
            return wrap_bounds(frame);
        }
        let mut children = Vec::new();
        if let Some(t) = slots.title {
            children.push(t);
        }
        children.push(frame);
        children.extend(slots.default);
        if let Some(extra_decor) = wrap_decor_slot(slots.decor) {
            children.push(extra_decor);
        }
        let stack = Stack::column(0.0).with_layout(|l| {
            l.position = PositionSpec::Relative;
        });
        return wrap_bounds(attach_id_and_children(stack, None, children));
    }

    // Static fallback when mounted without a live Stage (e.g. isolated unit render).
    let resolved = ctx.resolve_component(
        KitComponent::NanaDialogue,
        props.density,
        props.variant.as_deref(),
    );
    let mut children = Vec::new();
    if let Some(t) = slots.title {
        children.push(t);
    } else if let Some(title) = &props.title {
        children.push(single_line_text(
            title.clone(),
            ctx.text_style(&resolved.heading, None, None),
            true,
        ));
    }
    if !slots.default.is_empty() {
        children.extend(slots.default);
    } else if let Some(text) = &props.text {
        children.push(single_line_text(
            text.clone(),
            ctx.text_style(&resolved.body, None, None),
            false,
        ));
    }
    build_surface_container(
        ctx,
        &resolved,
        Stack::column(resolved.gap),
        props,
        slots.decor,
        children,
    )
}

struct KitCanvasPainter {
    draw: Vec<DrawCommand>,
    key: u64,
}

impl KitCanvasPainter {
    fn new(draw: Vec<DrawCommand>) -> Self {
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        for cmd in &draw {
            std::mem::discriminant(cmd).hash(&mut hash);
            match cmd {
                DrawCommand::Rect {
                    rect,
                    color,
                    radius,
                } => {
                    rect.map(f32::to_bits).hash(&mut hash);
                    color.hash(&mut hash);
                    radius.to_bits().hash(&mut hash);
                }
                DrawCommand::Path {
                    points,
                    color,
                    closed,
                    width,
                } => {
                    points.len().hash(&mut hash);
                    for p in points {
                        p.map(f32::to_bits).hash(&mut hash);
                    }
                    color.hash(&mut hash);
                    closed.hash(&mut hash);
                    width.to_bits().hash(&mut hash);
                }
            }
        }
        Self {
            draw,
            key: hash.finish(),
        }
    }
}

impl Painter for KitCanvasPainter {
    fn paint(&self, cx: &mut PaintContext<'_>) {
        let b = cx.bounds();
        let mut clip = PaintPath::new();
        clip.move_to(b.x, b.y);
        clip.line_to(b.x + b.width, b.y);
        clip.line_to(b.x + b.width, b.y + b.height);
        clip.line_to(b.x, b.y + b.height);
        clip.close();

        cx.save();
        cx.push_clip(&clip);
        cx.translate(b.x, b.y);
        for cmd in &self.draw {
            match cmd {
                DrawCommand::Rect {
                    rect,
                    color,
                    radius,
                } => {
                    cx.rounded_rect(
                        LayoutBox {
                            x: rect[0],
                            y: rect[1],
                            width: rect[2],
                            height: rect[3],
                        },
                        *radius,
                        BoxPaint::fill(color.map(|ch| f32::from(ch) / 255.0)),
                    );
                }
                DrawCommand::Path {
                    points,
                    color,
                    closed,
                    width,
                } => {
                    let mut path = PaintPath::new();
                    if let Some(first) = points.first() {
                        path.move_to(first[0], first[1]);
                        for p in &points[1..] {
                            path.line_to(p[0], p[1]);
                        }
                    }
                    if *closed {
                        path.close();
                    }
                    let rgba = color.map(|ch| f32::from(ch) / 255.0);
                    if *width > 0.0 {
                        cx.stroke_path(&path, *width, rgba);
                    } else {
                        cx.fill_path(&path, rgba);
                    }
                }
            }
        }
        cx.pop_clip();
        cx.restore();
    }

    fn paint_key(&self) -> u64 {
        self.key
    }
}

/// 13. `NanaCanvas`: bounded 2D drawing surface clipped to caller dimensions.
pub fn render_nana_canvas(ctx: &KitContext, props: &KitProps, slots: KitSlots) -> AnyView {
    let resolved = ctx.resolve_component(
        KitComponent::NanaCanvas,
        props.density,
        props.variant.as_deref(),
    );
    let surf = surface_from_spec(ctx, &resolved.surface);
    let nl = props.layout.clone();
    let pad = resolved.padding;
    let mut stack = surf.stack(Stack::column(0.0)).with_layout(move |l| {
        l.position = PositionSpec::Relative;
        l.overflow_x = OverflowSpec::Hidden;
        l.overflow_y = OverflowSpec::Hidden;
        if nl.width.is_none() {
            l.width = Some(LengthSpec::Px(64.0));
        }
        if nl.height.is_none() {
            l.height = Some(LengthSpec::Px(32.0));
        }
        apply_kit_layout_safety(
            l,
            &nl,
            pad,
            resolved.min_width,
            resolved.max_width,
            resolved.min_height,
            resolved.max_height,
        );
    });
    if !props.draw.is_empty() {
        stack = stack.painter(KitCanvasPainter::new(props.draw.clone()));
    }
    let mut children = slots.default;
    if let Some(extra) = wrap_decor_slot(slots.decor) {
        children.push(extra);
    }
    attach_id_and_children(stack, props.id.as_deref(), children)
}

#[cfg(test)]
mod tests {
    use super::*;
    use nana_ui::runtime::{DocumentId, RuntimeDocument};
    use nana_ui_devtools::agent::RuntimeAgentSession;
    use nanatype_theme::SkinRegistry;

    #[test]
    fn kit_component_names_and_density_variants_parse_cleanly() {
        assert_eq!(KitComponent::ALL.len(), 13);
        for c in KitComponent::ALL {
            assert_eq!(KitComponent::from_pascal_case(c.pascal_case_name()), Some(c));
            assert_eq!(KitComponent::from_snake_case(c.snake_case_name()), Some(c));
            assert_eq!(KitComponent::parse(c.pascal_case_name()), Some(c));
            assert_eq!(KitComponent::parse(c.snake_case_name()), Some(c));
        }
        assert_eq!(KitDensity::parse("compact"), Some(KitDensity::Compact));
        assert_eq!(KitDensity::parse("normal"), Some(KitDensity::Normal));
        assert_eq!(KitDensity::parse("roomy"), Some(KitDensity::Roomy));
        for v in STANDARD_VARIANTS {
            assert!(KitVariant::parse(v).is_some(), "missing variant {v}");
        }
    }

    #[test]
    fn layout_safety_clamps_padding_and_respects_caller_bounds() {
        let mut l = LayoutStyle::default();
        let nl = NodeLayout {
            width: Some(SizeSpec::Px(20.0)),
            height: Some(SizeSpec::Px(10.0)),
            ..NodeLayout::default()
        };
        apply_kit_layout_safety(
            &mut l,
            &nl,
            [16.0, 12.0, 16.0, 12.0],
            Some(100.0),
            None,
            Some(40.0),
            None,
        );
        assert_eq!(l.width, Some(LengthSpec::Px(20.0)));
        assert_eq!(l.height, Some(LengthSpec::Px(10.0)));
        assert_eq!(l.min_width, Some(LengthSpec::Px(20.0)));
        assert_eq!(l.min_height, Some(LengthSpec::Px(10.0)));
        let (LengthSpec::Px(pl), LengthSpec::Px(pr)) =
            (l.padding_left.unwrap(), l.padding_right.unwrap())
        else {
            panic!("expected px padding");
        };
        assert!((pl + pr - 20.0).abs() < 1e-3);
        let (LengthSpec::Px(pt), LengthSpec::Px(pb)) =
            (l.padding_top.unwrap(), l.padding_bottom.unwrap())
        else {
            panic!("expected px padding");
        };
        assert!((pt + pb - 10.0).abs() < 1e-3);
    }

    #[test]
    fn all_13_skin_kit_components_render_headlessly_within_bounds() {
        let registry = SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
        let skin = registry.load("nanatype.halo").unwrap().skin;
        let ctx = KitContext::new(skin);

        let id = DocumentId::new(1).unwrap();
        let mut doc = RuntimeDocument::new(id);
        let ctx_render = ctx.clone();
        doc.context_mut()
            .mount_view_root(id, move || {
                let frame = render_kit_component(
                    KitComponent::NanaFrame,
                    &ctx_render,
                    &KitProps {
                        id: Some("frame".into()),
                        layout: NodeLayout {
                            width: Some(SizeSpec::Px(440.0)),
                            ..NodeLayout::default()
                        },
                        density: KitDensity::Compact,
                        ..Default::default()
                    },
                    KitSlots {
                        default: vec![
                            render_kit_component(
                                KitComponent::NanaHeader,
                                &ctx_render,
                                &KitProps {
                                    title: Some("Kit Header".into()),
                                    subtitle: Some("Sub".into()),
                                    ..Default::default()
                                },
                                KitSlots {
                                    trailing: Some(render_kit_component(
                                        KitComponent::NanaBadge,
                                        &ctx_render,
                                        &KitProps {
                                            label: Some("LIVE".into()),
                                            variant: Some("accent".into()),
                                            ..Default::default()
                                        },
                                        KitSlots::default(),
                                    )),
                                    ..Default::default()
                                },
                            ),
                            render_kit_component(
                                KitComponent::NanaDivider,
                                &ctx_render,
                                &KitProps::default(),
                                KitSlots::default(),
                            ),
                            render_kit_component(
                                KitComponent::NanaPanel,
                                &ctx_render,
                                &KitProps {
                                    title: Some("Panel Title".into()),
                                    density: KitDensity::Roomy,
                                    ..Default::default()
                                },
                                KitSlots {
                                    default: vec![
                                        render_kit_component(
                                            KitComponent::NanaCard,
                                            &ctx_render,
                                            &KitProps {
                                                title: Some("Card Title".into()),
                                                ..Default::default()
                                            },
                                            KitSlots {
                                                default: vec![
                                                    render_kit_component(
                                                        KitComponent::NanaListItem,
                                                        &ctx_render,
                                                        &KitProps {
                                                            title: Some("Row Item".into()),
                                                            active: true,
                                                            ..Default::default()
                                                        },
                                                        KitSlots {
                                                            leading: Some(render_kit_component(
                                                                KitComponent::NanaAvatar,
                                                                &ctx_render,
                                                                &KitProps {
                                                                    id: Some("avatar".into()),
                                                                    avatar_name: Some("Mio".into()),
                                                                    ..Default::default()
                                                                },
                                                                KitSlots::default(),
                                                            )),
                                                            ..Default::default()
                                                        },
                                                    ),
                                                    render_kit_component(
                                                        KitComponent::NanaProgress,
                                                        &ctx_render,
                                                        &KitProps {
                                                            progress: Some(0.65),
                                                            ..Default::default()
                                                        },
                                                        KitSlots::default(),
                                                    ),
                                                    render_kit_component(
                                                        KitComponent::NanaAlert,
                                                        &ctx_render,
                                                        &KitProps {
                                                            title: Some("Alert!".into()),
                                                            text: Some("Check bounds".into()),
                                                            variant: Some("warning".into()),
                                                            ..Default::default()
                                                        },
                                                        KitSlots::default(),
                                                    ),
                                                    render_kit_component(
                                                        KitComponent::NanaStat,
                                                        &ctx_render,
                                                        &KitProps {
                                                            label: Some("TOTAL".into()),
                                                            value: Some("420".into()),
                                                            delta: Some("+12%".into()),
                                                            ..Default::default()
                                                        },
                                                        KitSlots::default(),
                                                    ),
                                                    render_kit_component(
                                                        KitComponent::NanaDialogue,
                                                        &ctx_render,
                                                        &KitProps {
                                                            text: Some("Dialogue line".into()),
                                                            ..Default::default()
                                                        },
                                                        KitSlots::default(),
                                                    ),
                                                    render_kit_component(
                                                        KitComponent::NanaCanvas,
                                                        &ctx_render,
                                                        &KitProps {
                                                            id: Some("canvas".into()),
                                                            layout: NodeLayout {
                                                                width: Some(SizeSpec::Px(60.0)),
                                                                height: Some(SizeSpec::Px(20.0)),
                                                                ..Default::default()
                                                            },
                                                            draw: vec![DrawCommand::Rect {
                                                                rect: [0.0, 0.0, 120.0, 40.0],
                                                                color: [255, 80, 120, 255],
                                                                radius: 4.0,
                                                            }],
                                                            ..Default::default()
                                                        },
                                                        KitSlots::default(),
                                                    ),
                                                ],
                                                ..Default::default()
                                            },
                                        ),
                                    ],
                                    ..Default::default()
                                },
                            ),
                        ],
                        ..Default::default()
                    },
                );
                frame
            })
            .unwrap();

        let mut session = RuntimeAgentSession::new(doc, 460, 640).unwrap();
        session.screenshot_rgba().unwrap();

        let dump = session.accessibility_dump();
        let labels: Vec<&str> = dump.iter().filter_map(|n| n.label.as_deref()).collect();
        for expected in [
            "Kit Header",
            "LIVE",
            "Panel Title",
            "Card Title",
            "Row Item",
            "Alert!",
            "Check bounds",
            "TOTAL",
            "420",
            "Dialogue line",
        ] {
            assert!(
                labels.contains(&expected),
                "missing expected Skin Kit label `{expected}` in {labels:?}"
            );
        }

        // Verify caller layout bounds are respected (frame=440px, avatar=36x36, canvas=60x20).
        let world = session.document().context().world();
        let mut root = nana_ui::runtime::StableNodeId::new(dump[0].id).unwrap();
        while let Some(snap) = world.node(root) {
            let Some(parent) = snap.parent else { break };
            root = parent;
        }
        let mut stack = vec![root];
        let mut boxes = Vec::new();
        while let Some(nid) = stack.pop() {
            if let Some(lb) = world.layout_box(nid) {
                boxes.push((lb.width, lb.height));
            }
            if let Some(snap) = world.node(nid) {
                stack.extend(snap.children);
            }
        }
        assert!(
            boxes.iter().any(|&(w, _)| (w - 440.0).abs() < 0.5),
            "NanaFrame should respect caller width 440px, got {boxes:?}"
        );
        assert!(
            boxes.iter().any(|&(w, h)| (w - 36.0).abs() < 0.5 && (h - 36.0).abs() < 0.5),
            "NanaAvatar should render 36x36, got {boxes:?}"
        );
        assert!(
            boxes.iter().any(|&(w, h)| (w - 60.0).abs() < 0.5 && (h - 20.0).abs() < 0.5),
            "NanaCanvas should respect caller bounds 60x20, got {boxes:?}"
        );
    }
}
