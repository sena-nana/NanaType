use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

use nana_ui_core::{BorderStyle, BoxShadowSpec, CssGradient, LengthSpec, PaintColor};
use nana_ui_css::syntax::parser::{split_whitespace_items, trim_ws};
use nana_ui_css::syntax::tokenizer::Token;
use nana_ui_css::{
    ColorParseOptions, ComponentValue, ParsedColor, Span, parse_color, parse_length_spec,
    parse_linear_gradient, parse_radial_gradient, parse_time_ms,
};

use crate::diagnostic::StyleDiagnosticCode;
use crate::op::{
    ContourKind, ContourStyle, DecorAnchor, DecorFontStyle, DecorLayerStyle, DecorMotionKindStyle,
    DecorMotionStyle, DecorSpecStyle, DecorStyle, DecorWhenStyle, FrameStyle, MaterialStyle,
    MotifKind, MotifStyle, MotionStyle, NanaStyleOp, ShaderStyle, ShaderTarget, StyleResourceKind,
    StyleResourceRef, StyleResourceRole, StyleSource,
};

#[derive(Debug, Clone)]
pub struct PropertyParseContext<'a> {
    pub property: &'a str,
    pub file: &'a str,
    pub declaration_span: Span,
    pub name_span: Span,
    pub value_span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PropertyParseError {
    pub code: StyleDiagnosticCode,
    pub span: Span,
    pub message: String,
}

impl PropertyParseError {
    pub fn new(span: Span, message: impl Into<String>) -> Self {
        Self {
            code: StyleDiagnosticCode::InvalidValue,
            span,
            message: message.into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ParsedNanaProperty {
    pub op: NanaStyleOp,
    pub resources: Vec<StyleResourceRef>,
}

pub trait NanaPropertyParser: Send + Sync {
    /// Parse an already NanaUI-parsed and NanaUI-variable-expanded value.
    fn parse(
        &self,
        context: &PropertyParseContext<'_>,
        values: &[ComponentValue],
    ) -> Result<ParsedNanaProperty, PropertyParseError>;
}

impl<F> NanaPropertyParser for F
where
    F: Fn(
            &PropertyParseContext<'_>,
            &[ComponentValue],
        ) -> Result<ParsedNanaProperty, PropertyParseError>
        + Send
        + Sync,
{
    fn parse(
        &self,
        context: &PropertyParseContext<'_>,
        values: &[ComponentValue],
    ) -> Result<ParsedNanaProperty, PropertyParseError> {
        self(context, values)
    }
}

/// Host registry for NanaType's `-nt-*` declarations.
///
/// Parsers receive [`ComponentValue`]s produced by NanaUI and expanded through
/// NanaUI's variable engine. The registry never tokenizes or parses CSS text.
#[derive(Clone)]
pub struct PropertyParserRegistry {
    parsers: BTreeMap<String, Arc<dyn NanaPropertyParser>>,
}

impl fmt::Debug for PropertyParserRegistry {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("PropertyParserRegistry")
            .field("properties", &self.parsers.keys().collect::<Vec<_>>())
            .finish()
    }
}

impl Default for PropertyParserRegistry {
    fn default() -> Self {
        Self::builtin()
    }
}

impl PropertyParserRegistry {
    pub fn empty() -> Self {
        Self {
            parsers: BTreeMap::new(),
        }
    }

    pub fn builtin() -> Self {
        let mut registry = Self::empty();
        registry
            .register("-nt-frame", parse_frame)
            .expect("builtin property name is valid");
        registry
            .register("-nt-decor", parse_decor)
            .expect("builtin property name is valid");
        registry
            .register("-nt-shader", parse_shader)
            .expect("builtin property name is valid");
        registry
            .register("-nt-material", parse_material)
            .expect("builtin property name is valid");
        registry
            .register("-nt-motion", parse_motion)
            .expect("builtin property name is valid");
        registry
            .register("-nt-contour", parse_contour)
            .expect("builtin property name is valid");
        registry
            .register("-nt-motif", parse_motif)
            .expect("builtin property name is valid");
        registry
    }

    pub fn register<F>(&mut self, property: impl Into<String>, parser: F) -> Result<(), String>
    where
        F: NanaPropertyParser + 'static,
    {
        let property = property.into();
        if !valid_property_name(&property) {
            return Err(format!(
                "NanaType property `{property}` must start with `-nt-` and contain only lowercase ASCII letters, digits, or `-`"
            ));
        }
        self.parsers.insert(property, Arc::new(parser));
        Ok(())
    }

    pub fn contains(&self, property: &str) -> bool {
        self.parsers.contains_key(property)
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.parsers.keys().map(String::as_str)
    }

    pub(crate) fn parser(&self, property: &str) -> Option<&dyn NanaPropertyParser> {
        self.parsers.get(property).map(Arc::as_ref)
    }
}

pub fn valid_property_name(property: &str) -> bool {
    let Some(suffix) = property.strip_prefix("-nt-") else {
        return false;
    };
    !suffix.is_empty()
        && suffix
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

pub(crate) fn normalize_property_name(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.starts_with("--") {
        return trimmed.to_owned();
    }
    if !trimmed.contains('_') && !trimmed.bytes().any(|byte| byte.is_ascii_uppercase()) {
        return trimmed.to_owned();
    }
    let mut out = String::with_capacity(trimmed.len() + 4);
    for (index, character) in trimmed.chars().enumerate() {
        if character == '_' {
            out.push('-');
        } else if character.is_ascii_uppercase() {
            if index > 0 && !out.ends_with('-') {
                out.push('-');
            }
            out.push(character.to_ascii_lowercase());
        } else {
            out.push(character);
        }
    }
    out
}

fn parse_frame(
    context: &PropertyParseContext<'_>,
    values: &[ComponentValue],
) -> Result<ParsedNanaProperty, PropertyParseError> {
    let items = split_whitespace_items(trim_ws(values));
    if items.is_empty() {
        return Err(PropertyParseError::new(
            slice_span(values),
            "`-nt-frame` expects `nine-slice(\"path\", <insets...>)` or a URL followed by zero to four lengths",
        ));
    }
    if items.len() == 1 && single_ident(items[0]) == Some("none") {
        return Ok(ParsedNanaProperty {
            op: NanaStyleOp::Frame(FrameStyle {
                resource: None,
                slice: None,
                fill: false,
                scale: 1.0,
                repeat: false,
                layout_inset: false,
            }),
            resources: Vec::new(),
        });
    }
    let (resource, lengths, options) = if let Some((name, args, span)) = single_function(items[0]) {
        if !name.eq_ignore_ascii_case("nine-slice") {
            return Err(PropertyParseError::new(
                span,
                "`-nt-frame` supports only the `nine-slice(...)` function",
            ));
        }
        let args = split_function_arguments(args);
        let Some((path, rest)) = args.split_first() else {
            return Err(PropertyParseError::new(
                span,
                "`nine-slice` expects a quoted package path followed by zero to four insets",
            ));
        };
        let resource = image_path_resource(context, path, StyleResourceRole::Frame)?;
        (resource, parse_insets(rest, "`nine-slice`")?, &items[1..])
    } else {
        let resource = image_resource(context, items[0], StyleResourceRole::Frame)?;
        let mut length_end = 1;
        while length_end < items.len().min(5) {
            if parse_length_spec(items[length_end]).is_some() {
                length_end += 1;
            } else {
                break;
            }
        }
        (
            resource,
            parse_insets(&items[1..length_end], "`-nt-frame`")?,
            &items[length_end..],
        )
    };
    let mut fill = true;
    let mut scale = 1.0_f32;
    let repeat = false;
    let mut layout_inset = false;
    for item in options {
        if let Some(name) = single_ident(item) {
            match name {
                "fill" => fill = true,
                "no-fill" => fill = false,
                "repeat" => {
                    return Err(PropertyParseError::new(
                        slice_span(item),
                        "`repeat` is not supported by pinned NanaUI; use `no-repeat` until border-image tiling is available",
                    ));
                }
                "no-repeat" => {}
                "layout-inset" => layout_inset = true,
                "no-layout-inset" => layout_inset = false,
                _ => {
                    return Err(PropertyParseError::new(
                        slice_span(item),
                        format!("unknown `-nt-frame` option `{name}`"),
                    ));
                }
            }
            continue;
        }
        if let Some((name, args, span)) = single_function(item)
            && name.eq_ignore_ascii_case("scale")
        {
            let args = split_function_arguments(args);
            let [value] = args.as_slice() else {
                return Err(PropertyParseError::new(
                    span,
                    "`scale(...)` expects exactly one positive number",
                ));
            };
            let parsed = nana_ui_css::syntax::serialize_component_values(value)
                .trim()
                .parse::<f32>()
                .ok()
                .filter(|value| value.is_finite() && *value > 0.0);
            let Some(parsed) = parsed else {
                return Err(PropertyParseError::new(
                    slice_span(value),
                    "`scale(...)` expects exactly one positive number",
                ));
            };
            if (parsed - 1.0).abs() > f32::EPSILON {
                return Err(PropertyParseError::new(
                    slice_span(value),
                    "pinned NanaUI cannot scale nine-slice source crops; `scale(1)` is the only supported value",
                ));
            }
            scale = parsed;
            continue;
        }
        return Err(PropertyParseError::new(
            slice_span(item),
            "`-nt-frame` options are `fill`, `no-fill`, `repeat`, `no-repeat`, `layout-inset`, `no-layout-inset`, and `scale(<number>)`",
        ));
    }
    let slice = if lengths.is_empty() {
        None
    } else {
        Some(expand_box(&lengths))
    };
    Ok(ParsedNanaProperty {
        op: NanaStyleOp::Frame(FrameStyle {
            resource: Some(resource.clone()),
            slice,
            fill,
            scale,
            repeat,
            layout_inset,
        }),
        resources: vec![resource],
    })
}

fn parse_decor(
    context: &PropertyParseContext<'_>,
    values: &[ComponentValue],
) -> Result<ParsedNanaProperty, PropertyParseError> {
    let items = split_whitespace_items(trim_ws(values));
    if items.is_empty() {
        return Err(PropertyParseError::new(
            slice_span(values),
            "`-nt-decor` expects `image(\"path\") [anchor] [/ <size>] [opacity]`",
        ));
    }
    if items.len() == 1 && single_ident(items[0]) == Some("none") {
        return Ok(ParsedNanaProperty {
            op: NanaStyleOp::ClearDecor,
            resources: Vec::new(),
        });
    }
    if items.len() == 1
        && let Some((name, args, _)) = single_function(items[0])
        && name.eq_ignore_ascii_case("decor")
    {
        return parse_full_decor(context, args, slice_span(values));
    }
    let (resource, rest) = if let Some((name, args, span)) = single_function(items[0]) {
        if !name.eq_ignore_ascii_case("image") {
            return Err(PropertyParseError::new(
                span,
                "`-nt-decor` image resource must use `image(\"path\")`",
            ));
        }
        let args = split_function_arguments(args);
        let [path] = args.as_slice() else {
            return Err(PropertyParseError::new(
                span,
                "`image(...)` expects exactly one quoted package path",
            ));
        };
        (
            image_path_resource(context, path, StyleResourceRole::Decor)?,
            &items[1..],
        )
    } else if items.len() == 1 || items.len() == 2 {
        (
            image_resource(context, items[0], StyleResourceRole::Decor)?,
            &items[1..],
        )
    } else {
        return Err(PropertyParseError::new(
            slice_span(values),
            "`-nt-decor` expects `image(\"path\") [anchor] [/ <size>] [opacity]`",
        ));
    };

    let mut position = 0;
    let anchor = rest
        .get(position)
        .and_then(|item| single_ident(item))
        .and_then(DecorAnchor::parse);
    if anchor.is_some() {
        position += 1;
    }
    let size = if rest
        .get(position)
        .is_some_and(|item| item_has_delim(item, '/'))
    {
        position += 1;
        let Some(item) = rest.get(position) else {
            return Err(PropertyParseError::new(
                slice_span(values),
                "`-nt-decor` `/` must be followed by a size length",
            ));
        };
        let size = parse_length_spec(item)
            .filter(|length| {
                matches!(length, LengthSpec::Px(v) if v.is_finite() && *v >= 0.0)
                    || matches!(length, LengthSpec::Fill)
            })
            .ok_or_else(|| {
                PropertyParseError::new(
                    slice_span(item),
                    "`-nt-decor` size must be a non-negative CSS length",
                )
            })?;
        position += 1;
        Some(size)
    } else {
        None
    };
    let opacity = if let Some(item) = rest.get(position) {
        if position + 1 != rest.len() {
            return Err(PropertyParseError::new(
                slice_span(values),
                "unexpected values after `-nt-decor` opacity",
            ));
        }
        Some(parse_opacity(item)?)
    } else {
        None
    };
    Ok(ParsedNanaProperty {
        op: NanaStyleOp::Decor(DecorStyle {
            resource: resource.clone(),
            anchor,
            size,
            opacity,
        }),
        resources: vec![resource],
    })
}

fn parse_full_decor(
    context: &PropertyParseContext<'_>,
    args: &[ComponentValue],
    whole_span: Span,
) -> Result<ParsedNanaProperty, PropertyParseError> {
    let mut spec = DecorSpecStyle::default();
    let mut resources = Vec::new();
    let chunks = split_comma_items(args);
    if chunks.is_empty() {
        return Err(PropertyParseError::new(
            whole_span,
            "`decor(...)` requires at least one decoration option",
        ));
    }
    for chunk in chunks {
        let Some((name, inner, span)) = single_function(chunk) else {
            return Err(PropertyParseError::new(
                slice_span(chunk),
                "each `decor(...)` argument must use `name(...)` syntax",
            ));
        };
        match name.to_ascii_lowercase().as_str() {
            "image" => {
                let resource = image_path_resource(context, inner, StyleResourceRole::Decor)?;
                spec.resource = Some(resource.clone());
                resources.push(resource);
            }
            "motif" => {
                let name = single_ident(inner).ok_or_else(|| {
                    PropertyParseError::new(span, "`motif(...)` expects one motif identifier")
                })?;
                spec.motif = Some(MotifKind::parse(name).ok_or_else(|| {
                    PropertyParseError::new(span, format!("unknown decor motif `{name}`"))
                })?);
            }
            "contour" => {
                let name = single_ident(inner).ok_or_else(|| {
                    PropertyParseError::new(span, "`contour(...)` expects one contour identifier")
                })?;
                spec.contour = Some(ContourKind::parse(name).ok_or_else(|| {
                    PropertyParseError::new(span, format!("unknown decor contour `{name}`"))
                })?);
            }
            "shader" => {
                let source = parse_decor_shader(context, inner, span)?;
                if let Some(resource) = source.resource() {
                    resources.push(resource.clone());
                }
                spec.shader = Some(source);
            }
            "material" => {
                spec.material = Some(parse_decor_named(inner, span, "material")?);
            }
            "border-material" => {
                spec.border_material = Some(parse_decor_named(inner, span, "border material")?);
            }
            "layer" => {
                let name = single_ident(inner).ok_or_else(|| {
                    PropertyParseError::new(span, "`layer(...)` expects above or below")
                })?;
                spec.layer = DecorLayerStyle::parse(name).ok_or_else(|| {
                    PropertyParseError::new(span, format!("unknown decor layer `{name}`"))
                })?;
            }
            "anchor" => {
                let name = single_ident(inner).ok_or_else(|| {
                    PropertyParseError::new(span, "`anchor(...)` expects an anchor")
                })?;
                spec.anchor = Some(DecorAnchor::parse(name).ok_or_else(|| {
                    PropertyParseError::new(span, format!("unknown decor anchor `{name}`"))
                })?);
            }
            "offset" => {
                spec.offset = parse_two_decor_lengths(inner, span, true)?;
            }
            "size" => {
                spec.size = parse_two_decor_lengths(inner, span, false)?;
            }
            "inset" => {
                let values = parse_decor_lengths(inner, 4, true)?;
                spec.inset = Some(expand_box(&values));
            }
            "color" => {
                spec.color = Some(parse_decor_color(inner, span)?);
            }
            "radius" => {
                spec.radius = Some(parse_nonnegative_decor_length(inner, span)?);
            }
            "border" => {
                let items = split_whitespace_items(trim_ws(inner));
                let [color, width, style] = items.as_slice() else {
                    return Err(PropertyParseError::new(
                        span,
                        "`border(...)` expects `<color> <length> <solid|dashed|dotted|none>`",
                    ));
                };
                spec.border_color = Some(parse_decor_color(color, span)?);
                spec.border_width = Some(parse_nonnegative_decor_length(width, span)?);
                let style_name = single_ident(style).ok_or_else(|| {
                    PropertyParseError::new(span, "`border(...)` style must be an identifier")
                })?;
                spec.border_style = Some(match style_name {
                    "solid" => BorderStyle::Solid,
                    "dashed" => BorderStyle::Dashed,
                    "dotted" => BorderStyle::Dotted,
                    "none" => BorderStyle::None,
                    _ => {
                        return Err(PropertyParseError::new(
                            span,
                            format!("unknown decor border style `{style_name}`"),
                        ));
                    }
                });
            }
            "border-widths" => {
                let values = parse_decor_lengths(inner, 4, false)?;
                spec.border_widths = Some(expand_box(&values));
            }
            "gradient" => {
                spec.gradient = Some(parse_decor_gradient(inner, span)?);
            }
            "radii" => {
                let values = parse_decor_lengths(inner, 4, false)?;
                spec.radii = Some(expand_box(&values));
            }
            "shadow" => {
                spec.shadows.push(parse_decor_shadow(inner, span)?);
            }
            "polygon" => {
                spec.polygon = parse_decor_polygon(inner, span)?;
            }
            "rotate" => {
                spec.rotate_deg = parse_decor_angle(inner, span)?;
            }
            "opacity" => {
                spec.opacity = Some(parse_opacity(inner)?);
            }
            "text" => {
                let [value] = trim_ws(inner) else {
                    return Err(PropertyParseError::new(
                        span,
                        "`text(...)` expects one quoted string",
                    ));
                };
                let text = match value {
                    ComponentValue::Token(token) => match &token.token {
                        Token::String(text) => text.as_str().to_owned(),
                        _ => {
                            return Err(PropertyParseError::new(
                                value.span(),
                                "`text(...)` expects one quoted string",
                            ));
                        }
                    },
                    _ => {
                        return Err(PropertyParseError::new(
                            value.span(),
                            "`text(...)` expects one quoted string",
                        ));
                    }
                };
                if text.len() > 64 || text.chars().any(char::is_control) {
                    return Err(PropertyParseError::new(
                        value.span(),
                        "ornament `text(...)` must be at most 64 bytes and contain no control characters",
                    ));
                }
                spec.text = text;
            }
            "text-color" => {
                spec.text_color = Some(parse_decor_color(inner, span)?);
            }
            "text-size" => {
                spec.text_size = Some(parse_nonnegative_decor_length(inner, span)?);
            }
            "font" => {
                let name = single_ident(inner).ok_or_else(|| {
                    PropertyParseError::new(span, "`font(...)` expects body, name, or accent")
                })?;
                spec.font = DecorFontStyle::parse(name).ok_or_else(|| {
                    PropertyParseError::new(span, format!("unknown decor font role `{name}`"))
                })?;
            }
            "when" => {
                let name = single_ident(inner).ok_or_else(|| {
                    PropertyParseError::new(span, "`when(...)` expects always, speaker, or display")
                })?;
                spec.when = DecorWhenStyle::parse(name).ok_or_else(|| {
                    PropertyParseError::new(
                        span,
                        format!("unknown decor visibility condition `{name}`"),
                    )
                })?;
            }
            "motion" => {
                spec.motion = Some(parse_decor_motion(inner, span)?);
            }
            "aspect-ratio" => {
                let ratio = parse_single_number(inner, span)?;
                if !ratio.is_finite() || ratio <= 0.0 {
                    return Err(PropertyParseError::new(
                        span,
                        "`aspect-ratio(...)` must be a positive number",
                    ));
                }
                spec.aspect_ratio = Some(ratio);
            }
            "max-fraction" => {
                let items = split_whitespace_items(trim_ws(inner));
                let [x, y] = items.as_slice() else {
                    return Err(PropertyParseError::new(
                        span,
                        "`max-fraction(...)` expects two numbers",
                    ));
                };
                let x = parse_number_item(x)?;
                let y = parse_number_item(y)?;
                if !(0.001..=4.0).contains(&x) || !(0.001..=4.0).contains(&y) {
                    return Err(PropertyParseError::new(
                        span,
                        "`max-fraction(...)` values must be within 0.001..=4",
                    ));
                }
                spec.max_fraction = Some([x, y]);
            }
            "min-window" => {
                let [x, y] = parse_two_decor_lengths(inner, span, false)?;
                let (LengthSpec::Px(x), LengthSpec::Px(y)) = (x, y) else {
                    return Err(PropertyParseError::new(
                        span,
                        "`min-window(...)` expects two pixel lengths",
                    ));
                };
                spec.min_window = Some([x, y]);
            }
            _ => {
                return Err(PropertyParseError::new(
                    span,
                    format!("unknown `decor(...)` option `{name}`"),
                ));
            }
        }
    }
    Ok(ParsedNanaProperty {
        op: NanaStyleOp::DecorSpec(spec),
        resources,
    })
}

fn parse_decor_shader(
    context: &PropertyParseContext<'_>,
    inner: &[ComponentValue],
    span: Span,
) -> Result<StyleSource, PropertyParseError> {
    let Some((name, args, nested_span)) = trim_ws(inner).first().and_then(|_| {
        let values = trim_ws(inner);
        (values.len() == 1)
            .then(|| match &values[0] {
                ComponentValue::Function { name, args, span } => {
                    Some((name.as_str(), args.as_slice(), *span))
                }
                _ => None,
            })
            .flatten()
    }) else {
        return Err(PropertyParseError::new(
            span,
            "`shader(...)` expects `effect(\"name\")` or `url(\"path\")`",
        ));
    };
    if name.eq_ignore_ascii_case("effect") {
        let arguments = split_function_arguments(args);
        let [value] = arguments.as_slice() else {
            return Err(PropertyParseError::new(
                nested_span,
                "`effect(...)` expects one declared shader name",
            ));
        };
        named_source(context, value, "shader", "effect(...)")
    } else if name.eq_ignore_ascii_case("url") {
        let [value] = trim_ws(args) else {
            return Err(PropertyParseError::new(
                nested_span,
                "`url(...)` expects one package-relative shader path",
            ));
        };
        let path = value.as_url().ok_or_else(|| {
            PropertyParseError::new(
                value.span(),
                "`url(...)` expects a package-relative shader path",
            )
        })?;
        StyleResourceRef::new(
            context.file,
            StyleResourceKind::Shader,
            StyleResourceRole::Shader,
            path,
            context.property,
            value.span(),
        )
        .map(StyleSource::Resource)
        .map_err(|message| PropertyParseError::new(value.span(), message))
    } else {
        Err(PropertyParseError::new(
            nested_span,
            "`shader(...)` expects `effect(\"name\")` or `url(\"path\")`",
        ))
    }
}

fn parse_decor_named(
    values: &[ComponentValue],
    span: Span,
    label: &str,
) -> Result<Arc<str>, PropertyParseError> {
    let name = single_ident(values).ok_or_else(|| {
        PropertyParseError::new(span, format!("{label} option expects one identifier"))
    })?;
    Ok(Arc::from(name))
}

fn parse_decor_color(
    values: &[ComponentValue],
    span: Span,
) -> Result<PaintColor, PropertyParseError> {
    match parse_color(trim_ws(values), ColorParseOptions::default()) {
        Some(ParsedColor::Paint(color)) => Ok(color),
        _ => Err(PropertyParseError::new(
            span,
            "decor color must be one CSS color",
        )),
    }
}

fn parse_nonnegative_decor_length(
    values: &[ComponentValue],
    span: Span,
) -> Result<LengthSpec, PropertyParseError> {
    let length = parse_length_spec(trim_ws(values))
        .ok_or_else(|| PropertyParseError::new(span, "expected one CSS length"))?;
    match length {
        LengthSpec::Px(value) if value.is_finite() && value >= 0.0 => Ok(length),
        LengthSpec::Percent(value) if value.is_finite() && value >= 0.0 => Ok(length),
        _ => Err(PropertyParseError::new(
            span,
            "length must be a non-negative pixel or percentage value",
        )),
    }
}

fn parse_decor_lengths(
    values: &[ComponentValue],
    max: usize,
    allow_negative: bool,
) -> Result<Vec<LengthSpec>, PropertyParseError> {
    let items = split_whitespace_items(trim_ws(values));
    if items.is_empty() || items.len() > max {
        return Err(PropertyParseError::new(
            slice_span(values),
            format!("expected one to {max} CSS lengths"),
        ));
    }
    items
        .iter()
        .map(|item| {
            let length = parse_length_spec(item).ok_or_else(|| {
                PropertyParseError::new(slice_span(item), "expected a CSS length")
            })?;
            let value = match length {
                LengthSpec::Px(value) | LengthSpec::Percent(value) => value,
                _ => {
                    return Err(PropertyParseError::new(
                        slice_span(item),
                        "only pixel and percentage lengths are supported here",
                    ));
                }
            };
            if !value.is_finite() || (!allow_negative && value < 0.0) {
                return Err(PropertyParseError::new(
                    slice_span(item),
                    if allow_negative {
                        "length must be finite"
                    } else {
                        "length must be a finite non-negative value"
                    },
                ));
            }
            Ok(length)
        })
        .collect()
}

fn parse_two_decor_lengths(
    values: &[ComponentValue],
    span: Span,
    allow_negative: bool,
) -> Result<[LengthSpec; 2], PropertyParseError> {
    let parsed = parse_decor_lengths(values, 2, allow_negative)
        .map_err(|_| PropertyParseError::new(span, "expected exactly two CSS lengths"))?;
    let [x, y] = parsed.as_slice() else {
        return Err(PropertyParseError::new(
            span,
            "expected exactly two CSS lengths",
        ));
    };
    Ok([*x, *y])
}

fn parse_decor_gradient(
    values: &[ComponentValue],
    span: Span,
) -> Result<CssGradient, PropertyParseError> {
    let [value] = trim_ws(values) else {
        return Err(PropertyParseError::new(
            span,
            "`gradient(...)` expects one linear-gradient() or radial-gradient()",
        ));
    };
    let ComponentValue::Function { name, args, span } = value else {
        return Err(PropertyParseError::new(
            value.span(),
            "`gradient(...)` expects one linear-gradient() or radial-gradient()",
        ));
    };
    if name.eq_ignore_ascii_case("linear-gradient") {
        parse_linear_gradient(args, false, ColorParseOptions::default())
            .map(CssGradient::Linear)
            .ok_or_else(|| PropertyParseError::new(*span, "invalid linear gradient"))
    } else if name.eq_ignore_ascii_case("radial-gradient") {
        parse_radial_gradient(args, ColorParseOptions::default())
            .map(CssGradient::Radial)
            .ok_or_else(|| PropertyParseError::new(*span, "invalid radial gradient"))
    } else {
        Err(PropertyParseError::new(
            *span,
            "`gradient(...)` supports linear-gradient() and radial-gradient()",
        ))
    }
}

fn parse_decor_shadow(
    values: &[ComponentValue],
    span: Span,
) -> Result<BoxShadowSpec, PropertyParseError> {
    let chunks = split_comma_items(values);
    let [x, y, blur, spread, color, inset] = chunks.as_slice() else {
        return Err(PropertyParseError::new(
            span,
            "`shadow(...)` expects `<x>, <y>, <blur>, <spread>, <color>, <inset|outset>`",
        ));
    };
    let px = |item: &[ComponentValue], label: &str| match parse_length_spec(trim_ws(item)) {
        Some(LengthSpec::Px(value)) if value.is_finite() => Ok(value),
        _ => Err(PropertyParseError::new(
            slice_span(item),
            format!("shadow {label} must be a finite pixel length"),
        )),
    };
    let kind = single_ident(inset).ok_or_else(|| {
        PropertyParseError::new(slice_span(inset), "shadow mode must be `inset` or `outset`")
    })?;
    let inset = match kind {
        "inset" => true,
        "outset" => false,
        _ => {
            return Err(PropertyParseError::new(
                slice_span(inset),
                "shadow mode must be `inset` or `outset`",
            ));
        }
    };
    Ok(BoxShadowSpec {
        offset_x: px(x, "x")?,
        offset_y: px(y, "y")?,
        blur_radius: px(blur, "blur")?,
        spread_radius: px(spread, "spread")?,
        color: parse_decor_color(color, slice_span(color))?,
        inset,
    })
}

fn parse_decor_polygon(
    values: &[ComponentValue],
    span: Span,
) -> Result<Vec<[f32; 2]>, PropertyParseError> {
    let chunks = split_comma_items(values);
    if !(3..=8).contains(&chunks.len()) {
        return Err(PropertyParseError::new(
            span,
            "`polygon(...)` expects 3–8 percentage points",
        ));
    }
    chunks
        .into_iter()
        .map(|chunk| {
            let items = split_whitespace_items(trim_ws(chunk));
            let [x, y] = items.as_slice() else {
                return Err(PropertyParseError::new(
                    slice_span(chunk),
                    "each polygon point expects `<x%> <y%>`",
                ));
            };
            let percent = |item: &[ComponentValue]| match parse_length_spec(item) {
                Some(LengthSpec::Percent(value))
                    if value.is_finite() && (0.0..=100.0).contains(&value) =>
                {
                    Ok(value)
                }
                _ => Err(PropertyParseError::new(
                    slice_span(item),
                    "polygon coordinates must be percentages in 0..=100",
                )),
            };
            Ok([percent(x)?, percent(y)?])
        })
        .collect()
}

fn parse_decor_angle(values: &[ComponentValue], span: Span) -> Result<f32, PropertyParseError> {
    let text = nana_ui_css::syntax::serialize_component_values(trim_ws(values));
    let angle = text
        .trim()
        .strip_suffix("deg")
        .and_then(|value| value.trim().parse::<f32>().ok())
        .filter(|value| value.is_finite());
    angle.ok_or_else(|| {
        PropertyParseError::new(span, "`rotate(...)` expects a finite angle in degrees")
    })
}

fn parse_decor_motion(
    values: &[ComponentValue],
    span: Span,
) -> Result<DecorMotionStyle, PropertyParseError> {
    let chunks = split_comma_items(values);
    let [kind, period, amplitude, phase] = chunks.as_slice() else {
        return Err(PropertyParseError::new(
            span,
            "`motion(...)` expects `<kind>, <time>, <amplitude>, <phase>`",
        ));
    };
    let kind = match single_ident(kind) {
        Some("float") => DecorMotionKindStyle::Float,
        Some("breathe") => DecorMotionKindStyle::Breathe,
        _ => {
            return Err(PropertyParseError::new(
                slice_span(kind),
                "decor motion kind must be `float` or `breathe`",
            ));
        }
    };
    let period_ms = parse_time_ms(trim_ws(period)).ok_or_else(|| {
        PropertyParseError::new(
            slice_span(period),
            "decor motion period must be a positive CSS time",
        )
    })?;
    let amplitude = parse_number_item(amplitude)?;
    let phase = parse_number_item(phase)?;
    if period_ms <= 0.0 || amplitude < 0.0 || !(0.0..1.0).contains(&phase) {
        return Err(PropertyParseError::new(
            span,
            "decor motion period must be positive, amplitude non-negative, phase in 0..1",
        ));
    }
    Ok(DecorMotionStyle {
        kind,
        period_s: period_ms / 1000.0,
        amplitude,
        phase,
    })
}

fn parse_single_number(values: &[ComponentValue], span: Span) -> Result<f32, PropertyParseError> {
    let items = split_whitespace_items(trim_ws(values));
    let [item] = items.as_slice() else {
        return Err(PropertyParseError::new(span, "expected one number"));
    };
    parse_number_item(item)
}

fn parse_number_item(values: &[ComponentValue]) -> Result<f32, PropertyParseError> {
    let text = nana_ui_css::syntax::serialize_component_values(trim_ws(values));
    text.trim()
        .parse::<f32>()
        .ok()
        .filter(|value| value.is_finite())
        .ok_or_else(|| PropertyParseError::new(slice_span(values), "expected a finite number"))
}

fn split_comma_items(values: &[ComponentValue]) -> Vec<&[ComponentValue]> {
    let mut out = Vec::new();
    let mut start = 0usize;
    for (index, value) in values.iter().enumerate() {
        if matches!(value.as_token(), Some(Token::Comma)) {
            let segment = trim_ws(&values[start..index]);
            if !segment.is_empty() {
                out.push(segment);
            }
            start = index + 1;
        }
    }
    let segment = trim_ws(&values[start..]);
    if !segment.is_empty() {
        out.push(segment);
    }
    out
}

fn parse_shader(
    context: &PropertyParseContext<'_>,
    values: &[ComponentValue],
) -> Result<ParsedNanaProperty, PropertyParseError> {
    let items = split_whitespace_items(trim_ws(values));
    if items.is_empty() || items.len() > 2 {
        return Err(PropertyParseError::new(
            slice_span(values),
            "`-nt-shader` expects `effect(\"name\")` or a URL, followed by an optional fill/border/overlay/mask/artwork layer",
        ));
    }
    if items.len() == 1 && single_ident(items[0]) == Some("none") {
        return Ok(ParsedNanaProperty {
            op: NanaStyleOp::Shader(ShaderStyle {
                source: StyleSource::None,
                target: ShaderTarget::Fill,
            }),
            resources: Vec::new(),
        });
    }
    let source = shader_source(context, items[0])?;
    let target = match items.get(1) {
        Some(item) => {
            let name = single_ident(item).ok_or_else(|| {
                PropertyParseError::new(
                    slice_span(item),
                    "`-nt-shader` layer must be `fill`, `border`, `overlay`, `mask`, or `artwork`",
                )
            })?;
            ShaderTarget::parse(name).ok_or_else(|| {
                PropertyParseError::new(
                    slice_span(item),
                    format!("unknown `-nt-shader` target `{name}`"),
                )
            })?
        }
        None => ShaderTarget::Fill,
    };
    let resources = source.resource().cloned().into_iter().collect();
    Ok(ParsedNanaProperty {
        op: NanaStyleOp::Shader(ShaderStyle { source, target }),
        resources,
    })
}

fn parse_material(
    context: &PropertyParseContext<'_>,
    values: &[ComponentValue],
) -> Result<ParsedNanaProperty, PropertyParseError> {
    let items = split_whitespace_items(trim_ws(values));
    let [item] = items.as_slice() else {
        return Err(PropertyParseError::new(
            slice_span(values),
            "`-nt-material` expects one material URL or name",
        ));
    };
    if single_ident(item) == Some("none") {
        return Ok(ParsedNanaProperty {
            op: NanaStyleOp::Material(MaterialStyle {
                source: StyleSource::None,
            }),
            resources: Vec::new(),
        });
    }
    let source = material_source(context, item)?;
    let resources = source.resource().cloned().into_iter().collect();
    Ok(ParsedNanaProperty {
        op: NanaStyleOp::Material(MaterialStyle { source }),
        resources,
    })
}

fn parse_motion(
    _context: &PropertyParseContext<'_>,
    values: &[ComponentValue],
) -> Result<ParsedNanaProperty, PropertyParseError> {
    let items = split_whitespace_items(trim_ws(values));
    if items.is_empty() || items.len() > 2 {
        return Err(PropertyParseError::new(
            slice_span(values),
            "`-nt-motion` expects a preset name and an optional duration",
        ));
    }
    let name = single_ident(items[0])
        .filter(|name| !name.is_empty())
        .ok_or_else(|| {
            PropertyParseError::new(
                slice_span(items[0]),
                "`-nt-motion` preset must be an identifier",
            )
        })?;
    if name.len() > 64 {
        return Err(PropertyParseError::new(
            slice_span(items[0]),
            "`-nt-motion` preset exceeds 64 bytes",
        ));
    }
    let duration_ms = if let Some(item) = items.get(1) {
        let duration = parse_time_ms(item)
            .filter(|duration| duration.is_finite() && *duration >= 0.0)
            .ok_or_else(|| {
                PropertyParseError::new(
                    slice_span(item),
                    "`-nt-motion` duration must be a non-negative CSS time",
                )
            })?;
        Some(duration)
    } else {
        None
    };
    Ok(ParsedNanaProperty {
        op: NanaStyleOp::Motion(MotionStyle {
            preset: Some(Arc::from(name)),
            duration_ms,
            ..MotionStyle::default()
        }),
        resources: Vec::new(),
    })
}

fn parse_contour(
    _context: &PropertyParseContext<'_>,
    values: &[ComponentValue],
) -> Result<ParsedNanaProperty, PropertyParseError> {
    let items = split_whitespace_items(trim_ws(values));
    let [item] = items.as_slice() else {
        return Err(PropertyParseError::new(
            slice_span(values),
            "`-nt-contour` expects one preset name",
        ));
    };
    let name = single_ident(item).ok_or_else(|| {
        PropertyParseError::new(
            slice_span(item),
            "`-nt-contour` preset must be an identifier",
        )
    })?;
    let kind = ContourKind::parse(name).ok_or_else(|| {
        PropertyParseError::new(slice_span(item), format!("unknown contour preset `{name}`"))
    })?;
    Ok(ParsedNanaProperty {
        op: NanaStyleOp::Contour(ContourStyle { kind }),
        resources: Vec::new(),
    })
}

fn parse_motif(
    _context: &PropertyParseContext<'_>,
    values: &[ComponentValue],
) -> Result<ParsedNanaProperty, PropertyParseError> {
    let items = split_whitespace_items(trim_ws(values));
    let [item] = items.as_slice() else {
        return Err(PropertyParseError::new(
            slice_span(values),
            "`-nt-motif` expects one preset name",
        ));
    };
    let name = single_ident(item).ok_or_else(|| {
        PropertyParseError::new(slice_span(item), "`-nt-motif` preset must be an identifier")
    })?;
    let kind = MotifKind::parse(name).ok_or_else(|| {
        PropertyParseError::new(slice_span(item), format!("unknown motif preset `{name}`"))
    })?;
    Ok(ParsedNanaProperty {
        op: NanaStyleOp::Motif(MotifStyle { kind }),
        resources: Vec::new(),
    })
}

fn image_resource(
    context: &PropertyParseContext<'_>,
    item: &[ComponentValue],
    role: StyleResourceRole,
) -> Result<StyleResourceRef, PropertyParseError> {
    let [value] = item else {
        return Err(PropertyParseError::new(
            slice_span(item),
            "expected one image resource",
        ));
    };
    let path = value.as_url().ok_or_else(|| {
        PropertyParseError::new(
            value.span(),
            "expected `url(...)` for a package image resource",
        )
    })?;
    StyleResourceRef::new(
        context.file,
        StyleResourceKind::Image,
        role,
        path,
        context.property,
        value.span(),
    )
    .map_err(|message| PropertyParseError::new(value.span(), message))
}

fn image_path_resource(
    context: &PropertyParseContext<'_>,
    item: &[ComponentValue],
    role: StyleResourceRole,
) -> Result<StyleResourceRef, PropertyParseError> {
    let [value] = trim_ws(item) else {
        return Err(PropertyParseError::new(
            slice_span(item),
            "expected a quoted package-relative resource path",
        ));
    };
    let path = match value {
        ComponentValue::Token(token) => match &token.token {
            Token::String(path) => Some(path.as_str()),
            _ => None,
        },
        _ => value.as_url(),
    }
    .ok_or_else(|| {
        PropertyParseError::new(
            value.span(),
            "expected a quoted package-relative resource path",
        )
    })?;
    StyleResourceRef::new(
        context.file,
        StyleResourceKind::Image,
        role,
        path,
        context.property,
        value.span(),
    )
    .map_err(|message| PropertyParseError::new(value.span(), message))
}

fn shader_source(
    context: &PropertyParseContext<'_>,
    item: &[ComponentValue],
) -> Result<StyleSource, PropertyParseError> {
    if let Some((name, args, span)) = single_function(item) {
        if !name.eq_ignore_ascii_case("effect") {
            return Err(PropertyParseError::new(
                span,
                "`-nt-shader` uses `effect(\"name\")` or `url(\"path\")`",
            ));
        }
        let args = split_function_arguments(args);
        let [value] = args.as_slice() else {
            return Err(PropertyParseError::new(
                span,
                "`effect(...)` expects exactly one declared shader name",
            ));
        };
        return named_source(context, value, "shader", "effect(...)");
    }
    style_source(
        context,
        item,
        StyleResourceKind::Shader,
        StyleResourceRole::Shader,
        "shader",
    )
}

fn material_source(
    context: &PropertyParseContext<'_>,
    item: &[ComponentValue],
) -> Result<StyleSource, PropertyParseError> {
    if let Some((name, args, span)) = single_function(item) {
        if !name.eq_ignore_ascii_case("material") {
            return Err(PropertyParseError::new(
                span,
                "`-nt-material` uses `material(\"name\")`, a name, or `url(\"path\")`",
            ));
        }
        let args = split_function_arguments(args);
        let [value] = args.as_slice() else {
            return Err(PropertyParseError::new(
                span,
                "`material(...)` expects exactly one declared material name",
            ));
        };
        return named_source(context, value, "material", "material(...)");
    }
    style_source(
        context,
        item,
        StyleResourceKind::Material,
        StyleResourceRole::Material,
        "material",
    )
}

fn named_source(
    context: &PropertyParseContext<'_>,
    item: &[ComponentValue],
    label: &str,
    syntax: &str,
) -> Result<StyleSource, PropertyParseError> {
    let [value] = trim_ws(item) else {
        return Err(PropertyParseError::new(
            slice_span(item),
            format!("`{syntax}` expects one {label} identifier string"),
        ));
    };
    let name = match value {
        ComponentValue::Token(token) => match &token.token {
            Token::String(name) | Token::Ident(name) => Some(name.as_str()),
            _ => None,
        },
        _ => None,
    }
    .filter(|name| !name.is_empty());
    let name = name.ok_or_else(|| {
        PropertyParseError::new(
            value.span(),
            format!("`{syntax}` expects one {label} identifier string"),
        )
    })?;
    if name.len() > 128 {
        return Err(PropertyParseError::new(
            value.span(),
            format!("{label} name exceeds 128 bytes"),
        ));
    }
    if value.as_url().is_some() {
        return style_source(
            context,
            item,
            if label == "shader" {
                StyleResourceKind::Shader
            } else {
                StyleResourceKind::Material
            },
            if label == "shader" {
                StyleResourceRole::Shader
            } else {
                StyleResourceRole::Material
            },
            label,
        );
    }
    Ok(StyleSource::Named(Arc::from(name)))
}

fn single_function(item: &[ComponentValue]) -> Option<(&str, &[ComponentValue], Span)> {
    match trim_ws(item) {
        [value] => match value {
            ComponentValue::Function { name, args, span } if !name.eq_ignore_ascii_case("url") => {
                Some((name.as_str(), args, *span))
            }
            _ => None,
        },
        _ => None,
    }
}

fn split_function_arguments(args: &[ComponentValue]) -> Vec<&[ComponentValue]> {
    let mut out = Vec::new();
    let mut start = 0;
    for (index, value) in args.iter().enumerate() {
        if matches!(value.as_token(), Some(Token::Comma)) || value.is_whitespace() {
            let segment = trim_ws(&args[start..index]);
            if !segment.is_empty() {
                out.push(segment);
            }
            start = index + 1;
        }
    }
    let segment = trim_ws(&args[start..]);
    if !segment.is_empty() {
        out.push(segment);
    }
    out
}

fn parse_insets(
    values: &[&[ComponentValue]],
    property: &str,
) -> Result<Vec<LengthSpec>, PropertyParseError> {
    if values.len() > 4 {
        return Err(PropertyParseError::new(
            values.last().map_or(Span::EMPTY, |value| slice_span(value)),
            format!("{property} accepts at most four inset lengths"),
        ));
    }
    values
        .iter()
        .map(|value| {
            parse_length_spec(value).ok_or_else(|| {
                PropertyParseError::new(
                    slice_span(value),
                    format!("{property} inset must be a CSS length or percentage"),
                )
            })
        })
        .collect()
}

fn item_has_delim(item: &[ComponentValue], delim: char) -> bool {
    matches!(
        trim_ws(item),
        [value] if matches!(value.as_token(), Some(Token::Delim(ch)) if *ch == delim)
    )
}

fn style_source(
    context: &PropertyParseContext<'_>,
    item: &[ComponentValue],
    kind: StyleResourceKind,
    role: StyleResourceRole,
    label: &str,
) -> Result<StyleSource, PropertyParseError> {
    let [value] = item else {
        return Err(PropertyParseError::new(
            slice_span(item),
            format!("expected one {label} URL or name"),
        ));
    };
    if let Some(path) = value.as_url() {
        return StyleResourceRef::new(
            context.file,
            kind,
            role,
            path,
            context.property,
            value.span(),
        )
        .map(StyleSource::Resource)
        .map_err(|message| PropertyParseError::new(value.span(), message));
    }
    let name = value
        .as_ident()
        .filter(|name| !name.is_empty())
        .ok_or_else(|| {
            PropertyParseError::new(
                value.span(),
                format!("expected a {label} URL or identifier"),
            )
        })?;
    if name.len() > 128 {
        return Err(PropertyParseError::new(
            value.span(),
            format!("{label} name exceeds 128 bytes"),
        ));
    }
    Ok(StyleSource::Named(Arc::from(name)))
}

fn single_ident(item: &[ComponentValue]) -> Option<&str> {
    match trim_ws(item) {
        [value] => value.as_ident(),
        _ => None,
    }
}

fn parse_opacity(item: &[ComponentValue]) -> Result<f32, PropertyParseError> {
    let [value] = trim_ws(item) else {
        return Err(PropertyParseError::new(
            slice_span(item),
            "opacity must be a number in 0..=1 or a percentage in 0..=100",
        ));
    };
    let opacity = match value.as_token() {
        Some(Token::Number { value, .. }) if *value >= 0.0 && *value <= 1.0 => *value as f32,
        Some(Token::Percentage(value)) if *value >= 0.0 && *value <= 100.0 => {
            (*value / 100.0) as f32
        }
        _ => {
            return Err(PropertyParseError::new(
                value.span(),
                "opacity must be a number in 0..=1 or a percentage in 0..=100",
            ));
        }
    };
    Ok(opacity)
}

fn expand_box(values: &[LengthSpec]) -> [LengthSpec; 4] {
    match values {
        [all] => [*all, *all, *all, *all],
        [vertical, horizontal] => [*vertical, *horizontal, *vertical, *horizontal],
        [top, horizontal, bottom] => [*top, *horizontal, *bottom, *horizontal],
        [top, right, bottom, left] => [*top, *right, *bottom, *left],
        _ => unreachable!("builtin property parser limits itself to four lengths"),
    }
}

fn slice_span(values: &[ComponentValue]) -> Span {
    match (values.first(), values.last()) {
        (Some(first), Some(last)) => first.span().merge(last.span()),
        _ => Span::EMPTY,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_registry_contains_the_seven_host_properties() {
        let registry = PropertyParserRegistry::builtin();
        for name in [
            "-nt-frame",
            "-nt-decor",
            "-nt-shader",
            "-nt-material",
            "-nt-motion",
            "-nt-contour",
            "-nt-motif",
        ] {
            assert!(registry.contains(name), "{name}");
        }
        assert!(!valid_property_name("--nt-frame"));
        assert!(!valid_property_name("-nt-"));
        assert!(!valid_property_name("motif"));
    }
}
