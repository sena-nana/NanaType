//! What the stylesheet declares for one part of a host tree, and how it reads
//! in the manifest's own terms.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::Arc;

use nana_ui_core::{
    AlignSpec, BackgroundImage, BorderStyle, BoxShadowSpec, ContainerType, CssGradient,
    DisplaySpec, JustifySpec, LayoutStyle, LengthSpec, LineHeightSpec, MediaEnv, OverflowSpec,
    PaintColor, PositionSpec, StyleOp, TextAlignSpec, VisibilitySpec,
};
use nanatype_model::Rgba8;
use nanatype_style::{
    CompiledSkinStyle, ContainerContext, FrameStyle, NanaStyleOp, PartNode, PartTree,
    ResolveScratch, ResolvedPartStyle, StyleResolveEnv, StyleSource,
};
use nanatype_template::{
    BorderStyleSpec, Edges, FontRole, GradientKind, GradientSpec, NineSlice, NodeLayout,
    PositionMode, ShadowSpec, SizeSpec, TextAlign, TextStyleSpec, ThemeColor,
};

use crate::{LoadedStyle, PreparedSkin};

/// What the stylesheet declares for one part.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct StylePatch {
    /// `style_ops` applied to an empty node. A field that is not an `Option`
    /// holds its initial value when nothing declares it; ask the methods below
    /// for those.
    pub layout: LayoutStyle,
    /// The same declarations in cascade order, for writing over a node that
    /// already has host values.
    pub style_ops: Vec<StyleOp>,
    pub nana_ops: Vec<NanaStyleOp>,
}

impl StylePatch {
    pub fn new(style_ops: Vec<StyleOp>, nana_ops: Vec<NanaStyleOp>) -> Self {
        let mut patch = Self {
            style_ops,
            nana_ops,
            ..Self::default()
        };
        patch.resolve_layout();
        patch
    }

    pub fn is_empty(&self) -> bool {
        self.style_ops.is_empty() && self.nana_ops.is_empty()
    }

    pub fn from_resolved(resolved: ResolvedPartStyle) -> Self {
        Self {
            layout: resolved.layout,
            style_ops: resolved.style_ops,
            nana_ops: resolved.nana_ops,
        }
    }

    /// Only the declarations that style text.
    pub fn text_only(&self) -> Self {
        Self::new(
            self.style_ops
                .iter()
                .filter(|op| {
                    matches!(
                        op,
                        StyleOp::Color(_)
                            | StyleOp::FontFamily(_)
                            | StyleOp::FontSize(_)
                            | StyleOp::FontWeight(_)
                            | StyleOp::LineHeight(_)
                            | StyleOp::LetterSpacing(_)
                            | StyleOp::TextAlign(_)
                    )
                })
                .cloned()
                .collect(),
            Vec::new(),
        )
    }

    pub fn merge_from(&mut self, other: &Self) {
        self.style_ops.extend(other.style_ops.iter().cloned());
        self.nana_ops.extend(other.nana_ops.iter().cloned());
        self.resolve_layout();
    }

    fn resolve_layout(&mut self) {
        self.layout = LayoutStyle::default();
        for op in &self.style_ops {
            op.apply(&mut self.layout);
        }
        self.layout.resolve_logical_box_edges();
    }

    /// Multiply every absolute length by `k`: text, spacing, corners, strokes,
    /// shadows and translation. Percentages and font-relative lengths follow
    /// what they are relative to.
    pub fn scale_lengths(&mut self, k: f32) {
        let scale = |value: &mut f32| *value *= k;
        let length = |value: &mut LengthSpec| {
            if let LengthSpec::Px(px) = value {
                *px *= k;
            }
        };

        for op in &mut self.style_ops {
            match op {
                StyleOp::FontSize(value)
                | StyleOp::LetterSpacing(value)
                | StyleOp::BorderRadius(value)
                | StyleOp::BorderWidth(value)
                | StyleOp::BorderTopWidth(value)
                | StyleOp::BorderRightWidth(value)
                | StyleOp::BorderBottomWidth(value)
                | StyleOp::BorderLeftWidth(value) => value.iter_mut().for_each(scale),
                StyleOp::LineHeight(Some(LineHeightSpec::Absolute(px))) => *px *= k,
                StyleOp::Gap(value)
                | StyleOp::RowGap(value)
                | StyleOp::ColumnGap(value)
                | StyleOp::Padding(value)
                | StyleOp::PaddingTop(value)
                | StyleOp::PaddingRight(value)
                | StyleOp::PaddingBottom(value)
                | StyleOp::PaddingLeft(value)
                | StyleOp::Margin(value)
                | StyleOp::MarginTop(value)
                | StyleOp::MarginRight(value)
                | StyleOp::MarginBottom(value)
                | StyleOp::MarginLeft(value)
                | StyleOp::OffsetTop(value)
                | StyleOp::OffsetRight(value)
                | StyleOp::OffsetBottom(value)
                | StyleOp::OffsetLeft(value)
                | StyleOp::Width(value)
                | StyleOp::Height(value)
                | StyleOp::MinWidth(value)
                | StyleOp::MinHeight(value)
                | StyleOp::MaxWidth(value)
                | StyleOp::MaxHeight(value)
                | StyleOp::LogicalPaddingInlineStart(value)
                | StyleOp::LogicalPaddingInlineEnd(value)
                | StyleOp::LogicalPaddingBlockStart(value)
                | StyleOp::LogicalPaddingBlockEnd(value)
                | StyleOp::LogicalMarginInlineStart(value)
                | StyleOp::LogicalMarginInlineEnd(value)
                | StyleOp::LogicalMarginBlockStart(value)
                | StyleOp::LogicalMarginBlockEnd(value)
                | StyleOp::LogicalInsetInlineStart(value)
                | StyleOp::LogicalInsetInlineEnd(value)
                | StyleOp::LogicalInsetBlockStart(value)
                | StyleOp::LogicalInsetBlockEnd(value) => value.iter_mut().for_each(length),
                StyleOp::BorderRadii(value) => {
                    value.iter_mut().flatten().for_each(length);
                }
                StyleOp::BoxShadows(shadows) => {
                    for shadow in shadows {
                        [
                            &mut shadow.offset_x,
                            &mut shadow.offset_y,
                            &mut shadow.blur_radius,
                            &mut shadow.spread_radius,
                        ]
                        .into_iter()
                        .for_each(scale);
                    }
                }
                StyleOp::TextShadows(shadows) => {
                    for shadow in shadows {
                        [
                            &mut shadow.offset_x,
                            &mut shadow.offset_y,
                            &mut shadow.blur_radius,
                        ]
                        .into_iter()
                        .for_each(scale);
                    }
                }
                StyleOp::TextStroke(Some(stroke)) => stroke.width *= k,
                StyleOp::Transform(Some(transform)) => {
                    transform.e *= k;
                    transform.f *= k;
                }
                _ => {}
            }
        }
        for op in &mut self.nana_ops {
            if let NanaStyleOp::Frame(frame) = op {
                frame.scale *= k;
            }
        }
        self.resolve_layout();
    }

    pub fn hidden(&self) -> bool {
        self.layout.hidden
            || self.layout.display == Some(DisplaySpec::None)
            || self.layout.paint.visibility == Some(VisibilitySpec::Hidden)
    }

    pub fn fill(&self) -> Option<PaintColor> {
        self.layout.paint_colors.background
    }

    /// The topmost gradient of the background, over [`Self::fill`].
    pub fn gradient(&self) -> Option<&CssGradient> {
        self.layout
            .paint
            .background_layers
            .iter()
            .find_map(|layer| match layer {
                BackgroundImage::Gradient(gradient) => Some(gradient),
                BackgroundImage::Url { .. } => None,
            })
    }

    /// One colour for a part drawn flat: the gradient's first stop, or the fill.
    pub fn flat_fill(&self) -> Option<PaintColor> {
        match self.gradient() {
            Some(CssGradient::Linear(gradient)) => gradient.stops.first().map(|stop| stop.color),
            Some(CssGradient::Radial(gradient)) => gradient.stops.first().map(|stop| stop.color),
            None => self.fill(),
        }
    }

    /// The declared border colour. A host surface paints all four sides in
    /// one: the first that is declared when they differ.
    pub fn border_color(&self) -> Option<PaintColor> {
        let colors = &self.layout.paint_colors;
        colors
            .border
            .or(colors.border_top)
            .or(colors.border_right)
            .or(colors.border_bottom)
            .or(colors.border_left)
    }

    /// Declared border widths over `base`, `[top, right, bottom, left]`;
    /// `None` when no side has one.
    pub fn border_widths(&self, base: [f32; 4]) -> Option<[f32; 4]> {
        let sides = &self.layout.border_sides;
        let declared = [
            sides.top_width,
            sides.right_width,
            sides.bottom_width,
            sides.left_width,
        ]
        .map(|side| side.or(self.layout.border_width));
        declared
            .iter()
            .any(Option::is_some)
            .then(|| std::array::from_fn(|side| declared[side].unwrap_or(base[side])))
    }

    pub fn border_style(&self) -> Option<BorderStyleSpec> {
        self.layout.border_style.and_then(border_style_spec)
    }

    pub fn radii(&self) -> Option<[f32; 4]> {
        let mut px = [0.0; 4];
        for (slot, value) in px.iter_mut().zip(self.layout.paint.border_radii?) {
            *slot = length_px(value)?;
        }
        Some(px)
    }

    pub fn padding(&self) -> Option<Edges> {
        layout_padding(&self.layout)
    }

    pub fn align_items(&self) -> Option<AlignSpec> {
        self.style_ops.iter().rev().find_map(|op| match op {
            StyleOp::AlignItems(align) => Some(*align),
            _ => None,
        })
    }

    pub fn justify_content(&self) -> Option<JustifySpec> {
        self.style_ops.iter().rev().find_map(|op| match op {
            StyleOp::JustifyContent(justify) => Some(*justify),
            _ => None,
        })
    }

    pub fn text_align(&self) -> Option<TextAlign> {
        self.style_ops.iter().rev().find_map(|op| match op {
            StyleOp::TextAlign(align) => Some(text_align(*align)),
            _ => None,
        })
    }

    /// The declared family; `body`, `name` and `accent` name the skin's fonts.
    pub fn font_family(&self, skin: &PreparedSkin) -> Option<String> {
        let family = self.layout.text_ext.font_family.as_ref()?;
        let skin_font = font_role(family).and_then(|role| skin.fonts.role(role).families.first());
        Some(skin_font.unwrap_or(family).clone())
    }

    /// The declared line height as a multiple of `font_size`.
    pub fn line_height(&self, font_size: f32) -> Option<f32> {
        Some(match self.layout.line_height? {
            LineHeightSpec::Relative(value) => value,
            LineHeightSpec::Absolute(px) => px / font_size.max(1.0),
        })
    }

    pub fn apply_to_layout(&self, out: &mut NodeLayout) {
        let layout = &self.layout;
        let px = |length: Option<LengthSpec>| length.and_then(length_px);
        out.width = layout.width.and_then(size_spec).or(out.width);
        out.height = layout.height.and_then(size_spec).or(out.height);
        out.min_width = px(layout.min_width).or(out.min_width);
        out.max_width = px(layout.max_width).or(out.max_width);
        out.min_height = px(layout.min_height).or(out.min_height);
        out.max_height = px(layout.max_height).or(out.max_height);
        if let Some(padding) = layout_padding(layout) {
            out.padding = padding.into();
        }
        if let Some(margin) = layout_margin(layout) {
            out.margin = margin.into();
        }
        out.flex_grow = layout.flex_grow.or(out.flex_grow);
        out.flex_shrink = layout.flex_shrink.or(out.flex_shrink);
        out.clip |=
            layout.overflow_x == OverflowSpec::Hidden || layout.overflow_y == OverflowSpec::Hidden;
        if matches!(
            layout.position,
            PositionSpec::Absolute | PositionSpec::Fixed
        ) {
            out.position = PositionMode::Absolute;
        }
        if let Some(inset) = layout_inset(layout) {
            out.inset = inset.into();
        }
        if let Some(z_index) = layout.z_index.and_then(|value| i16::try_from(value).ok()) {
            out.z_index = z_index;
        }
        out.opacity = layout.opacity.unwrap_or(out.opacity);
    }

    pub fn apply_to_text(&self, out: &mut TextStyleSpec) {
        let text = &self.layout.text_ext;
        if let Some(font) = text.font_family.as_deref().and_then(font_role) {
            out.font = font;
        }
        if let Some(color) = self.layout.paint_colors.color {
            out.color = theme_color(color);
        }
        out.size = self.layout.font_size.unwrap_or(out.size);
        out.line_height = self.line_height(out.size).unwrap_or(out.line_height);
        out.letter_spacing = text.letter_spacing.unwrap_or(out.letter_spacing);
        out.align = self.text_align().or(out.align);
    }
}

thread_local! {
    /// Reuse the resolver's best-match vector across host part lookups on the
    /// UI thread. A nested resolution falls back to a local scratch instead of
    /// borrowing recursively.
    static HOST_RESOLVE_SCRATCH: RefCell<ResolveScratch> =
        RefCell::new(ResolveScratch::default());
}

pub fn resolve_part_with_scratch(
    style: &CompiledSkinStyle,
    tree: &PartTree,
    target: &[usize],
    env: &StyleResolveEnv,
) -> Option<ResolvedPartStyle> {
    HOST_RESOLVE_SCRATCH.with(|cell| match cell.try_borrow_mut() {
        Ok(mut scratch) => style
            .resolve_path_with_scratch(tree, target, env, &mut scratch)
            .ok()
            .flatten(),
        Err(_) => style.resolve_path(tree, target, env).ok().flatten(),
    })
}

/// The environment the parts of a host tree resolve in, and the root's own
/// style, which it depends on.
pub fn host_part_env(
    style: &nanatype_style::CompiledSkinStyle,
    tree: &PartTree,
    size: [f32; 2],
    reduced_motion: bool,
) -> (StyleResolveEnv, StylePatch) {
    let [width, height] = size.map(|value| value.max(0.0));
    let mut env = StyleResolveEnv {
        media: MediaEnv {
            width,
            height,
            reduced_motion: if reduced_motion {
                nana_ui_core::MediaReducedMotion::Reduce
            } else {
                nana_ui_core::MediaReducedMotion::NoPreference
            },
            ..Default::default()
        },
        ..Default::default()
    };
    env.container = Some(ContainerContext {
        name: None,
        container_type: nana_ui_core::ContainerType::Size,
        width,
        height,
    });

    // Resolve the dialogue/root part first: authored container-name and
    // container-type declarations decide which box descendants query. The
    // scene host measures the root part as the current window box.
    let root_patch = resolve_part_with_scratch(style, tree, &[], &env)
        .map(StylePatch::from_resolved)
        .unwrap_or_default();
    let (container_type, names) = container_declaration(&root_patch);
    if container_type == nana_ui_core::ContainerType::Normal {
        env.container = None;
        env.container_ancestors.clear();
    } else if names.is_empty() {
        env.container = Some(ContainerContext {
            name: None,
            container_type,
            width,
            height,
        });
        env.container_ancestors.clear();
    } else {
        let mut contexts = names.into_iter().map(|name| ContainerContext {
            name: Some(name),
            container_type,
            width,
            height,
        });
        env.container = contexts.next();
        env.container_ancestors = contexts.collect();
    }

    (env, root_patch)
}

pub fn resolve_host_part_style(
    skin: &PreparedSkin,
    tag: &str,
    part: &str,
    states: BTreeMap<String, String>,
    size: [f32; 2],
    reduced_motion: bool,
) -> StylePatch {
    let style = skin.compiled_style();
    let Some(contract) = skin.part_registry.contract_id_by_tag(tag) else {
        return StylePatch::default();
    };
    let lineage = skin.part_registry.lineage(contract, part);
    debug_assert!(!lineage.is_empty(), "{tag} has no part {part}");
    let Some((tree, target)) = PartTree::chain(
        lineage
            .into_iter()
            .map(|part| PartNode::new(part).with_states(states.clone())),
    ) else {
        return StylePatch::default();
    };
    let (env, root_patch) = host_part_env(style, &tree, size, reduced_motion);

    let mut patch = if target.is_empty() {
        root_patch
    } else {
        resolve_part_with_scratch(style, &tree, &target, &env)
            .map(StylePatch::from_resolved)
            .unwrap_or_default()
    };
    qualify_patch_resources(&mut patch, &skin.style);
    // The nameplate scale multiplies whatever the cascade decided, which no
    // declaration can express.
    if let Some(scale) = skin.name_scale
        && tag == "nana-dialogue"
        && part.starts_with("nameplate")
    {
        patch.scale_lengths(scale);
    }
    patch
}

/// Extract the standard container declaration from a resolved part patch.
/// An undeclared component/part is an implicit `size` container because the
/// NanaType host exposes its own box as the query container.
pub fn container_declaration(patch: &StylePatch) -> (ContainerType, Vec<Arc<str>>) {
    let mut container_type = ContainerType::Size;
    let mut names = Vec::new();
    for op in &patch.style_ops {
        match op {
            StyleOp::ContainerType(value) => container_type = *value,
            StyleOp::ContainerName(value) => {
                names = value.iter().map(|name| Arc::from(name.as_str())).collect();
            }
            _ => {}
        }
    }
    (container_type, names)
}

pub fn host_part_states<'a>(
    size: [f32; 2],
    reduced_motion: bool,
    extra: impl IntoIterator<Item = (&'static str, &'a str)>,
) -> BTreeMap<String, String> {
    let [width, height] = size;
    let mut states = BTreeMap::new();
    states.insert(
        "width-class".into(),
        if width < 320.0 {
            "narrow"
        } else if width < 720.0 {
            "regular"
        } else {
            "wide"
        }
        .into(),
    );
    states.insert(
        "height-class".into(),
        if height < 240.0 {
            "short"
        } else if height < 480.0 {
            "regular"
        } else {
            "tall"
        }
        .into(),
    );
    states.insert(
        "orientation".into(),
        if (width - height).abs() < 1.0 {
            "square"
        } else if width > height {
            "landscape"
        } else {
            "portrait"
        }
        .into(),
    );
    states.insert(
        "reduced-motion".into(),
        if reduced_motion { "true" } else { "false" }.into(),
    );
    states.insert("visible".into(), "true".into());
    for name in ["hover", "active", "focus", "focus-visible", "selected"] {
        states.insert(name.into(), "false".into());
    }
    for (name, value) in extra {
        states.insert(name.into(), value.into());
    }
    states
}

pub fn contour_preset(kind: nanatype_style::ContourKind) -> nanatype_template::ContourPreset {
    use nanatype_style::ContourKind as K;
    use nanatype_template::ContourPreset as P;
    match kind {
        K::Rounded => P::Rounded,
        K::Orbit => P::Orbit,
        K::Hud => P::Hud,
        K::Parchment => P::Parchment,
        K::Cinema => P::Cinema,
        K::Rpg => P::Rpg,
        K::Slant => P::Slant,
        K::Cloud => P::Cloud,
        K::Chat => P::Chat,
        K::Comic => P::Comic,
        K::Terminal => P::Terminal,
        K::Pixel => P::Pixel,
        K::Sakura => P::Sakura,
        K::Ink => P::Ink,
        K::Ribbon => P::Ribbon,
        K::Seal => P::Seal,
    }
}

pub fn rgba8(color: PaintColor) -> Rgba8 {
    let [r, g, b, a] = color
        .to_srgb()
        .map(|value| (value.clamp(0.0, 1.0) * 255.0).round() as u8);
    Rgba8::rgba(r, g, b, a)
}

pub fn theme_color(color: PaintColor) -> ThemeColor {
    ThemeColor::Rgba(rgba8(color))
}

pub fn gradient_spec(gradient: &CssGradient) -> GradientSpec {
    match gradient {
        CssGradient::Linear(gradient) => GradientSpec {
            kind: GradientKind::Linear,
            angle: gradient.angle_deg,
            center: [50.0, 50.0],
            circle: false,
            stops: gradient
                .stops
                .iter()
                .map(|stop| (stop.position, theme_color(stop.color)))
                .collect(),
        },
        CssGradient::Radial(gradient) => GradientSpec {
            kind: GradientKind::Radial,
            angle: 180.0,
            center: [
                length_percent(gradient.center[0]).unwrap_or(50.0),
                length_percent(gradient.center[1]).unwrap_or(50.0),
            ],
            circle: gradient.circle,
            stops: gradient
                .stops
                .iter()
                .map(|stop| (stop.position, theme_color(stop.color)))
                .collect(),
        },
    }
}

pub fn shadow_spec(shadow: &BoxShadowSpec) -> ShadowSpec {
    ShadowSpec {
        color: theme_color(shadow.color),
        dx: shadow.offset_x,
        dy: shadow.offset_y,
        blur: shadow.blur_radius,
        spread: shadow.spread_radius,
        inset: shadow.inset,
    }
}

fn border_style_spec(style: BorderStyle) -> Option<BorderStyleSpec> {
    match style {
        BorderStyle::Solid => Some(BorderStyleSpec::Solid),
        BorderStyle::Dashed => Some(BorderStyleSpec::Dashed),
        BorderStyle::Dotted => Some(BorderStyleSpec::Dotted),
        BorderStyle::None | BorderStyle::Unsupported => None,
    }
}

fn size_spec(length: LengthSpec) -> Option<SizeSpec> {
    match length {
        LengthSpec::Px(value) => Some(SizeSpec::Px(value)),
        LengthSpec::Percent(value) => Some(SizeSpec::Percent(value)),
        LengthSpec::Fill => Some(SizeSpec::Fill),
        LengthSpec::Auto | LengthSpec::Shrink | LengthSpec::MaxContent | LengthSpec::FitContent => {
            Some(SizeSpec::Auto)
        }
        _ => None,
    }
}

pub fn length_px(length: LengthSpec) -> Option<f32> {
    match length {
        LengthSpec::Px(value) => Some(value),
        _ => None,
    }
}

fn length_percent(length: LengthSpec) -> Option<f32> {
    match length {
        LengthSpec::Percent(value) => Some(value),
        _ => None,
    }
}

fn layout_padding(layout: &LayoutStyle) -> Option<Edges> {
    if layout.padding.is_some()
        || layout.padding_top.is_some()
        || layout.padding_right.is_some()
        || layout.padding_bottom.is_some()
        || layout.padding_left.is_some()
    {
        let uniform = layout.padding.and_then(length_px).unwrap_or(0.0);
        return Some(Edges {
            top: layout.padding_top.and_then(length_px).unwrap_or(uniform),
            right: layout.padding_right.and_then(length_px).unwrap_or(uniform),
            bottom: layout.padding_bottom.and_then(length_px).unwrap_or(uniform),
            left: layout.padding_left.and_then(length_px).unwrap_or(uniform),
        });
    }
    None
}

fn layout_margin(layout: &LayoutStyle) -> Option<Edges> {
    if layout.margin.is_some()
        || layout.margin_top.is_some()
        || layout.margin_right.is_some()
        || layout.margin_bottom.is_some()
        || layout.margin_left.is_some()
    {
        let uniform = layout.margin.and_then(length_px).unwrap_or(0.0);
        return Some(Edges {
            top: layout.margin_top.and_then(length_px).unwrap_or(uniform),
            right: layout.margin_right.and_then(length_px).unwrap_or(uniform),
            bottom: layout.margin_bottom.and_then(length_px).unwrap_or(uniform),
            left: layout.margin_left.and_then(length_px).unwrap_or(uniform),
        });
    }
    None
}

fn layout_inset(layout: &LayoutStyle) -> Option<Edges> {
    if layout.offset_top.is_none()
        && layout.offset_right.is_none()
        && layout.offset_bottom.is_none()
        && layout.offset_left.is_none()
    {
        return None;
    }
    Some(Edges {
        top: layout.offset_top.and_then(length_px).unwrap_or(0.0),
        right: layout.offset_right.and_then(length_px).unwrap_or(0.0),
        bottom: layout.offset_bottom.and_then(length_px).unwrap_or(0.0),
        left: layout.offset_left.and_then(length_px).unwrap_or(0.0),
    })
}

fn text_align(align: TextAlignSpec) -> TextAlign {
    match align {
        TextAlignSpec::Start | TextAlignSpec::Left | TextAlignSpec::Justify => TextAlign::Start,
        TextAlignSpec::Center => TextAlign::Center,
        TextAlignSpec::End | TextAlignSpec::Right => TextAlign::End,
    }
}

pub(crate) fn font_role(family: &str) -> Option<FontRole> {
    match family.trim().to_ascii_lowercase().as_str() {
        "body" | "--font-body" => Some(FontRole::Body),
        "name" | "--font-name" => Some(FontRole::Name),
        "accent" | "--font-accent" => Some(FontRole::Accent),
        _ => None,
    }
}

pub fn qualify_patch_resources(patch: &mut StylePatch, style: &LoadedStyle) {
    for op in &mut patch.nana_ops {
        match op {
            NanaStyleOp::Frame(frame) => {
                if let Some(resource) = &mut frame.resource {
                    qualify_resource(resource, style);
                }
            }
            NanaStyleOp::Decor(decor) => {
                qualify_resource(&mut decor.resource, style);
            }
            NanaStyleOp::DecorSpec(decor) => {
                if let Some(resource) = &mut decor.resource {
                    qualify_resource(resource, style);
                }
                if let Some(source) = &mut decor.shader {
                    qualify_source(source, style);
                }
            }
            NanaStyleOp::ClearDecor => {}
            NanaStyleOp::Material(material) => {
                qualify_source(&mut material.source, style);
            }
            NanaStyleOp::Shader(shader) => {
                qualify_source(&mut shader.source, style);
            }
            NanaStyleOp::Motion(_) | NanaStyleOp::Contour(_) | NanaStyleOp::Motif(_) => {}
        }
    }
    for op in &mut patch.style_ops {
        match op {
            StyleOp::BackgroundLayers(layers) => {
                for layer in layers {
                    qualify_background_url(layer, style);
                }
            }
            StyleOp::BorderImage(Some(border)) => {
                qualify_background_url(&mut border.source, style);
            }
            StyleOp::ContentImage(Some(image)) => {
                qualify_background_url(image, style);
            }
            StyleOp::Mask(Some(nana_ui_core::MaskImage::Url(url))) => {
                if let Some(qualified) = qualify_loaded_url(url, style) {
                    *url = qualified;
                }
            }
            _ => {}
        }
    }
}

fn qualify_background_url(image: &mut BackgroundImage, style: &LoadedStyle) {
    if let BackgroundImage::Url { url, .. } = image
        && let Some(qualified) = qualify_loaded_url(url, style)
    {
        *url = qualified;
    }
}

fn qualify_loaded_url(url: &str, style: &LoadedStyle) -> Option<String> {
    style
        .compiled
        .resource_refs()
        .iter()
        .zip(style.resource_paths.iter())
        .rev()
        .find(|(resource, _)| resource.path.as_ref() == url)
        .map(|(_, path)| path.clone())
}

fn qualify_source(source: &mut StyleSource, style: &LoadedStyle) {
    if let StyleSource::Resource(resource) = source {
        qualify_resource(resource, style);
    }
}

fn qualify_resource(resource: &mut nanatype_style::StyleResourceRef, style: &LoadedStyle) {
    if let Some(path) = style.resource_path(resource) {
        resource.path = path.into();
    }
}

/// The nine-slice image `-nt-frame` draws; `None` for `-nt-frame: none`.
pub fn nine_slice(frame: &FrameStyle) -> Option<NineSlice> {
    let slice = frame.slice.map_or([0; 4], |values| {
        values.map(|value| length_px(value).unwrap_or(0.0).max(0.0).round() as u32)
    });
    Some(NineSlice {
        image: frame.resource.as_ref()?.path.to_string(),
        slice,
        fill: frame.fill,
        scale: frame.scale,
        repeat: frame.repeat,
        layout_inset: frame.layout_inset,
    })
}
