//! Scene template intermediate representation (`TemplateSpec`, `TemplateNode`,
//! `Condition`, `NodeLayout`, `TemplateBundle`).
//!
//! Templates are authored as Vue SFCs (`templates/*.vue`) and compiled directly
//! into this IR at load time without TOML round-trips.

use std::collections::{BTreeMap, HashSet};

use crate::bindings::{BindingNamespace, BindingPath, TextPart, TextTemplate};
use crate::design_system::{SurfaceRole, TextRole, ThemeColor};
use crate::params::{ParamGroup, ParamSpec, PresetSpec};
use crate::skin_kit::{KitComponent, KitDensity};
use crate::style::{Anchor, FileKind, Insets, Spacing, TextAlign};
use nanatype_pkg::Localized;

#[derive(Debug, Clone, PartialEq)]
pub enum ConditionLiteral {
    Bool(bool),
    Number(f64),
    String(String),
}

/// Declarative boolean visibility condition.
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

macro_rules! impl_str_parse {
    ($ty:ty { $( $($pat:literal)|+ => $variant:expr ),+ $(,)? }) => {
        impl $ty {
            pub fn parse(raw: &str) -> Option<Self> {
                match raw.trim() {
                    $( $($pat)|+ => Some($variant), )+
                    _ => None,
                }
            }
        }
    };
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

impl SizeSpec {
    pub fn parse(raw: &str) -> Option<Self> {
        let t = raw.trim();
        match t {
            "auto" => Some(Self::Auto),
            "fill" => Some(Self::Fill),
            _ => {
                if let Some(pct) = t.strip_suffix('%') {
                    pct.trim().parse::<f32>().ok().map(Self::Percent)
                } else {
                    t.strip_suffix("px")
                        .unwrap_or(t)
                        .trim()
                        .parse::<f32>()
                        .ok()
                        .map(Self::Px)
                }
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AxisAlign {
    #[default]
    Start,
    Center,
    End,
    Stretch,
}

impl_str_parse!(AxisAlign {
    "start" | "flex-start" => Self::Start,
    "center" => Self::Center,
    "end" | "flex-end" => Self::End,
    "stretch" => Self::Stretch,
});

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum JustifyContent {
    #[default]
    Start,
    Center,
    End,
    SpaceBetween,
    SpaceAround,
}

impl_str_parse!(JustifyContent {
    "start" | "flex-start" => Self::Start,
    "center" => Self::Center,
    "end" | "flex-end" => Self::End,
    "space_between" | "space-between" => Self::SpaceBetween,
    "space_around" | "space-around" => Self::SpaceAround,
});

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PositionMode {
    #[default]
    Flow,
    /// In flow, and what absolutely positioned children measure from.
    Relative,
    Absolute,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ImageFit {
    #[default]
    Cover,
    Contain,
    Fill,
}

impl_str_parse!(ImageFit {
    "cover" => Self::Cover,
    "contain" => Self::Contain,
    "fill" => Self::Fill,
});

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
    pub padding: Spacing,
    pub margin: Spacing,
    pub position: PositionMode,
    pub anchor: Option<Anchor>,
    pub offset: Option<[f32; 2]>,
    pub inset: Insets,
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
            padding: Spacing::default(),
            margin: Spacing::default(),
            position: PositionMode::Flow,
            anchor: None,
            offset: None,
            inset: Insets::default(),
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
pub struct TemplateNode {
    pub id: Option<String>,
    pub when: Option<Condition>,
    pub layout: NodeLayout,
    pub kind: TemplateNodeKind,
}

/// Which host log stream a [`TemplateNodeKind::LogFeed`] renders.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum LogFeedKind {
    #[default]
    History,
    Danmaku,
}

impl_str_parse!(LogFeedKind {
    "history" => Self::History,
    "danmaku" => Self::Danmaku,
});

#[derive(Debug, Clone, PartialEq)]
pub enum TemplateNodeKind {
    Box {
        surface: SurfaceRole,
        children: Vec<TemplateNode>,
    },
    Row {
        gap: f32,
        align: AxisAlign,
        justify: JustifyContent,
        wrap: bool,
        children: Vec<TemplateNode>,
    },
    Column {
        gap: f32,
        align: AxisAlign,
        justify: JustifyContent,
        children: Vec<TemplateNode>,
    },
    /// Its children in one line that scrolls sideways without end while it
    /// is wider than the marquee, and stays still while it fits.
    Marquee {
        /// Pixels per second; 0 holds it still.
        speed: f32,
        /// Space between the end of the line and its next turn.
        gap: f32,
        /// Scroll toward the right instead of the left.
        reverse: bool,
        children: Vec<TemplateNode>,
    },
    Text {
        text: TextTemplate,
        role: TextRole,
        color: Option<ThemeColor>,
        size: Option<f32>,
        align: Option<TextAlign>,
        max_lines: Option<u8>,
        ellipsis: bool,
        /// Changed characters gather out of the skin's text light and the old
        /// ones scatter into it (`dialogue.reveal.light`).
        light: bool,
    },
    RichText {
        bind: BindingPath,
        role: TextRole,
        reveal_mode: RevealBindingMode,
        vertical_capable: bool,
        max_lines: Option<u8>,
    },
    Image {
        source: ImageSource,
        fit: ImageFit,
        radius: f32,
        fallback: Option<String>,
        tint: Option<ThemeColor>,
    },
    List {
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
        component: KitComponent,
        variant: Option<String>,
        density: Option<KitDensity>,
        props: BTreeMap<String, KitPropValue>,
        slots: BTreeMap<String, Vec<TemplateNode>>,
        actions: BTreeMap<String, String>,
    },
    /// Host-driven rich text reveal with typewriter pacing, effects, and
    /// optional overflow scroll/paging.
    RichTextReveal {
        bind: BindingPath,
        role: TextRole,
        reveal_mode: RevealBindingMode,
        follow_overflow: bool,
    },
    /// Animated display track stage hosting presence/entrance/exit motion,
    /// responsive dialogue surface chrome, and its child content slot.
    DisplayTrack {
        /// Draw the line as a single-line subtitle bar: the skin's
        /// `responsive.single_line` layout, ticker overflow, no name plate,
        /// portrait or reply quote. The window running the template takes
        /// this from it (`<DisplayTrack single-line>`).
        single_line: bool,
        children: Vec<TemplateNode>,
    },
    /// Scrollable host message log feed (`history` or `danmaku`) with panel
    /// chrome, optional inline search, grouped rows, and age fade.
    LogFeed {
        feed: LogFeedKind,
        searchable: bool,
        children: Vec<TemplateNode>,
    },
}

/// Which way a list lays its items out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ListDirection {
    #[default]
    Column,
    Row,
}

impl_str_parse!(ListDirection {
    "column" => Self::Column,
    "row" => Self::Row,
});

impl TemplateNode {
    pub fn new(kind: TemplateNodeKind) -> Self {
        Self {
            id: None,
            when: None,
            layout: NodeLayout::default(),
            kind,
        }
    }

    pub fn id(&self) -> Option<&str> {
        self.id.as_deref()
    }

    pub fn when(&self) -> Option<&Condition> {
        self.when.as_ref()
    }

    /// The node's condition, to set or tighten.
    pub fn when_mut(&mut self) -> &mut Option<Condition> {
        &mut self.when
    }

    pub fn layout(&self) -> &NodeLayout {
        &self.layout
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
    /// Explicit public part exports declared by static `part="name"`
    /// attributes. The template `root` part is implicit and built into the
    /// contract rather than stored here.
    pub parts: Vec<crate::template::TemplatePartExport>,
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
            root: TemplateNode {
                id: Some("root".into()),
                when: None,
                layout: NodeLayout {
                    width: Some(SizeSpec::Fill),
                    height: Some(SizeSpec::Fill),
                    ..NodeLayout::default()
                },
                kind: TemplateNodeKind::Box {
                    surface: SurfaceRole::Primary,
                    children: Vec::new(),
                },
            },
            parts: Vec::new(),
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
        collect_node_files(&self.root, &mut out);
        out
    }

    /// Whether this template's tree contains a [`TemplateNodeKind::DisplayTrack`] primitive.
    pub fn uses_display_track(&self) -> bool {
        fn walk(node: &TemplateNode) -> bool {
            match &node.kind {
                TemplateNodeKind::DisplayTrack { .. } => true,
                TemplateNodeKind::Box { children, .. }
                | TemplateNodeKind::Row { children, .. }
                | TemplateNodeKind::Column { children, .. }
                | TemplateNodeKind::Marquee { children, .. }
                | TemplateNodeKind::LogFeed { children, .. } => children.iter().any(walk),
                TemplateNodeKind::List { item, .. } => walk(item),
                TemplateNodeKind::KitComponent { slots, .. } => {
                    slots.values().any(|children| children.iter().any(walk))
                }
                _ => false,
            }
        }
        walk(&self.root)
    }

    /// Whether this template draws the dialogue as a single-line subtitle bar
    /// (a `<DisplayTrack single-line>` anywhere in its tree).
    pub fn single_line_display(&self) -> bool {
        fn walk(node: &TemplateNode) -> bool {
            match &node.kind {
                TemplateNodeKind::DisplayTrack { single_line, .. } => *single_line,
                TemplateNodeKind::Box { children, .. }
                | TemplateNodeKind::Row { children, .. }
                | TemplateNodeKind::Column { children, .. }
                | TemplateNodeKind::Marquee { children, .. }
                | TemplateNodeKind::LogFeed { children, .. } => children.iter().any(walk),
                TemplateNodeKind::List { item, .. } => walk(item),
                TemplateNodeKind::KitComponent { slots, .. } => {
                    slots.values().any(|children| children.iter().any(walk))
                }
                _ => false,
            }
        }
        walk(&self.root)
    }

    /// Whether this template's tree contains a [`TemplateNodeKind::LogFeed`] primitive.
    pub fn uses_log_feed(&self) -> bool {
        fn walk(node: &TemplateNode) -> bool {
            match &node.kind {
                TemplateNodeKind::LogFeed { .. } => true,
                TemplateNodeKind::Box { children, .. }
                | TemplateNodeKind::Row { children, .. }
                | TemplateNodeKind::Column { children, .. }
                | TemplateNodeKind::Marquee { children, .. }
                | TemplateNodeKind::DisplayTrack { children, .. } => children.iter().any(walk),
                TemplateNodeKind::List { item, .. } => walk(item),
                TemplateNodeKind::KitComponent { slots, .. } => {
                    slots.values().any(|children| children.iter().any(walk))
                }
                _ => false,
            }
        }
        walk(&self.root)
    }

    /// Whether this template's tree contains a [`TemplateNodeKind::RichTextReveal`] primitive.
    pub fn uses_rich_text_reveal(&self) -> bool {
        fn walk(node: &TemplateNode) -> bool {
            match &node.kind {
                TemplateNodeKind::RichTextReveal { .. } => true,
                TemplateNodeKind::Box { children, .. }
                | TemplateNodeKind::Row { children, .. }
                | TemplateNodeKind::Column { children, .. }
                | TemplateNodeKind::Marquee { children, .. }
                | TemplateNodeKind::DisplayTrack { children, .. }
                | TemplateNodeKind::LogFeed { children, .. } => children.iter().any(walk),
                TemplateNodeKind::List { item, .. } => walk(item),
                TemplateNodeKind::KitComponent { slots, .. } => {
                    slots.values().any(|children| children.iter().any(walk))
                }
                _ => false,
            }
        }
        walk(&self.root)
    }

    /// Recompute `used_components`, `used_namespaces`, and `used_state_keys` from all node trees.
    pub fn refresh_static_usage(&mut self) {
        let mut components = HashSet::new();
        let mut namespaces = HashSet::new();
        let mut state_keys = HashSet::new();
        collect_static_usage(
            &self.root,
            &mut components,
            &mut namespaces,
            &mut state_keys,
        );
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
    match &node.kind {
        TemplateNodeKind::Box { children, .. }
        | TemplateNodeKind::Row { children, .. }
        | TemplateNodeKind::Column { children, .. }
        | TemplateNodeKind::Marquee { children, .. } => {
            for c in children {
                collect_static_usage(c, components, namespaces, state_keys);
            }
        }
        TemplateNodeKind::Text { text, .. } => {
            record_text_template(text, namespaces, state_keys);
        }
        TemplateNodeKind::RichText { bind, .. }
        | TemplateNodeKind::RichTextReveal { bind, .. }
        | TemplateNodeKind::Image {
            source: ImageSource::Bind(bind),
            ..
        } => {
            record_binding_path(bind, namespaces, state_keys);
        }
        TemplateNodeKind::List { bind, item, .. } => {
            record_binding_path(bind, namespaces, state_keys);
            collect_static_usage(item, components, namespaces, state_keys);
        }
        TemplateNodeKind::KitComponent {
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
        TemplateNodeKind::DisplayTrack { children, .. } => {
            namespaces.insert(BindingNamespace::Dialogue);
            for c in children {
                collect_static_usage(c, components, namespaces, state_keys);
            }
        }
        TemplateNodeKind::LogFeed { feed, children, .. } => {
            match feed {
                LogFeedKind::History => {
                    namespaces.insert(BindingNamespace::History);
                }
                LogFeedKind::Danmaku => {
                    namespaces.insert(BindingNamespace::Chat);
                }
            }
            for c in children {
                collect_static_usage(c, components, namespaces, state_keys);
            }
        }
        TemplateNodeKind::Image { .. } => {}
    }
}

fn collect_node_files<'a>(
    node: &'a TemplateNode,
    out: &mut Vec<(&'static str, &'a str, FileKind)>,
) {
    match &node.kind {
        TemplateNodeKind::Image {
            source: ImageSource::Asset(path),
            fallback,
            ..
        } => {
            out.push(("templates.image.source", path.as_str(), FileKind::Image));
            if let Some(fb) = fallback {
                out.push(("templates.image.fallback", fb.as_str(), FileKind::Image));
            }
        }
        TemplateNodeKind::Image {
            fallback: Some(fb), ..
        } => {
            out.push(("templates.image.fallback", fb.as_str(), FileKind::Image));
        }
        TemplateNodeKind::Box { children, .. }
        | TemplateNodeKind::Row { children, .. }
        | TemplateNodeKind::Column { children, .. }
        | TemplateNodeKind::Marquee { children, .. }
        | TemplateNodeKind::DisplayTrack { children, .. }
        | TemplateNodeKind::LogFeed { children, .. } => {
            for c in children {
                collect_node_files(c, out);
            }
        }
        TemplateNodeKind::List { item, .. } => {
            collect_node_files(item, out);
        }
        TemplateNodeKind::KitComponent { slots, .. } => {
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
    pub pkg_id: Option<String>,
    pub templates: BTreeMap<String, TemplateSpec>,
}
