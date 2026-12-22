use std::sync::Arc;

use nana_ui_core::{BorderStyle, BoxShadowSpec, CssGradient, LengthSpec, PaintColor};
use nana_ui_css::{CompiledAnimation, CompiledTransition, Span};

use crate::contract::CapabilityGroup;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum StyleResourceKind {
    Image,
    Font,
    Shader,
    Material,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum StyleResourceRole {
    BackgroundImage,
    BorderImage,
    MaskImage,
    Font,
    Other,
    Frame,
    Decor,
    Shader,
    Material,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct StyleResourceRef {
    /// Package stylesheet that declared this reference.
    pub file: Arc<str>,
    pub kind: StyleResourceKind,
    pub role: StyleResourceRole,
    pub path: Arc<str>,
    /// Originating CSS declaration, retained for package diagnostics and audits.
    pub property: Arc<str>,
    pub span: Span,
}

impl StyleResourceRef {
    pub const MAX_PATH_BYTES: usize = 512;

    /// Validate a package-relative resource reference.
    ///
    /// CSS compilation cannot inspect package contents, so this enforces the
    /// lexical boundary only: a non-empty relative path without schemes,
    /// parent traversal, control characters, or an excessive byte length.
    pub fn new(
        file: impl Into<Arc<str>>,
        kind: StyleResourceKind,
        role: StyleResourceRole,
        path: impl Into<Arc<str>>,
        property: impl Into<Arc<str>>,
        span: Span,
    ) -> Result<Self, String> {
        let path = path.into();
        let reference = Self {
            file: file.into(),
            kind,
            role,
            path,
            property: property.into(),
            span,
        };
        reference.validate()?;
        Ok(reference)
    }

    /// Re-run lexical validation without discarding origin metadata.
    pub fn validate(&self) -> Result<(), String> {
        let path = &self.path;
        if path.is_empty() {
            return Err("resource reference is empty".into());
        }
        if path.len() > Self::MAX_PATH_BYTES {
            return Err(format!(
                "resource reference exceeds {} bytes",
                Self::MAX_PATH_BYTES
            ));
        }
        let relative = if let Some(rest) = path.strip_prefix("pkg:") {
            let Some((package, relative)) = rest.split_once('/') else {
                return Err(format!(
                    "cross-package resource `{path}` must use `pkg:<package>/<path>`"
                ));
            };
            if package.is_empty()
                || package.len() > 64
                || !package.bytes().all(|byte| {
                    byte.is_ascii_lowercase()
                        || byte.is_ascii_digit()
                        || matches!(byte, b'.' | b'-' | b'_')
                })
            {
                return Err(format!("invalid package id in resource `{path}`"));
            }
            relative
        } else {
            path.as_ref()
        };
        if relative.starts_with('/')
            || relative.starts_with('\\')
            || relative.contains('\\')
            || relative.contains("://")
            || relative.contains(':')
        {
            return Err(format!(
                "resource reference `{path}` must be package-relative without a scheme"
            ));
        }
        if relative.chars().any(char::is_control) {
            return Err("resource reference contains a control character".into());
        }
        if relative
            .split('/')
            .any(|segment| segment.is_empty() || segment == "." || segment == "..")
        {
            return Err(format!(
                "resource reference `{path}` contains an empty, `.`, or parent-traversal segment"
            ));
        }
        Ok(())
    }

    /// Stable dependency/export key for package fingerprints.
    pub fn dependency_key(&self) -> (StyleResourceKind, &str) {
        (self.kind, self.path.as_ref())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ShaderTarget {
    Fill,
    Border,
    Overlay,
    Mask,
    Artwork,
}

impl ShaderTarget {
    pub fn parse(value: &str) -> Option<Self> {
        match value.to_ascii_lowercase().as_str() {
            "fill" => Some(Self::Fill),
            "border" => Some(Self::Border),
            "overlay" => Some(Self::Overlay),
            "mask" => Some(Self::Mask),
            "artwork" => Some(Self::Artwork),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Fill => "fill",
            Self::Border => "border",
            Self::Overlay => "overlay",
            Self::Mask => "mask",
            Self::Artwork => "artwork",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StyleSource {
    Resource(StyleResourceRef),
    Named(Arc<str>),
    None,
}

impl StyleSource {
    pub fn resource(&self) -> Option<&StyleResourceRef> {
        match self {
            Self::Resource(resource) => Some(resource),
            Self::Named(_) | Self::None => None,
        }
    }

    pub fn resource_mut(&mut self) -> Option<&mut StyleResourceRef> {
        match self {
            Self::Resource(resource) => Some(resource),
            Self::Named(_) | Self::None => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct FrameStyle {
    pub resource: Option<StyleResourceRef>,
    /// Optional 1/2/3/4-value nine-slice insets, stored in CSS top/right/
    /// bottom/left order after expansion.
    pub slice: Option<[LengthSpec; 4]>,
    pub fill: bool,
    pub scale: f32,
    pub repeat: bool,
    pub layout_inset: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DecorStyle {
    pub resource: StyleResourceRef,
    pub anchor: Option<DecorAnchor>,
    pub size: Option<LengthSpec>,
    pub opacity: Option<f32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum DecorLayerStyle {
    Below,
    #[default]
    Above,
}

impl DecorLayerStyle {
    pub fn parse(value: &str) -> Option<Self> {
        match value.to_ascii_lowercase().as_str() {
            "below" => Some(Self::Below),
            "above" => Some(Self::Above),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum DecorWhenStyle {
    #[default]
    Always,
    Speaker,
    Display,
}

impl DecorWhenStyle {
    pub fn parse(value: &str) -> Option<Self> {
        match value.to_ascii_lowercase().as_str() {
            "always" => Some(Self::Always),
            "speaker" => Some(Self::Speaker),
            "display" => Some(Self::Display),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum DecorFontStyle {
    Body,
    Name,
    #[default]
    Accent,
}

impl DecorFontStyle {
    pub fn parse(value: &str) -> Option<Self> {
        match value.to_ascii_lowercase().as_str() {
            "body" => Some(Self::Body),
            "name" => Some(Self::Name),
            "accent" => Some(Self::Accent),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DecorMotionKindStyle {
    Float,
    Breathe,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DecorMotionStyle {
    pub kind: DecorMotionKindStyle,
    pub period_s: f32,
    pub amplitude: f32,
    pub phase: f32,
}

impl Default for DecorMotionStyle {
    fn default() -> Self {
        Self {
            kind: DecorMotionKindStyle::Float,
            period_s: 6.0,
            amplitude: 0.1,
            phase: 0.0,
        }
    }
}

/// Full semantic decoration emitted by `-nt-decor: decor(...)`.
///
/// Every visual field is typed here. The host translates this directly into
/// its scene `DecorSpec`; no CSS text or TOML visual table is consulted.
#[derive(Debug, Clone, PartialEq)]
pub struct DecorSpecStyle {
    pub resource: Option<StyleResourceRef>,
    pub motif: Option<MotifKind>,
    pub contour: Option<ContourKind>,
    pub shader: Option<StyleSource>,
    pub material: Option<Arc<str>>,
    pub border_material: Option<Arc<str>>,
    pub layer: DecorLayerStyle,
    pub anchor: Option<DecorAnchor>,
    pub offset: [LengthSpec; 2],
    pub size: [LengthSpec; 2],
    pub inset: Option<[LengthSpec; 4]>,
    pub color: Option<PaintColor>,
    pub radius: Option<LengthSpec>,
    pub border_color: Option<PaintColor>,
    pub border_width: Option<LengthSpec>,
    pub border_widths: Option<[LengthSpec; 4]>,
    pub border_style: Option<BorderStyle>,
    pub gradient: Option<CssGradient>,
    pub radii: Option<[LengthSpec; 4]>,
    pub shadows: Vec<BoxShadowSpec>,
    pub polygon: Vec<[f32; 2]>,
    pub rotate_deg: f32,
    pub opacity: Option<f32>,
    pub text: String,
    pub text_color: Option<PaintColor>,
    pub text_size: Option<LengthSpec>,
    pub font: DecorFontStyle,
    pub when: DecorWhenStyle,
    pub motion: Option<DecorMotionStyle>,
    pub aspect_ratio: Option<f32>,
    pub max_fraction: Option<[f32; 2]>,
    pub min_window: Option<[f32; 2]>,
}

impl Default for DecorSpecStyle {
    fn default() -> Self {
        Self {
            resource: None,
            motif: None,
            contour: None,
            shader: None,
            material: None,
            border_material: None,
            layer: DecorLayerStyle::Above,
            anchor: None,
            offset: [LengthSpec::Px(0.0); 2],
            size: [LengthSpec::Px(16.0); 2],
            inset: None,
            color: None,
            radius: None,
            border_color: None,
            border_width: None,
            border_widths: None,
            border_style: None,
            gradient: None,
            radii: None,
            shadows: Vec::new(),
            polygon: Vec::new(),
            rotate_deg: 0.0,
            opacity: None,
            text: String::new(),
            text_color: None,
            text_size: None,
            font: DecorFontStyle::Accent,
            when: DecorWhenStyle::Always,
            motion: None,
            aspect_ratio: None,
            max_fraction: None,
            min_window: None,
        }
    }
}

/// Attachment anchor for a part-local decoration layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DecorAnchor {
    TopLeft,
    Top,
    TopRight,
    Left,
    Center,
    Right,
    BottomLeft,
    Bottom,
    BottomRight,
}

impl DecorAnchor {
    pub fn parse(value: &str) -> Option<Self> {
        match value.to_ascii_lowercase().as_str() {
            "top-left" => Some(Self::TopLeft),
            "top" => Some(Self::Top),
            "top-right" => Some(Self::TopRight),
            "left" => Some(Self::Left),
            "center" => Some(Self::Center),
            "right" => Some(Self::Right),
            "bottom-left" => Some(Self::BottomLeft),
            "bottom" => Some(Self::Bottom),
            "bottom-right" => Some(Self::BottomRight),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::TopLeft => "top-left",
            Self::Top => "top",
            Self::TopRight => "top-right",
            Self::Left => "left",
            Self::Center => "center",
            Self::Right => "right",
            Self::BottomLeft => "bottom-left",
            Self::Bottom => "bottom",
            Self::BottomRight => "bottom-right",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ShaderStyle {
    pub source: StyleSource,
    pub target: ShaderTarget,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MaterialStyle {
    pub source: StyleSource,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct MotionStyle {
    /// Standard CSS transitions lowered once by NanaUI.
    pub transitions: Vec<CompiledTransition>,
    /// Standard CSS animations lowered once by NanaUI.
    pub animations: Vec<CompiledAnimation>,
    /// Named NanaType motion preset supplied by `-nt-motion`.
    pub preset: Option<Arc<str>>,
    pub duration_ms: Option<f32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ContourKind {
    Rounded,
    Orbit,
    Hud,
    Parchment,
    Cinema,
    Rpg,
    Slant,
    Cloud,
    Chat,
    Comic,
    Terminal,
    Pixel,
    Sakura,
    Ink,
    Ribbon,
    Seal,
}

impl ContourKind {
    pub const ALL: [Self; 16] = [
        Self::Rounded,
        Self::Orbit,
        Self::Hud,
        Self::Parchment,
        Self::Cinema,
        Self::Rpg,
        Self::Slant,
        Self::Cloud,
        Self::Chat,
        Self::Comic,
        Self::Terminal,
        Self::Pixel,
        Self::Sakura,
        Self::Ink,
        Self::Ribbon,
        Self::Seal,
    ];

    pub fn parse(value: &str) -> Option<Self> {
        let key = value.to_ascii_lowercase();
        Self::ALL.into_iter().find(|kind| kind.as_str() == key)
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Rounded => "rounded",
            Self::Orbit => "orbit",
            Self::Hud => "hud",
            Self::Parchment => "parchment",
            Self::Cinema => "cinema",
            Self::Rpg => "rpg",
            Self::Slant => "slant",
            Self::Cloud => "cloud",
            Self::Chat => "chat",
            Self::Comic => "comic",
            Self::Terminal => "terminal",
            Self::Pixel => "pixel",
            Self::Sakura => "sakura",
            Self::Ink => "ink",
            Self::Ribbon => "ribbon",
            Self::Seal => "seal",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MotifKind {
    Rose,
    Moon,
    Leaf,
    Jellyfish,
    Lantern,
    CitrusSlice,
    Orbit,
    Sparkle,
    Blossom,
    Petal,
    Flourish,
    Rays,
    Halftone,
    Fold,
    Circuit,
    Paper,
}

impl MotifKind {
    pub const ALL: [Self; 16] = [
        Self::Rose,
        Self::Moon,
        Self::Leaf,
        Self::Jellyfish,
        Self::Lantern,
        Self::CitrusSlice,
        Self::Orbit,
        Self::Sparkle,
        Self::Blossom,
        Self::Petal,
        Self::Flourish,
        Self::Rays,
        Self::Halftone,
        Self::Fold,
        Self::Circuit,
        Self::Paper,
    ];

    pub fn parse(value: &str) -> Option<Self> {
        let key = value.to_ascii_lowercase().replace('_', "-");
        Self::ALL.into_iter().find(|kind| kind.as_str() == key)
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Rose => "rose",
            Self::Moon => "moon",
            Self::Leaf => "leaf",
            Self::Jellyfish => "jellyfish",
            Self::Lantern => "lantern",
            Self::CitrusSlice => "citrus-slice",
            Self::Orbit => "orbit",
            Self::Sparkle => "sparkle",
            Self::Blossom => "blossom",
            Self::Petal => "petal",
            Self::Flourish => "flourish",
            Self::Rays => "rays",
            Self::Halftone => "halftone",
            Self::Fold => "fold",
            Self::Circuit => "circuit",
            Self::Paper => "paper",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ContourStyle {
    pub kind: ContourKind,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MotifStyle {
    pub kind: MotifKind,
}

/// NanaType-specific style operations that are outside NanaUI's standard CSS
/// property model.
#[derive(Debug, Clone, PartialEq)]
#[allow(clippy::large_enum_variant)]
pub enum NanaStyleOp {
    Frame(FrameStyle),
    Decor(DecorStyle),
    DecorSpec(DecorSpecStyle),
    ClearDecor,
    Shader(ShaderStyle),
    Material(MaterialStyle),
    Motion(MotionStyle),
    Contour(ContourStyle),
    Motif(MotifStyle),
}

impl NanaStyleOp {
    /// Every resource this operation points at.
    pub fn resources_mut(&mut self) -> impl Iterator<Item = &mut StyleResourceRef> {
        let found = match self {
            Self::Frame(frame) => [frame.resource.as_mut(), None],
            Self::Decor(decor) => [Some(&mut decor.resource), None],
            Self::DecorSpec(decor) => [
                decor.resource.as_mut(),
                decor.shader.as_mut().and_then(StyleSource::resource_mut),
            ],
            Self::Shader(shader) => [shader.source.resource_mut(), None],
            Self::Material(material) => [material.source.resource_mut(), None],
            _ => [None, None],
        };
        found.into_iter().flatten()
    }

    pub fn capability_group(&self) -> CapabilityGroup {
        match self {
            Self::Frame(_) => CapabilityGroup::Frame,
            Self::Decor(_) | Self::DecorSpec(_) | Self::ClearDecor => CapabilityGroup::Decor,
            Self::Shader(_) => CapabilityGroup::Shader,
            Self::Material(_) => CapabilityGroup::Material,
            Self::Motion(_) => CapabilityGroup::Motion,
            Self::Contour(_) => CapabilityGroup::Contour,
            Self::Motif(_) => CapabilityGroup::Motif,
        }
    }
}
