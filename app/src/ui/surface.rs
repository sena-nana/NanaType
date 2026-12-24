//! Painting the skin's shapes. The dialogue box, the name plate, history
//! bubbles, decorations and tails all describe themselves as a [`Surface`],
//! and [`Surface::apply`] is the one place that writes NanaUI paint fields,
//! so every shape supports the same fills, gradients, borders and shadows.

use nana_ui::runtime::view::{AnyView, El, IntoView, widget};
use nana_ui_core::{
    BackgroundImage, BackgroundImageFit, BackgroundPosition, BackgroundRepeat, BorderImageSlice,
    BorderImageSpec, BorderStyle, BoxShadowSpec, ClipPath, ClipPoint, CssGradient, GradientStop,
    LayoutStyle, LengthSpec, LinearGradient, PaintTransform, RadialGradient, TextShadowSpec,
    TextStrokeSpec,
};
use nanatype_model::Rgba8;
use nanatype_skin::{PreparedSkin, Skin};
use nanatype_template::{
    BorderStyleSpec, DecorLayer, DecorSpec, DesignSystem, GradientKind, GradientSpec, NineSlice,
    ShadowSpec, ShapeSpec, SurfaceSpec, TextAlign, TextShadowSpec as SkinShadow,
    TextStrokeSpec as SkinStroke, TextStyleSpec, ThemeColor,
};

use super::c;
#[path = "surface_painter.rs"]
mod painter;
pub use painter::SurfacePainter;

use std::hash::{Hash, Hasher};
use std::sync::Arc;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Border {
    /// `[top, right, bottom, left]`.
    pub widths: [f32; 4],
    pub color: [f32; 4],
    pub style: BorderStyleSpec,
}

fn hash_f32<H: Hasher>(v: f32, state: &mut H) {
    // Normalize -0.0 to +0.0 so PartialEq-equal floats hash identically.
    (if v == 0.0 { 0.0f32 } else { v }).to_bits().hash(state);
}

fn hash_f32s<H: Hasher>(slice: &[f32], state: &mut H) {
    for &v in slice {
        hash_f32(v, state);
    }
}

fn hash_paint_color<H: Hasher>(c: nana_ui_core::PaintColor, state: &mut H) {
    match c {
        nana_ui_core::PaintColor::Srgb { rgba } => {
            0u8.hash(state);
            hash_f32s(&rgba, state);
        }
        nana_ui_core::PaintColor::Oklch { l, c, h, alpha } => {
            1u8.hash(state);
            hash_f32(l, state);
            hash_f32(c, state);
            h.is_some().hash(state);
            if let Some(h) = h {
                hash_f32(h, state);
            }
            hash_f32(alpha, state);
        }
        nana_ui_core::PaintColor::Hsv { h, s, v, alpha } => {
            2u8.hash(state);
            hash_f32s(&[h, s, v, alpha], state);
        }
        nana_ui_core::PaintColor::LinearScRgb { channels, alpha } => {
            3u8.hash(state);
            hash_f32s(&channels, state);
            hash_f32(alpha, state);
        }
        nana_ui_core::PaintColor::ThemeRole { role } => {
            4u8.hash(state);
            role.hash(state);
        }
        nana_ui_core::PaintColor::ThemeMix(mix) => {
            5u8.hash(state);
            mix.hash(state);
        }
        nana_ui_core::PaintColor::ThemePair(pair) => {
            6u8.hash(state);
            pair.hash(state);
        }
    }
}

fn hash_length<H: Hasher>(len: LengthSpec, state: &mut H) {
    std::mem::discriminant(&len).hash(state);
    match len {
        LengthSpec::Px(v) | LengthSpec::Percent(v) | LengthSpec::Em(v) | LengthSpec::Rem(v) => {
            hash_f32(v, state);
        }
        LengthSpec::Viewport { axis, value } => {
            std::mem::discriminant(&axis).hash(state);
            hash_f32(value, state);
        }
        LengthSpec::PercentOffset { offset_q7, percent } => {
            offset_q7.hash(state);
            hash_f32(percent, state);
        }
        LengthSpec::Calc(c) => c.hash(state),
        LengthSpec::Fill
        | LengthSpec::Shrink
        | LengthSpec::Auto
        | LengthSpec::MinContent
        | LengthSpec::MaxContent => {}
        _ => {}
    }
}

fn hash_background<H: Hasher>(bg: &BackgroundImage, state: &mut H) {
    match bg {
        BackgroundImage::Gradient(CssGradient::Linear(g)) => {
            0u8.hash(state);
            hash_f32(g.angle_deg, state);
            g.stops.len().hash(state);
            for s in &g.stops {
                hash_f32(s.position, state);
                hash_paint_color(s.color, state);
            }
        }
        BackgroundImage::Gradient(CssGradient::Radial(g)) => {
            1u8.hash(state);
            g.circle.hash(state);
            for c in g.center {
                hash_length(c, state);
            }
            g.stops.len().hash(state);
            for s in &g.stops {
                hash_f32(s.position, state);
                hash_paint_color(s.color, state);
            }
        }
        BackgroundImage::Url {
            url,
            fit,
            size_width,
            size_height,
            position,
            repeat,
            sampling,
        } => {
            2u8.hash(state);
            url.hash(state);
            std::mem::discriminant(fit).hash(state);
            size_width.is_some().hash(state);
            if let Some(w) = size_width {
                hash_length(*w, state);
            }
            size_height.is_some().hash(state);
            if let Some(h) = size_height {
                hash_length(*h, state);
            }
            hash_length(position.x, state);
            hash_length(position.y, state);
            std::mem::discriminant(repeat).hash(state);
            std::mem::discriminant(sampling).hash(state);
        }
    }
}

fn hash_tail<H: Hasher>(t: &nanatype_skin::TailSpec, state: &mut H) {
    std::mem::discriminant(&t.side).hash(state);
    hash_f32s(&[t.at, t.width, t.length, t.lean], state);
    t.color.is_some().hash(state);
    if let Some(c) = t.color {
        std::mem::discriminant(&c).hash(state);
        if let ThemeColor::Rgba(rgba) = c {
            [rgba.r, rgba.g, rgba.b, rgba.a].hash(state);
        }
    }
    t.shadow.hash(state);
}

impl Hash for Border {
    fn hash<H: Hasher>(&self, state: &mut H) {
        hash_f32s(&self.widths, state);
        hash_f32s(&self.color, state);
        std::mem::discriminant(&self.style).hash(state);
    }
}

/// Everything a skin can paint on one node.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Surface {
    pub material: Option<nana_ui_core::MaterialRef>,
    pub border_material: Option<nana_ui_core::MaterialRef>,
    /// Part-local WGSL programs attached by compiled `-nt-shader` operations.
    pub shader_effects: Vec<nanatype_pkg::ShaderEffect>,
    pub contour: Option<nanatype_template::ContourPreset>,
    pub motif: Option<nanatype_template::MotifPreset>,
    pub tail: Option<nanatype_skin::TailSpec>,
    pub fill: Option<[f32; 4]>,
    pub gradient: Option<BackgroundImage>,
    /// `[top_left, top_right, bottom_right, bottom_left]`.
    pub radii: [f32; 4],
    pub border: Option<Border>,
    pub shadows: Vec<BoxShadowSpec>,
    /// A nine-slice image and its drawn border widths; replaces fill and border.
    pub frame: Option<(BorderImageSpec, [f32; 4])>,
    /// Polygon clip, points in percent of the node.
    pub polygon: Option<Vec<[f32; 2]>>,
    pub rotate_deg: f32,
    pub opacity: Option<f32>,
    pub motion: Option<SurfaceMotion>,
    pub css_decor: Vec<CssDecor>,
}

#[derive(Debug, Clone)]
pub struct SurfaceMotion {
    pub style: Arc<nanatype_style::CompiledSkinStyle>,
    pub animations: Vec<nanatype_style::CompiledAnimation>,
    pub transitions: Vec<nana_ui::runtime::view::Implicit>,
}

impl PartialEq for SurfaceMotion {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.style, &other.style)
            && self.animations == other.animations
            && self.transitions == other.transitions
    }
}

#[derive(Debug, Clone)]
pub struct CssDecor {
    pub skin: Arc<PreparedSkin>,
    pub spec: DecorSpec,
    pub image_url: Option<String>,
}

impl PartialEq for CssDecor {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.skin, &other.skin)
            && self.spec == other.spec
            && self.image_url == other.image_url
    }
}

impl Hash for Surface {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.material.as_ref().map(|m| m.key()).hash(state);
        self.border_material.as_ref().map(|m| m.key()).hash(state);
        self.shader_effects.len().hash(state);
        for effect in &self.shader_effects {
            effect.shader.hash(state);
            (effect.target as u8).hash(state);
        }
        self.contour.map(|c| c as u8).hash(state);
        self.motif.map(|m| m as u8).hash(state);
        self.tail.is_some().hash(state);
        if let Some(t) = &self.tail {
            hash_tail(t, state);
        }
        self.fill.is_some().hash(state);
        if let Some(fill) = self.fill {
            hash_f32s(&fill, state);
        }
        self.gradient.is_some().hash(state);
        if let Some(bg) = &self.gradient {
            hash_background(bg, state);
        }
        hash_f32s(&self.radii, state);
        self.border.hash(state);
        self.shadows.len().hash(state);
        for s in &self.shadows {
            hash_f32s(
                &[s.offset_x, s.offset_y, s.blur_radius, s.spread_radius],
                state,
            );
            hash_paint_color(s.color, state);
            s.inset.hash(state);
        }
        self.frame.is_some().hash(state);
        if let Some((spec, widths)) = &self.frame {
            hash_background(&spec.source, state);
            for slice in spec.slice {
                match slice {
                    BorderImageSlice::Number(v) => {
                        0u8.hash(state);
                        hash_f32(v, state);
                    }
                    BorderImageSlice::Percent(v) => {
                        1u8.hash(state);
                        hash_f32(v, state);
                    }
                }
            }
            spec.fill.hash(state);
            hash_f32s(widths, state);
        }
        self.polygon.is_some().hash(state);
        if let Some(poly) = &self.polygon {
            poly.len().hash(state);
            for pt in poly {
                hash_f32s(pt, state);
            }
        }
        hash_f32(self.rotate_deg, state);
        self.opacity.is_some().hash(state);
        if let Some(opacity) = self.opacity {
            hash_f32(opacity, state);
        }
        self.motion.is_some().hash(state);
        self.css_decor.len().hash(state);
    }
}

/// Tagged surface rendering variant (precedence: Frame > Motif > Contour > StyledBox).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum SurfaceKind<'a> {
    Frame {
        spec: &'a BorderImageSpec,
        widths: [f32; 4],
    },
    Motif(nanatype_template::MotifPreset),
    Contour(nanatype_template::ContourPreset),
    StyledBox,
}

pub fn gradient(skin: &Skin, g: &GradientSpec) -> BackgroundImage {
    gradient_with(g, |color| skin.color(color))
}

fn gradient_with(
    g: &GradientSpec,
    resolve: impl Fn(ThemeColor) -> nanatype_model::Rgba8,
) -> BackgroundImage {
    let stops = g
        .stops
        .iter()
        .map(|(position, color)| GradientStop {
            position: *position,
            color: nana_ui_core::PaintColor::srgb(c(resolve(*color))),
        })
        .collect();
    BackgroundImage::Gradient(match g.kind {
        GradientKind::Linear => CssGradient::Linear(LinearGradient {
            angle_deg: g.angle,
            stops,
        }),
        GradientKind::Radial => CssGradient::Radial(RadialGradient {
            circle: g.circle,
            center: g.center.map(LengthSpec::Percent),
            stops,
        }),
    })
}

pub fn shadow(skin: &Skin, s: &ShadowSpec) -> BoxShadowSpec {
    shadow_with(s, |color| skin.color(color))
}

fn shadow_with(
    s: &ShadowSpec,
    resolve: impl Fn(ThemeColor) -> nanatype_model::Rgba8,
) -> BoxShadowSpec {
    BoxShadowSpec {
        offset_x: s.dx,
        offset_y: s.dy,
        blur_radius: s.blur,
        spread_radius: s.spread,
        color: nana_ui_core::PaintColor::srgb(c(resolve(s.color))),
        inset: s.inset,
    }
}

fn shadows(skin: &Skin, list: &[ShadowSpec]) -> Vec<BoxShadowSpec> {
    list.iter().map(|s| shadow(skin, s)).collect()
}

/// A nine-slice frame and the border widths it is drawn with (`slice × scale`).
pub fn nine_slice(frame: &NineSlice, url: String) -> (BorderImageSpec, [f32; 4]) {
    let mut spec = BorderImageSpec::from_source(BackgroundImage::url(url));
    spec.slice = frame.slice.map(|v| BorderImageSlice::Number(v as f32));
    spec.fill = frame.fill;
    (
        spec,
        if frame.layout_inset {
            frame.slice.map(|v| v as f32 * frame.scale)
        } else {
            [0.; 4]
        },
    )
}

/// A real outline behind the glyphs.
pub fn text_stroke(l: &mut LayoutStyle, s: &SkinStroke) {
    l.paint.text_stroke = Some(TextStrokeSpec {
        width: s.width,
        color: Some(nana_ui_core::PaintColor::srgb(c(s.color))),
    });
    l.paint.paint_order_stroke_first = true;
}

pub fn text_shadow(l: &mut LayoutStyle, s: &SkinShadow) {
    l.paint.text_shadows = vec![TextShadowSpec {
        offset_x: s.dx,
        offset_y: s.dy,
        blur_radius: s.blur,
        color: nana_ui_core::PaintColor::srgb(c(s.color)),
    }];
}

fn set_border_widths(l: &mut LayoutStyle, [t, r, b, left]: [f32; 4]) {
    l.border_sides.top_width = Some(t);
    l.border_sides.right_width = Some(r);
    l.border_sides.bottom_width = Some(b);
    l.border_sides.left_width = Some(left);
}

impl Surface {
    pub fn materials(mut self, enabled: bool) -> Self {
        if !enabled {
            self.material = None;
            self.border_material = None;
        }
        self
    }

    /// Keep only external drop shadows (and their corner radii) when a
    /// `ShaderTarget::Artwork` program owns the box canvas, clearing the static
    /// frame, fill, gradient, border, contour, material, and inset shadows.
    pub fn artwork_shell(self) -> Self {
        let shadows: Vec<_> = self.shadows.into_iter().filter(|s| !s.inset).collect();
        let radii = if shadows.is_empty() {
            [0.0; 4]
        } else {
            self.radii
        };
        Self {
            shadows,
            radii,
            ..Self::default()
        }
    }

    /// A fill with the shape fields every part shares.
    fn shaped(
        skin: &PreparedSkin,
        fill: Option<ThemeColor>,
        shape: &ShapeSpec,
        radius: f32,
        border: Option<ThemeColor>,
        border_width: f32,
        materials_enabled: bool,
    ) -> Self {
        let widths = shape.border_widths(border_width);
        Self {
            material: materials_enabled
                .then(|| super::materials::resolve(skin, shape.material.as_deref()))
                .flatten(),
            border_material: materials_enabled
                .then(|| super::materials::resolve(skin, shape.border_material.as_deref()))
                .flatten(),
            contour: shape.contour,
            fill: fill.map(|f| c(skin.color(f))),
            gradient: shape.gradient.as_ref().map(|g| gradient(skin, g)),
            radii: shape.radii(radius),
            border: border
                .filter(|_| widths.iter().any(|w| *w > 0.0))
                .map(|color| Border {
                    widths,
                    color: c(skin.color(color)),
                    style: shape.border_style,
                }),
            shadows: shadows(skin, &shape.shadows),
            ..Self::default()
        }
    }
}

struct SurfaceSpecInput<'a> {
    fill_rgba: Option<Rgba8>,
    border_rgba: Option<Rgba8>,
    border_width: f32,
    shape: &'a ShapeSpec,
    radius: f32,
    frame: Option<&'a nanatype_template::NineSlice>,
    frame_url: Option<String>,
    gradient: Option<BackgroundImage>,
    shadows: Vec<BoxShadowSpec>,
    materials_enabled: bool,
}

impl Surface {
    fn build_from_spec(skin: &PreparedSkin, input: SurfaceSpecInput<'_>) -> Self {
        let SurfaceSpecInput {
            fill_rgba,
            border_rgba,
            border_width,
            shape,
            radius,
            frame,
            frame_url,
            gradient,
            shadows,
            materials_enabled,
        } = input;
        let widths = shape.border_widths(border_width);
        let fill_color = fill_rgba.filter(|rgba| rgba.a > 0).map(c);
        let border = border_rgba
            .filter(|rgba| rgba.a > 0 && widths.iter().any(|w| *w > 0.0))
            .map(|color| Border {
                widths,
                color: c(color),
                style: shape.border_style,
            });
        let material = materials_enabled
            .then(|| super::materials::resolve(skin, shape.material.as_deref()))
            .flatten();
        let border_material = materials_enabled
            .then(|| super::materials::resolve(skin, shape.border_material.as_deref()))
            .flatten();

        if shape.material.is_some() {
            let mut surface = Self {
                material,
                border_material,
                contour: shape.contour,
                fill: fill_color,
                gradient,
                radii: shape.radii(radius),
                border,
                shadows,
                ..Self::default()
            };
            if let Some(url) = frame_url {
                surface.gradient = Some(BackgroundImage::url_with_fit(
                    url,
                    BackgroundImageFit::Stretch,
                ));
            }
            return surface;
        }

        if let Some(f) = frame
            && let Some(url) = frame_url.clone()
        {
            let (border_image, mut frame_widths) = nine_slice(f, url);
            if !f.layout_inset {
                frame_widths = [0.0; 4];
            }
            return Self {
                fill: (!f.fill).then_some(fill_rgba.map(c)).flatten(),
                frame: Some((border_image, frame_widths)),
                radii: shape.radii(radius),
                shadows: shadows.into_iter().filter(|s| f.fill || !s.inset).collect(),
                ..Self::default()
            };
        }

        let mut surface = Self {
            material,
            border_material,
            contour: shape.contour,
            fill: fill_color,
            gradient,
            radii: shape.radii(radius),
            border,
            shadows,
            ..Self::default()
        };
        if let Some(url) = frame_url {
            surface.gradient = Some(BackgroundImage::url_with_fit(
                url,
                BackgroundImageFit::Stretch,
            ));
        }
        surface
    }

    /// Build a [`Surface`] from a universal [`DesignSystem`] [`SurfaceSpec`].
    pub fn from_design_surface(
        skin: &PreparedSkin,
        ds: &DesignSystem,
        spec: &SurfaceSpec,
        dynamic_accent: Option<nanatype_model::Rgba8>,
        frame_url: Option<String>,
        materials_enabled: bool,
    ) -> Self {
        let resolve_color = |tc: ThemeColor| {
            nanatype_skin::resolve_color_with_skin(ds, tc, dynamic_accent, Some(skin))
        };
        let fill_rgba = resolve_color(spec.color);
        let border_rgba = resolve_color(spec.border_color);
        let all_shadows: Vec<BoxShadowSpec> = spec
            .shape
            .shadows
            .iter()
            .map(|sh| shadow_with(sh, resolve_color))
            .collect();

        let grad = spec
            .shape
            .gradient
            .as_ref()
            .map(|g| gradient_with(g, resolve_color));

        Self::build_from_spec(
            skin,
            SurfaceSpecInput {
                fill_rgba: Some(fill_rgba),
                border_rgba: Some(border_rgba),
                border_width: spec.border_width,
                shape: &spec.shape,
                radius: spec.radius,
                frame: spec.frame.as_ref(),
                frame_url,
                gradient: grad,
                shadows: all_shadows,
                materials_enabled,
            },
        )
    }

    pub fn decor_for(skin: &PreparedSkin, d: &DecorSpec, materials_enabled: bool) -> Self {
        Self {
            motif: d.motif,
            polygon: (d.polygon.len() >= 3).then(|| d.polygon.clone()),
            rotate_deg: d.rotate,
            opacity: (d.opacity < 1.0).then_some(d.opacity),
            ..Self::shaped(
                skin,
                d.color,
                &d.shape,
                d.radius,
                d.border_color,
                d.border_width,
                materials_enabled,
            )
        }
    }

    pub fn decor(skin: &PreparedSkin, d: &DecorSpec) -> Self {
        Self::decor_for(skin, d, true)
    }

    /// Artwork uses the same placement and transforms as vector decorations.
    pub fn decor_image_for(
        skin: &PreparedSkin,
        d: &DecorSpec,
        image_url: Option<String>,
        materials_enabled: bool,
    ) -> Self {
        let mut surface = Self::decor_for(skin, d, materials_enabled);
        if let Some(url) = image_url {
            surface.fill = None;
            surface.motif = None;
            surface.contour = None;
            surface.polygon = None;
            let mut image = BackgroundImage::url_with_fit(url, BackgroundImageFit::Contain);
            if let BackgroundImage::Url {
                repeat, position, ..
            } = &mut image
            {
                *repeat = BackgroundRepeat::NoRepeat;
                *position = BackgroundPosition::center();
            }
            surface.gradient = Some(image);
        }
        surface
    }

    pub fn decor_image(skin: &PreparedSkin, d: &DecorSpec, image_url: Option<String>) -> Self {
        Self::decor_image_for(skin, d, image_url, true)
    }

    /// The shape a decoration's program covers: what the decoration draws, or
    /// its whole box when it draws nothing, so a program can stand alone.
    pub fn program_coverage(mut self) -> Self {
        let draws = self.fill.is_some_and(|fill| fill[3] > 0.0)
            || self.gradient.is_some()
            || self.border.is_some()
            || self.border_material.is_some()
            || self.material.is_some()
            || !matches!(self.kind(), SurfaceKind::StyledBox);
        if !draws {
            self.fill = Some([1.0; 4]);
        }
        self
    }

    /// One triangle of a tail.
    pub fn tail_part(color: [f32; 4], points: &[[f32; 2]]) -> Self {
        Self {
            fill: Some(color),
            polygon: Some(points.to_vec()),
            ..Self::default()
        }
    }

    /// Write this surface into `l`. Leaves position, size and padding alone.
    pub fn apply(&self, l: &mut LayoutStyle) {
        l.paint.background_material = self.material.clone();
        l.paint.border_material = self.border_material.clone();
        // Surface owns these fields. Clear them even when changing routes on
        // the same retained node (image -> path -> ordinary box, for example).
        l.paint_colors.background = None;
        l.paint.background_layers.clear();
        l.paint.border_image = None;
        l.paint_colors.border = None;
        l.border_style = None;
        set_border_widths(l, [0.0; 4]);
        l.border_radius = Some(self.radii[0]);
        l.paint.border_radii = (self.radii.iter().any(|r| *r != self.radii[0]))
            .then(|| self.radii.map(LengthSpec::Px));
        match self.kind() {
            SurfaceKind::Frame { spec, widths } => {
                if !spec.fill {
                    l.paint_colors.background = (self.fill).map(nana_ui_core::PaintColor::srgb);
                }
                l.paint.border_image = Some(spec.clone());
                set_border_widths(l, widths);
            }
            SurfaceKind::Motif(_) | SurfaceKind::Contour(_) | SurfaceKind::StyledBox => {
                l.paint_colors.background = (self.fill).map(nana_ui_core::PaintColor::srgb);
                l.paint.background_layers = self.gradient.clone().into_iter().collect();
                if let Some(b) = &self.border {
                    set_border_widths(l, b.widths);
                    l.paint_colors.border = Some(nana_ui_core::PaintColor::srgb(b.color));
                    l.border_style = Some(match b.style {
                        BorderStyleSpec::Solid => BorderStyle::Solid,
                        BorderStyleSpec::Dashed => BorderStyle::Dashed,
                        BorderStyleSpec::Dotted => BorderStyle::Dotted,
                    });
                }
            }
        }
        // External shadows belong to the box, including an image-backed box.
        l.paint.box_shadows = self.shadows.clone();
        l.paint.clip_path = self
            .polygon
            .as_ref()
            .filter(|_| !self.is_vector())
            .map(|pts| {
                ClipPath::Polygon(
                    pts.iter()
                        .map(|p| ClipPoint {
                            x: LengthSpec::Percent(p[0]),
                            y: LengthSpec::Percent(p[1]),
                        })
                        .collect(),
                )
            });
        l.transforms.transform =
            (self.rotate_deg != 0.0).then(|| affine(0.0, 0.0, self.rotate_deg, 1.0));
        l.opacity = self.opacity;
    }

    pub fn contour_radius(&self) -> f32 {
        self.radii.into_iter().fold(0.0_f32, f32::max)
    }

    pub fn is_vector(&self) -> bool {
        matches!(self.kind(), SurfaceKind::Contour(_) | SurfaceKind::Motif(_))
    }

    pub fn integrates_tail(&self) -> bool {
        matches!(self.kind(), SurfaceKind::Contour(_)) && self.tail.is_some()
    }

    pub(super) fn kind(&self) -> SurfaceKind<'_> {
        if let Some((spec, widths)) = &self.frame {
            SurfaceKind::Frame {
                spec,
                widths: *widths,
            }
        } else if let Some(motif) = self.motif {
            SurfaceKind::Motif(motif)
        } else if let Some(contour) = self.contour {
            SurfaceKind::Contour(contour)
        } else {
            SurfaceKind::StyledBox
        }
    }

    pub(super) fn border_width(&self) -> f32 {
        self.border
            .as_ref()
            .map_or(0.0, |b| b.widths.into_iter().fold(0.0_f32, f32::max))
    }

    pub(super) fn contour_path(&self, size: [f32; 2]) -> Option<nanatype_skin::ShapePath> {
        let SurfaceKind::Contour(contour) = self.kind() else {
            return None;
        };
        Some(nanatype_skin::contour_path(
            contour,
            size,
            self.contour_radius(),
            self.border_width() * 0.5,
            self.tail.as_ref(),
        ))
    }

    /// The one attachment path for live views, history, and thumbnails.
    /// Keeping layout border widths preserves the legacy text viewport.
    pub fn stack(&self, stack: nana_ui::runtime::Stack) -> nana_ui::runtime::Stack {
        let stack = stack.with_layout(|l| self.apply(l));
        let mut style = stack.node_style();
        // A retained node can return to a legacy or image skin on hot reload.
        style.painter = self
            .is_vector()
            .then(|| SurfacePainter::new(self.clone()).into());
        stack.style(style)
    }

    pub fn optional_stack(
        surface: Option<&Self>,
        stack: nana_ui::runtime::Stack,
    ) -> nana_ui::runtime::Stack {
        match surface {
            Some(s) => s.stack(stack),
            None => stack,
        }
    }

    /// Actual path bounds, including an integrated tail, before rotation.
    pub fn paint_bounds(&self, size: [f32; 2]) -> [f32; 4] {
        match self.kind() {
            SurfaceKind::Frame { .. } | SurfaceKind::StyledBox => [0.0, 0.0, size[0], size[1]],
            SurfaceKind::Motif(motif) => {
                let paths = nanatype_skin::motif_paths(motif, size);
                let mut bounds = [0.0, 0.0, size[0], size[1]];
                for p in paths {
                    if let Some([x, y, w, h]) = p.path.bounds() {
                        let pad = p.stroke_width * 0.5;
                        let right = (bounds[0] + bounds[2]).max(x + w + pad);
                        let bottom = (bounds[1] + bounds[3]).max(y + h + pad);
                        bounds[0] = bounds[0].min(x - pad);
                        bounds[1] = bounds[1].min(y - pad);
                        bounds[2] = right - bounds[0];
                        bounds[3] = bottom - bounds[1];
                    }
                }
                bounds
            }
            SurfaceKind::Contour(_) => {
                let width = self.border_width();
                let p = self.contour_path(size).expect("contour route");
                p.bounds()
                    .map(|[x, y, w, h]| [x - width * 0.5, y - width * 0.5, w + width, h + width])
                    .unwrap_or([0.0; 4])
            }
        }
    }
}

/// Translate by `(dx, dy)`, rotating (degrees clockwise) and scaling about
/// the transform origin.
pub fn affine(dx: f32, dy: f32, deg: f32, scale: f32) -> PaintTransform {
    let (s, co) = deg.to_radians().sin_cos();
    PaintTransform {
        a: co * scale,
        b: s * scale,
        c: -s * scale,
        d: co * scale,
        e: dx,
        f: dy,
    }
}

/// `percent`% of the parent plus `px`, as a NanaUI length.
pub fn calc(percent: f32, px: f32) -> LengthSpec {
    if percent == 0.0 {
        LengthSpec::Px(px)
    } else if px == 0.0 {
        LengthSpec::Percent(percent)
    } else {
        LengthSpec::percent_offset(percent, px)
    }
}

/// Apply a universal [`DesignSystem`] [`TextStyleSpec`] onto a [`LayoutStyle`].
#[allow(clippy::too_many_arguments)]
pub fn apply_text_style(
    l: &mut LayoutStyle,
    skin: &PreparedSkin,
    ds: &DesignSystem,
    style: &TextStyleSpec,
    dynamic_accent: Option<nanatype_model::Rgba8>,
    override_color: Option<ThemeColor>,
    override_size: Option<f32>,
    override_align: Option<TextAlign>,
    materials_enabled: bool,
) {
    let font_spec = skin.fonts.role(style.font);
    if let Some(family) = font_spec.families.first() {
        l.text_ext.font_family = Some(family.clone());
    }
    l.font_weight = Some(font_spec.weight);
    l.font_size = Some(override_size.unwrap_or(style.size));
    l.line_height = Some(nana_ui_core::LineHeightSpec::Relative(style.line_height));
    if style.letter_spacing != 0.0 {
        l.text_ext.letter_spacing = Some(style.letter_spacing);
    }
    l.paint.text_material = materials_enabled
        .then(|| super::materials::resolve(skin, style.material.as_deref()))
        .flatten();
    let resolved_color = nanatype_skin::resolve_color_with_skin(
        ds,
        override_color.unwrap_or(style.color),
        dynamic_accent,
        Some(skin),
    );
    let color_alpha = ((f32::from(resolved_color.a) * style.opacity.clamp(0.0, 1.0)).round() as u8)
        .min(resolved_color.a);
    l.paint_colors.color = Some(nana_ui_core::PaintColor::srgb(c(
        resolved_color.with_alpha(color_alpha)
    )));
    if let Some(stroke) = &style.stroke {
        text_stroke(l, stroke);
    }
    if let Some(shadow) = &style.shadow {
        text_shadow(l, shadow);
    }
    if let Some(align) = override_align.or(style.align) {
        l.text_align = match align {
            TextAlign::Start => nana_ui_core::TextAlignSpec::Start,
            TextAlign::Center => nana_ui_core::TextAlignSpec::Center,
            TextAlign::End => nana_ui_core::TextAlignSpec::End,
        };
    }
}

pub fn len(l: nanatype_template::Len) -> LengthSpec {
    match l {
        nanatype_template::Len::Px(v) => LengthSpec::Px(v),
        nanatype_template::Len::Percent(v) => LengthSpec::Percent(v),
    }
}

/// Update `stack` layout and vector [`SurfacePainter`] together on reactive restyles.
pub fn restyle_surface(stack: &mut nana_ui::runtime::Stack, surf: &Surface) {
    let mut style = stack.node_style();
    surf.apply(std::sync::Arc::make_mut(&mut style.layout));
    let had_painter = style.painter.is_some();
    let needs_painter = surf.is_vector();
    if needs_painter || had_painter {
        style.painter = needs_painter.then(|| SurfacePainter::new(surf.clone()).into());
    }
    *stack = stack.clone().style(style);
}

/// Ordered child layers inside a surface-backed container.
///
/// The layer order is authoritative across all declarative primitives, Skin Kit
/// components, dialogue frames, and log surfaces:
/// `below_decor` -> `below_shaders` -> `content` -> `above_shaders` -> `above_decor` -> `extra_overlays`.
#[derive(Default)]
pub struct SurfaceLayers {
    pub below_decor: Vec<AnyView>,
    pub below_shaders: Vec<AnyView>,
    pub content: Vec<AnyView>,
    pub above_shaders: Vec<AnyView>,
    pub above_decor: Vec<AnyView>,
    pub extra_overlays: Vec<AnyView>,
}

impl SurfaceLayers {
    pub fn with_content(content: Vec<AnyView>) -> Self {
        Self {
            content,
            ..Self::default()
        }
    }

    pub fn into_views(self) -> Vec<AnyView> {
        let cap = self.below_decor.len()
            + self.below_shaders.len()
            + self.content.len()
            + self.above_shaders.len()
            + self.above_decor.len()
            + self.extra_overlays.len();
        let mut all = Vec::with_capacity(cap);
        all.extend(self.below_decor);
        all.extend(self.below_shaders);
        all.extend(self.content);
        all.extend(self.above_shaders);
        all.extend(self.above_decor);
        all.extend(self.extra_overlays);
        all
    }
}

/// Build a surface-styled [`nana_ui::runtime::Stack`] with `layout_fn` applied
/// after the surface's paint and vector [`SurfacePainter`].
pub fn surface_stack(
    surface: Option<&Surface>,
    base_stack: nana_ui::runtime::Stack,
    layout_fn: impl FnOnce(&mut LayoutStyle),
) -> nana_ui::runtime::Stack {
    Surface::optional_stack(surface, base_stack).with_layout(layout_fn)
}

/// Unified surface container builder with ordered [`SurfaceLayers`], optional
/// keyed identity, and an element customizer for bindings/events/refs.
pub fn render_surface_with_layers_by(
    surface: Option<&Surface>,
    base_stack: nana_ui::runtime::Stack,
    layout_fn: impl FnOnce(&mut LayoutStyle),
    key: Option<String>,
    mut layers: SurfaceLayers,
    customize: impl FnOnce(El<nana_ui::runtime::Stack>) -> El<nana_ui::runtime::Stack>,
) -> AnyView {
    if let Some(surface) = surface {
        for decor in &surface.css_decor {
            let view = super::scene::display_track::decor(
                &decor.skin,
                &decor.spec,
                None::<fn() -> bool>,
                decor.image_url.clone(),
                true,
            );
            match decor.spec.layer {
                DecorLayer::Below => layers.below_decor.push(view),
                DecorLayer::Above => layers.above_decor.push(view),
            }
        }
    }
    render_surface_with_layers_exact_by(surface, base_stack, layout_fn, key, layers, customize)
}

/// Build a surface container with an explicitly supplied layer list.
///
/// Unlike [`render_surface_with_layers_by`], this does not implicitly project
/// `Surface::css_decor` into the child list. It is the execution seam for
/// callers that own dynamic decoration/shader layers and must replace them
/// without rebuilding the component subtree.
pub fn render_surface_with_layers_exact_by(
    surface: Option<&Surface>,
    base_stack: nana_ui::runtime::Stack,
    layout_fn: impl FnOnce(&mut LayoutStyle),
    key: Option<String>,
    layers: SurfaceLayers,
    customize: impl FnOnce(El<nana_ui::runtime::Stack>) -> El<nana_ui::runtime::Stack>,
) -> AnyView {
    let stack = surface_stack(surface, base_stack, layout_fn);
    let motion_node = surface
        .and_then(|surface| surface.motion.as_ref())
        .and_then(|motion| {
            crate::ui::scene::style_runtime::css_animation_node(
                Arc::clone(&motion.style),
                motion.animations.clone(),
            )
        });
    let transitions = surface
        .and_then(|surface| surface.motion.as_ref())
        .map(|motion| motion.transitions.clone())
        .unwrap_or_default();
    let mut el = widget(stack);
    if !transitions.is_empty() {
        el = el.animate(transitions);
    }
    if let Some(node) = motion_node {
        el = el.node_ref(node);
    }
    let mut el = customize(el);
    if let Some(k) = key {
        el = el.key(k);
    }
    el.children(layers.into_views()).into_any()
}

/// Unified surface container builder for static surface containers.
pub fn render_surface_with_layers(
    surface: Option<&Surface>,
    base_stack: nana_ui::runtime::Stack,
    layout_fn: impl FnOnce(&mut LayoutStyle),
    key: Option<String>,
    layers: SurfaceLayers,
) -> AnyView {
    render_surface_with_layers_by(surface, base_stack, layout_fn, key, layers, |el| el)
}

#[cfg(test)]
mod tests {
    use super::super::test_skin::{self, box_surface_at};
    use super::*;
    use nanatype_template::NineSlice;

    const PLATE: &[u8] = include_bytes!("../../../crates/skin/builtin/vanilla/still.png");
    const PLATE_FRAME: &str =
        r#"-nt-frame: nine-slice("frame.png", 8px) fill scale(1) no-repeat no-layout-inset;"#;
    const GRADIENT_BOX: &str = r#"nana-dialogue[part="box"] {
        background: linear-gradient(180deg, #ffffff, #000000);
        border-radius: 4px 18px 18px 18px;
        box-shadow: inset 0 0 0 1px #000000, 0 0 12px #ffffff, 0 4px 0 #000000;
    }"#;

    fn recoloured() -> nanatype_settings::SkinOverrides {
        nanatype_settings::SkinOverrides {
            palette: nanatype_settings::SkinPalette {
                surface: Some(Rgba8::rgb(1, 2, 3)),
                ..Default::default()
            },
            ..Default::default()
        }
    }

    #[test]
    fn builtin_vector_frames_contain_their_text_viewports() {
        let registry = nanatype_skin::SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
        let mut checked = 0;
        for entry in registry.entries() {
            let skin = entry.skin.as_ref().unwrap();
            for region in [skin.dialogue.region, [300.0, 1200.0]] {
                let surface = box_surface_at(skin, region);
                let Some(contour) = surface.contour else {
                    continue;
                };
                checked += 1;
                let d = skin.resolve_dialogue((region[0], region[1])).dialogue;
                let [mt, mr, mb, ml] = d.box_.margin.to_trbl();
                let size = [
                    (region[0] - ml - mr) * d.box_.width_fraction,
                    region[1] - mt - mb,
                ];
                let path = painter::paint_path(&nanatype_skin::contour_path(
                    contour,
                    size,
                    surface.contour_radius(),
                    0.0,
                    surface.tail.as_ref(),
                ));
                let [l, t, r, b] = d.padding.to_ltrb();
                for point in [
                    [l, t],
                    [size[0] - r, t],
                    [l, size[1] - b],
                    [size[0] - r, size[1] - b],
                    [size[0] * 0.5, size[1] * 0.5],
                ] {
                    assert!(
                        path.contains(point),
                        "{} {region:?}: text corner {point:?} is outside its frame",
                        entry.id
                    );
                }
            }
        }
        assert!(checked > 0, "no built-in draws an outline");
    }

    #[test]
    fn painter_cache_tracks_the_entire_resolved_surface() {
        use nana_ui::runtime::Painter;
        let base = Surface {
            contour: Some(nanatype_template::ContourPreset::Cloud),
            fill: Some([1.0, 0.8, 0.9, 0.95]),
            radii: [24.0; 4],
            ..Default::default()
        };
        let key = SurfacePainter::new(base.clone()).paint_key();
        assert_eq!(key, SurfacePainter::new(base.clone()).paint_key());
        let mut changes = vec![base.clone(); 5];
        changes[0].contour = Some(nanatype_template::ContourPreset::Comic);
        changes[1].fill = Some([1.0, 0.7, 0.9, 0.95]);
        changes[2].motif = Some(nanatype_template::MotifPreset::Petal);
        changes[3].tail = Some(nanatype_skin::TailSpec::default());
        changes[4].shadows = vec![shadow(
            &PreparedSkin::default(),
            &ShadowSpec {
                color: Rgba8::BLACK.into(),
                dx: 4.0,
                dy: 0.0,
                blur: 0.0,
                spread: 0.0,
                inset: false,
            },
        )];
        for changed in changes {
            assert_ne!(key, SurfacePainter::new(changed).paint_key());
        }
    }

    #[test]
    fn nine_slice_frames_keep_precedence_and_do_not_integrate_a_second_tail() {
        let look = |frame: &str, tail: &str| {
            Arc::new(test_skin::skin(
                "[dialogue.tail]\nat = 0.5\n",
                &format!(
                    r#"nana-dialogue[part="box"] {{
                        background-color: #ffffff;
                        box-shadow: 4px 4px 0 #000000;
                        -nt-contour: rounded;
                        {frame}
                    }}
                    nana-dialogue[part="tail"] {{ {tail} }}"#
                ),
                &[("frame.png", PLATE)],
            ))
        };
        let size = [920.0, 220.0];
        let framed = box_surface_at(&look(PLATE_FRAME, ""), size);
        assert!(!framed.is_vector() && !framed.integrates_tail());
        assert!(
            !framed.shadows.is_empty(),
            "external shadow lost under baked plate"
        );
        let mut layout = LayoutStyle::default();
        framed.apply(&mut layout);
        assert_eq!(layout.paint.box_shadows, framed.shadows);
        assert_eq!(layout.border_sides.top_width, Some(0.));
        let (image, _) = framed.frame.as_ref().unwrap();
        assert_eq!(image.tiles(24., 24., 100., 80.)[0].dest_w, 8.);
        // Without a plate the outline takes the tail in, unless it is hidden.
        let outline = box_surface_at(&look("", ""), size);
        assert!(outline.is_vector() && outline.integrates_tail());
        let hidden = box_surface_at(&look("", "display: none;"), size);
        assert!(hidden.is_vector() && !hidden.integrates_tail());
    }

    #[test]
    fn a_plate_keeps_its_slices_and_gives_way_to_the_users_colour() {
        let skin = Arc::new(test_skin::skin(
            "",
            &format!("nana-dialogue[part=\"box\"] {{ background-color: #ffffff; {PLATE_FRAME} }}"),
            &[("frame.png", PLATE)],
        ));
        let size = [920.0, 220.0];
        let surface = box_surface_at(&skin, size);
        let (image, widths) = surface.frame.as_ref().unwrap();
        assert_eq!(*widths, [0.; 4]);
        assert!(
            image
                .slice
                .iter()
                .any(|s| matches!(s, BorderImageSlice::Number(v) if *v > 0.))
        );
        let personalised = Arc::new(crate::skin_theme::with_overrides(&skin, &recoloured()));
        let surface = box_surface_at(&personalised, size);
        assert!(surface.frame.is_none());
        assert_eq!(surface.fill, Some(c(Rgba8::rgb(1, 2, 3))));
    }

    #[test]
    fn box_surface_carries_gradient_radii_and_every_shadow_layer() {
        let skin = Arc::new(test_skin::skin("", GRADIENT_BOX, &[]));
        let s = box_surface_at(&skin, [920.0, 220.0]);
        assert_eq!(s.shadows.len(), 3);
        assert!(s.shadows[0].inset);
        let mut l = LayoutStyle::default();
        s.apply(&mut l);
        assert!(matches!(
            l.paint.primary_background_image(),
            Some(BackgroundImage::Gradient(CssGradient::Linear(_)))
        ));
        assert_eq!(
            l.paint.border_radii,
            Some([4.0, 18.0, 18.0, 18.0].map(LengthSpec::Px))
        );
    }

    #[test]
    fn a_box_colour_override_turns_off_the_gradient_and_the_artwork() {
        let skin = Arc::new(test_skin::skin("", GRADIENT_BOX, &[]));
        let size = [920.0, 220.0];
        assert!(box_surface_at(&skin, size).gradient.is_some());
        let personalised = Arc::new(crate::skin_theme::with_overrides(&skin, &recoloured()));
        assert_eq!(personalised.color(ThemeColor::Surface), Rgba8::rgb(1, 2, 3));
        let surface = box_surface_at(&personalised, size);
        assert!(surface.gradient.is_none());
        assert_eq!(surface.fill, Some(c(Rgba8::rgb(1, 2, 3))));

        let registry = nanatype_skin::SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
        let comic = registry.load("nanatype.comic").unwrap().skin;
        // Its upright boxes are drawn by a program, the wide one by a plate.
        assert!(box_surface_at(&comic, size).frame.is_some());
        let artwork = |skin: &Arc<PreparedSkin>| {
            let ui = crate::ui::Stage::new(
                Arc::new(Default::default()),
                skin.clone(),
                crate::i18n::Locale::ZhCn,
            );
            ui.display.size.set([300.0, 900.0]);
            crate::ui::dialogue::artwork_shader(ui, skin, crate::ui::dialogue::Source::Display)
        };
        assert!(artwork(&comic).is_some());
        let personalised = Arc::new(crate::skin_theme::with_overrides(&comic, &recoloured()));
        assert_eq!(artwork(&personalised), None);
        let surface = box_surface_at(&personalised, size);
        assert!(surface.frame.is_none());
        assert_eq!(surface.fill, Some(c(Rgba8::rgb(1, 2, 3))));
    }

    #[test]
    fn overflow_overrides_set_the_mode_and_the_page_turn() {
        let mut skin = PreparedSkin::default();
        skin.dialogue.overflow_auto_ms = Some(900);
        let keep = crate::skin_theme::with_overrides(&skin, &Default::default());
        assert_eq!(keep.dialogue.overflow_auto_ms, Some(900));
        let overrides = nanatype_settings::SkinOverrides {
            overflow: Some(nanatype_model::Overflow::Page),
            overflow_auto_ms: Some(2500),
            ..Default::default()
        };
        let s = crate::skin_theme::with_overrides(&skin, &overrides);
        assert_eq!(s.dialogue.overflow, nanatype_model::Overflow::Page);
        assert_eq!(s.dialogue.overflow_auto_ms, Some(2500));
    }

    #[test]
    fn responsive_paper_edges_do_not_stretch_the_illustrated_plate() {
        let registry = nanatype_skin::SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
        let skin = registry.load("nanatype.crayon").unwrap().skin;
        let surface = box_surface_at(&skin, [300., 1200.]);
        let fill = surface.fill.expect("the paper has a colour");
        let mut style = LayoutStyle::default();
        surface.materials(false).apply(&mut style);
        assert!(!style.paint.border_image.as_ref().unwrap().fill);
        assert_eq!(
            style
                .paint_colors
                .background
                .map(nana_ui_core::PaintColor::to_srgb),
            Some(fill)
        );
        assert!(style.paint.background_layers.is_empty());
    }

    #[test]
    fn frames_draw_at_slice_times_scale() {
        let frame = NineSlice {
            image: "f.png".into(),
            slice: [8, 4, 8, 4],
            scale: 2.0,
            repeat: false,
            layout_inset: true,
            fill: true,
        };
        let (_, widths) = nine_slice(&frame, "file:///f.png".into());
        assert_eq!(widths, [16.0, 8.0, 16.0, 8.0]);
    }

    #[test]
    fn route_precedence_and_reused_layout_do_not_retain_old_paint() {
        let mut surface = Surface {
            contour: Some(nanatype_template::ContourPreset::Cloud),
            motif: Some(nanatype_template::MotifPreset::Petal),
            fill: Some([1.0; 4]),
            rotate_deg: 10.0,
            opacity: Some(0.5),
            ..Default::default()
        };
        assert!(matches!(surface.kind(), SurfaceKind::Motif(_)));
        assert!(surface.contour_path([100.0, 50.0]).is_none());
        surface.frame = Some(nine_slice(
            &NineSlice {
                image: "frame.png".into(),
                slice: [4; 4],
                scale: 1.0,
                repeat: false,
                layout_inset: true,
                fill: true,
            },
            "file:///frame.png".into(),
        ));
        let mut layout = LayoutStyle::default();
        surface.apply(&mut layout);
        assert!(matches!(surface.kind(), SurfaceKind::Frame { .. }));
        assert!(layout.paint.border_image.is_some());
        surface.frame = None;
        surface.motif = None;
        surface.rotate_deg = 0.0;
        surface.opacity = None;
        surface.apply(&mut layout);
        assert!(matches!(surface.kind(), SurfaceKind::Contour(_)));
        assert!(layout.paint.border_image.is_none());
        assert_eq!(layout.border_sides.top_width, Some(0.0));
        assert!(layout.transforms.transform.is_none() && layout.opacity.is_none());
        assert!(surface.contour_path([100.0, 50.0]).is_some());
        surface.contour = None;
        assert!(matches!(surface.kind(), SurfaceKind::StyledBox));
    }

    #[test]
    fn restyle_surface_updates_painter_across_color_and_route_changes() {
        let mut stack = nana_ui::runtime::Stack::column(0.0);

        let box_surf = Surface {
            fill: Some([0.1, 0.2, 0.3, 1.0]),
            ..Default::default()
        };
        restyle_surface(&mut stack, &box_surf);
        assert!(stack.node_style().painter.is_none());

        let cloud_a = Surface {
            contour: Some(nanatype_template::ContourPreset::Cloud),
            fill: Some([0.8, 0.1, 0.1, 1.0]),
            ..Default::default()
        };
        restyle_surface(&mut stack, &cloud_a);
        let key_a = stack
            .node_style()
            .painter
            .as_ref()
            .expect("vector surface must attach SurfacePainter")
            .painter()
            .paint_key();

        let cloud_b = Surface {
            contour: Some(nanatype_template::ContourPreset::Cloud),
            fill: Some([0.1, 0.8, 0.2, 1.0]),
            ..Default::default()
        };
        restyle_surface(&mut stack, &cloud_b);
        let key_b = stack
            .node_style()
            .painter
            .as_ref()
            .expect("vector surface must retain SurfacePainter")
            .painter()
            .paint_key();
        assert_ne!(
            key_a, key_b,
            "reactive color change must update SurfacePainter paint_key"
        );

        let plain_box = Surface {
            fill: Some([0.4, 0.5, 0.6, 1.0]),
            ..Default::default()
        };
        restyle_surface(&mut stack, &plain_box);
        assert!(
            stack.node_style().painter.is_none(),
            "switching from vector back to plain box must detach SurfacePainter"
        );
        assert!(stack.node_style().layout.paint_colors.background.is_some());
    }

    #[test]
    fn render_surface_with_layers_preserves_layer_order_and_vector_painter() {
        use nana_ui::runtime::{DocumentId, RuntimeDocument};
        use nana_ui_devtools::agent::RuntimeAgentSession;

        let surface = Surface {
            contour: Some(nanatype_template::ContourPreset::Cloud),
            fill: Some([0.2, 0.3, 0.4, 1.0]),
            ..Default::default()
        };
        let label = |name: &'static str| {
            widget(nana_ui::runtime::Text::new(name))
                .key(name)
                .into_any()
        };
        let layers = SurfaceLayers {
            below_decor: vec![label("below_decor")],
            below_shaders: vec![label("below_shaders")],
            content: vec![label("content")],
            above_shaders: vec![label("above_shaders")],
            above_decor: vec![label("above_decor")],
            extra_overlays: vec![label("extra_overlays")],
        };
        let surface_for_mount = surface.clone();
        let id = DocumentId::new(1).unwrap();
        let mut doc = RuntimeDocument::new(id);
        doc.context_mut()
            .mount_view_root(id, move || {
                render_surface_with_layers(
                    Some(&surface_for_mount),
                    nana_ui::runtime::Stack::column(0.0),
                    |l| {
                        l.width = Some(LengthSpec::Px(200.0));
                        l.height = Some(LengthSpec::Px(100.0));
                    },
                    Some("test-surface".into()),
                    layers,
                )
            })
            .unwrap();

        let mut session = RuntimeAgentSession::new(doc, 240, 140).unwrap();
        session.screenshot_rgba().unwrap();
        let dump = session.accessibility_dump();
        let child_texts: Vec<&str> = dump.iter().filter_map(|n| n.label.as_deref()).collect();
        assert_eq!(
            child_texts,
            vec![
                "below_decor",
                "below_shaders",
                "content",
                "above_shaders",
                "above_decor",
                "extra_overlays",
            ]
        );
        assert!(
            surface_stack(Some(&surface), nana_ui::runtime::Stack::column(0.0), |_| {})
                .node_style()
                .painter
                .is_some(),
            "vector surface must attach SurfacePainter via surface_stack"
        );
    }
}
