//! Scene template intermediate representation (`TemplateSpec`, `TemplateNode`,
//! `Condition`, `NodeLayout`, `TemplateBundle`).
//!
//! Templates are authored as Vue SFCs (`templates/*.vue`) and compiled directly
//! into this IR at load time without TOML round-trips.

use std::collections::{BTreeMap, HashSet};

use crate::bindings::{BindingNamespace, BindingPath, TextPart, TextTemplate};
use crate::design_system::{SurfaceRole, TextRole, ThemeColor};
use crate::manifest::{Anchor, FileKind, Localized, TextAlign};
use crate::params::{ParamGroup, ParamSpec, PresetSpec};
use crate::skin_kit::{KitComponent, KitDensity};

#[derive(Debug, Clone, PartialEq)]
pub enum ConditionLiteral {
    Bool(bool),
    Number(f64),
    String(String),
}

impl ConditionLiteral {
    fn parse_shorthand(raw: &str) -> Self {
        let trimmed = raw.trim();
        if trimmed == "true" {
            Self::Bool(true)
        } else if trimmed == "false" {
            Self::Bool(false)
        } else if let Ok(n) = trimmed.parse::<f64>()
            && n.is_finite()
        {
            Self::Number(n)
        } else {
            let unquoted = trimmed
                .strip_prefix('"')
                .and_then(|s| s.strip_suffix('"'))
                .or_else(|| {
                    trimmed
                        .strip_prefix('\'')
                        .and_then(|s| s.strip_suffix('\''))
                })
                .unwrap_or(trimmed);
            Self::String(unquoted.to_owned())
        }
    }
}

/// Declarative boolean visibility condition.
///
/// Accepts string shorthands (`"media.has_cover"`, `"!media.paused"`,
/// `"media.status == playing"`, `"param.mode != compact"`) as well as structured
/// boolean combinators (`{ all = [...] }`, `{ any = [...] }`, `{ not = ... }`).
#[derive(Debug, Clone, PartialEq)]
pub enum Condition {
    All(Vec<Condition>),
    Any(Vec<Condition>),
    Not(Box<Condition>),
    Truthy(BindingPath),
    Eq(BindingPath, ConditionLiteral),
    Ne(BindingPath, ConditionLiteral),
}

impl Condition {
    pub fn parse_shorthand(raw: &str) -> Result<Self, String> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err("empty condition".into());
        }
        if let Some((lhs, rhs)) = trimmed.split_once("==") {
            return Ok(Self::Eq(
                BindingPath::parse(lhs)?,
                ConditionLiteral::parse_shorthand(rhs),
            ));
        }
        if let Some((lhs, rhs)) = trimmed.split_once("!=") {
            return Ok(Self::Ne(
                BindingPath::parse(lhs)?,
                ConditionLiteral::parse_shorthand(rhs),
            ));
        }
        if let Some(rest) = trimmed.strip_prefix('!') {
            return Ok(Self::Not(Box::new(Self::Truthy(BindingPath::parse(rest)?))));
        }
        Ok(Self::Truthy(BindingPath::parse(trimmed)?))
    }

    pub fn depth(&self) -> usize {
        match self {
            Self::Truthy(_) | Self::Eq(_, _) | Self::Ne(_, _) => 1,
            Self::Not(inner) => 1 + inner.depth(),
            Self::All(list) | Self::Any(list) => {
                1 + list.iter().map(Self::depth).max().unwrap_or(0)
            }
        }
    }

    pub(crate) fn collect_paths<'a>(&'a self, out: &mut Vec<&'a BindingPath>) {
        match self {
            Self::Truthy(p) | Self::Eq(p, _) | Self::Ne(p, _) => out.push(p),
            Self::Not(inner) => inner.collect_paths(out),
            Self::All(list) | Self::Any(list) => {
                for item in list {
                    item.collect_paths(out);
                }
            }
        }
    }
}


/// Dimension sizing in templates (`"auto"`, `"fill"`, `48`, or `"50%"`).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum SizeSpec {
    #[default]
    Auto,
    Fill,
    Px(f32),
    Percent(f32),
}


#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AxisAlign {
    #[default]
    Start,
    Center,
    End,
    Stretch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum JustifyContent {
    #[default]
    Start,
    Center,
    End,
    SpaceBetween,
    SpaceAround,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PositionMode {
    #[default]
    Flow,
    Absolute,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ImageFit {
    #[default]
    Cover,
    Contain,
    Fill,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ProgressVariant {
    #[default]
    Bar,
    Ring,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RevealBindingMode {
    #[default]
    Dialogue,
    LyricsWordSync,
    LyricsLine,
    Instant,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImageSource {
    Asset(String),
    Bind(BindingPath),
}

impl ImageSource {
    pub fn parse(raw: &str) -> Result<Self, String> {
        if let Some(path) = raw.strip_prefix("bind:") {
            Ok(Self::Bind(BindingPath::parse(path)?))
        } else if raw.trim().is_empty() {
            Err("image source cannot be empty".into())
        } else {
            Ok(Self::Asset(raw.to_owned()))
        }
    }
}


/// Shared layout & visual placement attributes attachable to any [`TemplateNode`].
#[derive(Debug, Clone, PartialEq)]
pub struct NodeLayout {
    pub width: Option<SizeSpec>,
    pub height: Option<SizeSpec>,
    pub min_width: Option<f32>,
    pub max_width: Option<f32>,
    pub min_height: Option<f32>,
    pub max_height: Option<f32>,
    pub flex_grow: Option<f32>,
    pub flex_shrink: Option<f32>,
    pub padding: Option<[f32; 4]>,
    pub margin: Option<[f32; 4]>,
    pub position: PositionMode,
    pub anchor: Option<Anchor>,
    pub offset: Option<[f32; 2]>,
    pub inset: Option<[f32; 4]>,
    pub z_index: i16,
    pub opacity: f32,
    pub rotate: f32,
    pub clip: bool,
}

impl Default for NodeLayout {
    fn default() -> Self {
        Self {
            width: None,
            height: None,
            min_width: None,
            max_width: None,
            min_height: None,
            max_height: None,
            flex_grow: None,
            flex_shrink: None,
            padding: None,
            margin: None,
            position: PositionMode::Flow,
            anchor: None,
            offset: None,
            inset: None,
            z_index: 0,
            opacity: 1.0,
            rotate: 0.0,
            clip: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum KitPropValue {
    Bind(BindingPath),
    Text(TextTemplate),
    Number(f64),
    Bool(bool),
}

#[derive(Debug, Clone, PartialEq)]
#[allow(clippy::large_enum_variant)]
pub enum TemplateNode {
    Box {
        id: Option<String>,
        when: Option<Condition>,
        layout: NodeLayout,
        surface: SurfaceRole,
        children: Vec<TemplateNode>,
    },
    Row {
        id: Option<String>,
        when: Option<Condition>,
        layout: NodeLayout,
        gap: f32,
        align: AxisAlign,
        justify: JustifyContent,
        wrap: bool,
        children: Vec<TemplateNode>,
    },
    Column {
        id: Option<String>,
        when: Option<Condition>,
        layout: NodeLayout,
        gap: f32,
        align: AxisAlign,
        justify: JustifyContent,
        children: Vec<TemplateNode>,
    },
    /// Its children in one line that scrolls sideways without end while it
    /// is wider than the marquee, and stays still while it fits.
    Marquee {
        id: Option<String>,
        when: Option<Condition>,
        layout: NodeLayout,
        /// Pixels per second; 0 holds it still.
            speed: f32,
        /// Space between the end of the line and its next turn.
            gap: f32,
        /// Scroll toward the right instead of the left.
        reverse: bool,
        children: Vec<TemplateNode>,
    },
    Text {
        id: Option<String>,
        when: Option<Condition>,
        layout: NodeLayout,
        text: TextTemplate,
        role: TextRole,
        color: Option<ThemeColor>,
        size: Option<f32>,
        align: Option<TextAlign>,
        max_lines: Option<u8>,
        ellipsis: bool,
    },
    RichText {
        id: Option<String>,
        when: Option<Condition>,
        layout: NodeLayout,
        bind: BindingPath,
        role: TextRole,
        reveal_mode: RevealBindingMode,
            vertical_capable: bool,
        max_lines: Option<u8>,
    },
    Image {
        id: Option<String>,
        when: Option<Condition>,
        layout: NodeLayout,
        source: ImageSource,
        fit: ImageFit,
        radius: f32,
        fallback: Option<String>,
        tint: Option<ThemeColor>,
    },
    List {
        id: Option<String>,
        when: Option<Condition>,
        layout: NodeLayout,
        bind: BindingPath,
        key_expr: Option<String>,
        gap: f32,
        /// `row` lays items side by side (put it in a `marquee` to scroll).
        direction: ListDirection,
        reverse: bool,
        max_items: Option<u16>,
        item: Box<TemplateNode>,
    },
    KitComponent {
        id: Option<String>,
        when: Option<Condition>,
        layout: NodeLayout,
        component: KitComponent,
        variant: Option<String>,
        density: Option<KitDensity>,
        props: BTreeMap<String, KitPropValue>,
        slots: BTreeMap<String, Vec<TemplateNode>>,
        actions: BTreeMap<String, String>,
    },
}

/// Which way a list lays its items out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ListDirection {
    #[default]
    Column,
    Row,
}

impl TemplateNode {
    pub fn id(&self) -> Option<&str> {
        match self {
            Self::Box { id, .. }
            | Self::Row { id, .. }
            | Self::Column { id, .. }
            | Self::Marquee { id, .. }
            | Self::Text { id, .. }
            | Self::RichText { id, .. }
            | Self::Image { id, .. }
            | Self::List { id, .. }
            | Self::KitComponent { id, .. } => id.as_deref(),
        }
    }

    pub fn when(&self) -> Option<&Condition> {
        match self {
            Self::Box { when, .. }
            | Self::Row { when, .. }
            | Self::Column { when, .. }
            | Self::Marquee { when, .. }
            | Self::Text { when, .. }
            | Self::RichText { when, .. }
            | Self::Image { when, .. }
            | Self::List { when, .. }
            | Self::KitComponent { when, .. } => when.as_ref(),
        }
    }

    /// The node's condition, to set or tighten.
    pub fn when_mut(&mut self) -> &mut Option<Condition> {
        match self {
            Self::Box { when, .. }
            | Self::Row { when, .. }
            | Self::Column { when, .. }
            | Self::Marquee { when, .. }
            | Self::Text { when, .. }
            | Self::RichText { when, .. }
            | Self::Image { when, .. }
            | Self::List { when, .. }
            | Self::KitComponent { when, .. } => when,
        }
    }

    pub fn layout(&self) -> &NodeLayout {
        match self {
            Self::Box { layout, .. }
            | Self::Row { layout, .. }
            | Self::Column { layout, .. }
            | Self::Marquee { layout, .. }
            | Self::Text { layout, .. }
            | Self::RichText { layout, .. }
            | Self::Image { layout, .. }
            | Self::List { layout, .. }
            | Self::KitComponent { layout, .. } => layout,
        }
    }
}

/// Complete declarative template definition.
#[derive(Debug, Clone, PartialEq)]
pub struct TemplateSpec {
    /// Canonical template ID (e.g. `nanatype.now_playing`), populated when loaded/built.
    pub id: String,
    pub name: Localized,
    pub description: Localized,
    /// Standard template ID overridden by this template (e.g. `nanatype.now_playing`).
    pub overrides: Option<String>,
    pub default_size: [f32; 2],
    pub overscan: f32,
    pub supports_vertical: bool,
    /// How the template meets a window smaller than `default_size`.
    pub fit: TemplateFit,
    pub params: BTreeMap<String, ParamSpec>,
    pub param_groups: BTreeMap<String, ParamGroup>,
    pub presets: BTreeMap<String, PresetSpec>,
    pub root: TemplateNode,
    /// Skin Kit v1 components statically referenced by this template.
    pub used_components: Vec<KitComponent>,
    /// Binding namespaces statically referenced by this template.
    pub used_namespaces: Vec<BindingNamespace>,
    /// Script `state.*` keys statically referenced by this template.
    pub used_state_keys: Vec<String>,
    /// Format-agnostic typed parameter binding sites (zero-TOML patching).
    pub typed_param_binding: Option<std::sync::Arc<crate::template_params::TypedParamBinding>>,
    /// Parsed `<script setup>` artifact cached during SFC compilation.
    pub script: crate::vue_sfc::ScriptArtifact,
    /// BLAKE3 digest of the SFC source bytes that produced `script`.
    pub sfc_hash: Option<[u8; 32]>,
}

/// How a template meets a window shorter than its `default_size`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TemplateFit {
    /// Lay out in whatever space there is (lists show fewer rows).
    #[default]
    Reflow,
    /// Lay out at the designed height and scale the whole composition down
    /// with the window's height, for fixed compositions such as cards.
    Scale,
}

impl TemplateFit {
    pub fn is_reflow(&self) -> bool {
        *self == Self::Reflow
    }

    /// `fit` as written in `defineMeta`.
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim() {
            "reflow" => Some(Self::Reflow),
            "scale" => Some(Self::Scale),
            _ => None,
        }
    }
}

impl TemplateSpec {
    /// The params this template declares for the user to set.
    pub fn param_set(&self) -> crate::ParamSet<'_> {
        crate::ParamSet {
            params: &self.params,
            groups: &self.param_groups,
            presets: &self.presets,
        }
    }

    /// The template with the user's `values` written into the fields bound to
    /// params; itself when nothing is bound or the values would break it.
    pub fn with_params(
        self: &std::sync::Arc<Self>,
        values: &BTreeMap<String, nanatype_model::ParamValue>,
    ) -> std::sync::Arc<Self> {
        match &self.typed_param_binding {
            Some(tb) => tb
                .apply(self, values)
                .map(std::sync::Arc::new)
                .unwrap_or_else(|| self.clone()),
            None => self.clone(),
        }
    }
}

impl Default for TemplateSpec {
    fn default() -> Self {
        Self {
            id: String::new(),
            typed_param_binding: None,
            script: crate::vue_sfc::ScriptArtifact::default(),
            sfc_hash: None,
            name: Localized::new(),
            description: Localized::new(),
            overrides: None,
            default_size: [480.0, 140.0],
            overscan: 12.0,
            supports_vertical: false,
            fit: TemplateFit::Reflow,
            params: BTreeMap::new(),
            param_groups: BTreeMap::new(),
            presets: BTreeMap::new(),
            root: TemplateNode::Box {
                id: Some("root".into()),
                when: None,
                layout: NodeLayout {
                    width: Some(SizeSpec::Fill),
                    height: Some(SizeSpec::Fill),
                    ..NodeLayout::default()
                },
                surface: SurfaceRole::Primary,
                children: Vec::new(),
            },
            used_components: Vec::new(),
            used_namespaces: Vec::new(),
            used_state_keys: Vec::new(),
        }
    }
}

impl TemplateSpec {
    /// Collect all asset files referenced by static image / decor nodes inside this template.
    pub fn referenced_files(&self) -> Vec<(&'static str, &str, FileKind)> {
        let mut out = Vec::new();
        for root in self.all_roots() {
            collect_node_files(root, &mut out);
        }
        out
    }

    pub fn all_roots(&self) -> impl Iterator<Item = &TemplateNode> {
        std::iter::once(&self.root)
    }

    /// Recompute `used_components`, `used_namespaces`, and `used_state_keys` from all node trees.
    pub fn refresh_static_usage(&mut self) {
        let mut components = HashSet::new();
        let mut namespaces = HashSet::new();
        let mut state_keys = HashSet::new();
        for root in self.all_roots() {
            collect_static_usage(root, &mut components, &mut namespaces, &mut state_keys);
        }
        let mut comp_vec: Vec<KitComponent> = components.into_iter().collect();
        comp_vec.sort();
        self.used_components = comp_vec;
        let mut ns_vec: Vec<BindingNamespace> = namespaces.into_iter().collect();
        ns_vec.sort();
        self.used_namespaces = ns_vec;
        let mut key_vec: Vec<String> = state_keys.into_iter().collect();
        key_vec.sort();
        self.used_state_keys = key_vec;
    }
}

fn record_binding_path(
    path: &BindingPath,
    namespaces: &mut HashSet<BindingNamespace>,
    state_keys: &mut HashSet<String>,
) {
    let ns = path.namespace();
    namespaces.insert(ns);
    if ns == BindingNamespace::State
        && let Some(key) = path.as_str().strip_prefix("state.")
    {
        state_keys.insert(key.to_owned());
    }
}

fn record_text_template(
    tmpl: &TextTemplate,
    namespaces: &mut HashSet<BindingNamespace>,
    state_keys: &mut HashSet<String>,
) {
    if let Ok(parts) = tmpl.try_parts() {
        for part in parts {
            if let TextPart::Binding { path, .. } = part {
                record_binding_path(path, namespaces, state_keys);
            }
        }
    }
}

fn collect_static_usage(
    node: &TemplateNode,
    components: &mut HashSet<KitComponent>,
    namespaces: &mut HashSet<BindingNamespace>,
    state_keys: &mut HashSet<String>,
) {
    if let Some(cond) = node.when() {
        let mut paths = Vec::new();
        cond.collect_paths(&mut paths);
        for p in paths {
            record_binding_path(p, namespaces, state_keys);
        }
    }
    match node {
        TemplateNode::Box { children, .. } => {
            for c in children {
                collect_static_usage(c, components, namespaces, state_keys);
            }
        }
        TemplateNode::Row { children, .. }
        | TemplateNode::Column { children, .. }
        | TemplateNode::Marquee { children, .. } => {
            for c in children {
                collect_static_usage(c, components, namespaces, state_keys);
            }
        }
        TemplateNode::Text { text, .. } => {
            record_text_template(text, namespaces, state_keys);
        }
        TemplateNode::RichText { bind, .. } => {
            record_binding_path(bind, namespaces, state_keys);
        }
        TemplateNode::Image {
            source: ImageSource::Bind(bind),
            ..
        } => {
            record_binding_path(bind, namespaces, state_keys);
        }
        TemplateNode::List { bind, item, .. } => {
            record_binding_path(bind, namespaces, state_keys);
            collect_static_usage(item, components, namespaces, state_keys);
        }
        TemplateNode::KitComponent {
            component,
            props,
            slots,
            ..
        } => {
            components.insert(*component);
            for val in props.values() {
                match val {
                    KitPropValue::Bind(p) => record_binding_path(p, namespaces, state_keys),
                    KitPropValue::Text(t) => record_text_template(t, namespaces, state_keys),
                    KitPropValue::Number(_) | KitPropValue::Bool(_) => {}
                }
            }
            for children in slots.values() {
                for c in children {
                    collect_static_usage(c, components, namespaces, state_keys);
                }
            }
        }
        TemplateNode::Image { .. } => {}
    }
}

fn collect_node_files<'a>(
    node: &'a TemplateNode,
    out: &mut Vec<(&'static str, &'a str, FileKind)>,
) {
    match node {
        TemplateNode::Image {
            source: ImageSource::Asset(path),
            fallback,
            ..
        } => {
            out.push(("templates.image.source", path.as_str(), FileKind::Image));
            if let Some(fb) = fallback {
                out.push(("templates.image.fallback", fb.as_str(), FileKind::Image));
            }
        }
        TemplateNode::Image {
            fallback: Some(fb), ..
        } => {
            out.push(("templates.image.fallback", fb.as_str(), FileKind::Image));
        }
        TemplateNode::Box { children, .. } => {
            for c in children {
                collect_node_files(c, out);
            }
        }
        TemplateNode::Row { children, .. }
        | TemplateNode::Column { children, .. }
        | TemplateNode::Marquee { children, .. } => {
            for c in children {
                collect_node_files(c, out);
            }
        }
        TemplateNode::List { item, .. } => {
            collect_node_files(item, out);
        }
        TemplateNode::KitComponent { slots, .. } => {
            for children in slots.values() {
                for c in children {
                    collect_node_files(c, out);
                }
            }
        }
        _ => {}
    }
}

/// Standalone template bundle compiled from `templates/*.vue` in `capabilities = ["template"]` packages.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TemplateBundle {
    pub templates: BTreeMap<String, TemplateSpec>,
}
