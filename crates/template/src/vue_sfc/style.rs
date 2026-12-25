//! Constrained `<style scoped>` compiler.
//!
//! Accepts only single-class selectors (`.foo`), allowed layout properties, and
//! DesignSystem color tokens (`var(--accent | --text | --text-muted | --text-on-accent | --sc-tier-1..6)`).
//! Rejects hardcoded colors and complex selectors with exact source `(line, column)` errors.

use std::collections::BTreeMap;

use nana_ui_core::{AlignSpec, JustifySpec, LayoutStyle, LengthSpec, OverflowSpec, PositionSpec};
use nana_ui_css::syntax::{
    AtRule, BlockKind, ComponentValue, CssDiag, DiagCode, QualifiedRule, Rule,
    parse_declarations_from_values, parse_selector_list, parse_stylesheet,
    serialize_component_values,
};
use nana_ui_css::{CompileContext, CompiledDecls, VarScope};
use nanatype_model::Rgba8;

use crate::design_system::ThemeColor;
use crate::style::{Edges, InsetSide, Insets, Spacing};
use crate::template::{AxisAlign, JustifyContent, NodeLayout, PositionMode, SizeSpec};
use nanatype_pkg::SkinDiagnostic;

use super::sfc::{SfcBlock, SourceMap};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CssColorToken {
    Accent,
    Text,
    TextMuted,
    TextOnAccent,
    ScTier(u8),
}

impl CssColorToken {
    pub fn parse(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        let inner = trimmed.strip_prefix("var(")?.strip_suffix(')')?.trim();
        match inner {
            "--accent" => Some(Self::Accent),
            "--text" => Some(Self::Text),
            "--text-muted" => Some(Self::TextMuted),
            "--text-on-accent" => Some(Self::TextOnAccent),
            "--sc-tier-1" => Some(Self::ScTier(1)),
            "--sc-tier-2" => Some(Self::ScTier(2)),
            "--sc-tier-3" => Some(Self::ScTier(3)),
            "--sc-tier-4" => Some(Self::ScTier(4)),
            "--sc-tier-5" => Some(Self::ScTier(5)),
            "--sc-tier-6" => Some(Self::ScTier(6)),
            _ => None,
        }
    }

    pub fn to_theme_color(self) -> ThemeColor {
        match self {
            Self::Accent => ThemeColor::Accent,
            Self::Text => ThemeColor::Text,
            Self::TextMuted => ThemeColor::TextMuted,
            Self::TextOnAccent => ThemeColor::TextOnAccent,
            Self::ScTier(1) => ThemeColor::Rgba(Rgba8::rgb(0x2a, 0x60, 0xb2)),
            Self::ScTier(2) => ThemeColor::Rgba(Rgba8::rgb(0x42, 0x7d, 0x9e)),
            Self::ScTier(3) => ThemeColor::Rgba(Rgba8::rgb(0xe2, 0xb5, 0x2b)),
            Self::ScTier(4) => ThemeColor::Rgba(Rgba8::rgb(0xe0, 0x94, 0x43)),
            Self::ScTier(5) => ThemeColor::Rgba(Rgba8::rgb(0xe5, 0x4d, 0x4d)),
            Self::ScTier(6) => ThemeColor::Rgba(Rgba8::rgb(0xab, 0x1a, 0x32)),
            Self::ScTier(_) => unreachable!(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ScopedStyleRule {
    pub width: Option<SizeSpec>,
    pub height: Option<SizeSpec>,
    pub min_width: Option<f32>,
    pub max_width: Option<f32>,
    pub min_height: Option<f32>,
    pub max_height: Option<f32>,
    pub padding: Spacing,
    pub margin: Spacing,
    pub gap: Option<f32>,
    pub flex_grow: Option<f32>,
    pub flex_shrink: Option<f32>,
    pub align_items: Option<AxisAlign>,
    pub justify_content: Option<JustifyContent>,
    pub clip: Option<bool>,
    pub position: Option<PositionMode>,
    pub inset: Insets,
    pub z_index: Option<i16>,
    pub opacity: Option<f32>,
    pub border_radius: Option<f32>,
    pub color: Option<CssColorToken>,
}

impl ScopedStyleRule {
    pub fn merge_from(&mut self, other: &Self) {
        if other.width.is_some() {
            self.width = other.width;
        }
        if other.height.is_some() {
            self.height = other.height;
        }
        if other.min_width.is_some() {
            self.min_width = other.min_width;
        }
        if other.max_width.is_some() {
            self.max_width = other.max_width;
        }
        if other.min_height.is_some() {
            self.min_height = other.min_height;
        }
        if other.max_height.is_some() {
            self.max_height = other.max_height;
        }
        self.padding = other.padding.or(self.padding);
        self.margin = other.margin.or(self.margin);
        if other.gap.is_some() {
            self.gap = other.gap;
        }
        if other.flex_grow.is_some() {
            self.flex_grow = other.flex_grow;
        }
        if other.flex_shrink.is_some() {
            self.flex_shrink = other.flex_shrink;
        }
        if other.align_items.is_some() {
            self.align_items = other.align_items;
        }
        if other.justify_content.is_some() {
            self.justify_content = other.justify_content;
        }
        if other.clip.is_some() {
            self.clip = other.clip;
        }
        if other.position.is_some() {
            self.position = other.position;
        }
        self.inset = other.inset.or(self.inset);
        if other.z_index.is_some() {
            self.z_index = other.z_index;
        }
        if other.opacity.is_some() {
            self.opacity = other.opacity;
        }
        if other.border_radius.is_some() {
            self.border_radius = other.border_radius;
        }
        if other.color.is_some() {
            self.color = other.color;
        }
    }

    pub fn apply_to_layout(&self, layout: &mut NodeLayout) {
        if let Some(w) = self.width {
            layout.width = Some(w);
        }
        if let Some(h) = self.height {
            layout.height = Some(h);
        }
        if let Some(v) = self.min_width {
            layout.min_width = Some(v);
        }
        if let Some(v) = self.max_width {
            layout.max_width = Some(v);
        }
        if let Some(v) = self.min_height {
            layout.min_height = Some(v);
        }
        if let Some(v) = self.max_height {
            layout.max_height = Some(v);
        }
        layout.padding = self.padding.or(layout.padding);
        layout.margin = self.margin.or(layout.margin);
        if let Some(g) = self.flex_grow {
            layout.flex_grow = Some(g);
        }
        if let Some(s) = self.flex_shrink {
            layout.flex_shrink = Some(s);
        }
        if let Some(c) = self.clip {
            layout.clip = c;
        }
        if let Some(pos) = self.position {
            layout.position = pos;
        }
        layout.inset = self.inset.or(layout.inset);
        if let Some(z) = self.z_index {
            layout.z_index = z;
        }
        if let Some(op) = self.opacity {
            layout.opacity = op;
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct StyleSheet {
    pub classes: BTreeMap<String, ScopedStyleRule>,
}

impl StyleSheet {
    pub fn resolve_classes(&self, class_attr: Option<&str>) -> ScopedStyleRule {
        let mut merged = ScopedStyleRule::default();
        if let Some(raw) = class_attr {
            for cls in raw.split_whitespace() {
                if let Some(rule) = self.classes.get(cls) {
                    merged.merge_from(rule);
                }
            }
        }
        merged
    }
}

/// Parse `<style scoped>` CSS into [`StyleSheet`].
pub fn parse_scoped_style(
    source: &str,
    map: &SourceMap,
    block: Option<&SfcBlock>,
) -> Result<StyleSheet, Vec<SkinDiagnostic>> {
    let Some(block) = block else {
        return Ok(StyleSheet::default());
    };

    let mut sheet = StyleSheet::default();
    let css = block.content.as_str();
    let parsed = parse_stylesheet(css);
    let mut diagnostics: Vec<(usize, SkinDiagnostic)> = Vec::new();
    let mut stop_before: Option<usize> = None;

    for parsed_rule in &parsed.rules {
        match parsed_rule {
            Rule::Qualified(qualified) => {
                let selector_offset = qualified.prelude_span.start;
                if rule_has_nested_or_unclosed_block(qualified, css) {
                    diagnostics.push((
                        selector_offset,
                        map.error(
                            source,
                            block.content_offset + selector_offset,
                            "style",
                            "unclosed `{` in CSS rule",
                        ),
                    ));
                    stop_before = Some(selector_offset);
                    break;
                }

                let Some(class_name) = constrained_class_selector(qualified, css) else {
                    let selector_raw = qualified.prelude_span.slice(css).trim();
                    diagnostics.push((
                        selector_offset,
                        map.error(
                            source,
                            block.content_offset + selector_offset,
                            "style.selector",
                            format!(
                                "unsupported CSS selector `{selector_raw}`; only single-class selectors (`.foo`) are allowed"
                            ),
                        ),
                    ));
                    continue;
                };

                let mut style_rule = ScopedStyleRule::default();
                let mut declaration_diagnostics = Vec::new();
                let declarations =
                    parse_declarations_from_values(&qualified.block, &mut declaration_diagnostics);
                let mut ordered_declaration_diagnostics = Vec::new();

                for diagnostic in declaration_diagnostics {
                    ordered_declaration_diagnostics.push((
                        diagnostic.span.start,
                        map.error(
                            source,
                            block.content_offset + diagnostic.span.start,
                            "style",
                            format!(
                                "malformed CSS declaration `{}`",
                                diagnostic.span.slice(css).trim()
                            ),
                        ),
                    ));
                }
                for declaration in &declarations {
                    let mut errors = Vec::new();
                    apply_scoped_declaration(
                        declaration,
                        block.content_offset,
                        source,
                        map,
                        &mut style_rule,
                        &mut errors,
                    );
                    for error in errors {
                        ordered_declaration_diagnostics.push((declaration.span.start, error));
                    }
                }
                ordered_declaration_diagnostics.sort_by_key(|(offset, _)| *offset);
                diagnostics.extend(ordered_declaration_diagnostics);
                sheet
                    .classes
                    .entry(class_name)
                    .and_modify(|existing| existing.merge_from(&style_rule))
                    .or_insert(style_rule);
            }
            Rule::At(rule) => {
                if at_rule_has_nested_or_unclosed_block(rule, css) {
                    diagnostics.push((
                        rule.span.start,
                        map.error(
                            source,
                            block.content_offset + rule.span.start,
                            "style",
                            "unclosed `{` in CSS rule",
                        ),
                    ));
                    stop_before = Some(rule.span.start);
                    break;
                }
                let selector_end = rule.block_span.map_or(rule.span.end, |span| span.start);
                let selector_raw = &css[rule.span.start..selector_end];
                diagnostics.push((
                    rule.span.start,
                    map.error(
                        source,
                        block.content_offset + rule.span.start,
                        "style.selector",
                        format!(
                            "unsupported CSS selector `{}`; only single-class selectors (`.foo`) are allowed",
                            selector_raw.trim()
                        ),
                    ),
                ));
            }
        }
    }

    let has_missing_rule = parsed
        .diags
        .iter()
        .any(is_missing_qualified_rule_diagnostic);
    for diagnostic in &parsed.diags {
        if stop_before.is_some_and(|stop| diagnostic.span.start >= stop) {
            continue;
        }
        match diagnostic.code {
            DiagCode::UnterminatedComment if !has_missing_rule => {
                diagnostics.push((
                    diagnostic.span.start,
                    map.error(
                        source,
                        block.content_offset + diagnostic.span.start,
                        "style",
                        "unclosed CSS comment",
                    ),
                ));
            }
            _ if is_missing_qualified_rule_diagnostic(diagnostic) => {
                diagnostics.push((
                    diagnostic.span.start,
                    map.error(
                        source,
                        block.content_offset + diagnostic.span.start,
                        "style",
                        "expected `{` after CSS selector",
                    ),
                ));
            }
            _ => {}
        }
    }
    diagnostics.sort_by_key(|(offset, _)| *offset);

    if diagnostics.is_empty() {
        Ok(sheet)
    } else {
        Err(diagnostics
            .into_iter()
            .map(|(_, diagnostic)| diagnostic)
            .collect())
    }
}

fn is_missing_qualified_rule_diagnostic(diagnostic: &CssDiag) -> bool {
    diagnostic.code == DiagCode::SyntaxError
        && diagnostic
            .message
            .starts_with("qualified rule missing `{ ... }` block")
}

fn rule_has_nested_or_unclosed_block(rule: &QualifiedRule, css: &str) -> bool {
    block_is_unclosed(css, rule.block_span) || contains_curly_block(&rule.block)
}

fn at_rule_has_nested_or_unclosed_block(rule: &AtRule, css: &str) -> bool {
    match (&rule.block, rule.block_span) {
        (Some(block), Some(span)) => block_is_unclosed(css, span) || contains_curly_block(block),
        _ => false,
    }
}

fn block_is_unclosed(css: &str, span: nana_ui_css::Span) -> bool {
    span.end <= span.start || css.as_bytes().get(span.end - 1) != Some(&b'}')
}

fn contains_curly_block(values: &[ComponentValue]) -> bool {
    values.iter().any(|value| match value {
        ComponentValue::SimpleBlock {
            kind: BlockKind::Curly,
            ..
        } => true,
        ComponentValue::SimpleBlock { values, .. } => contains_curly_block(values),
        ComponentValue::Function { args, .. } => contains_curly_block(args),
        ComponentValue::Token(_) => false,
    })
}

fn constrained_class_selector(rule: &QualifiedRule, css: &str) -> Option<String> {
    let mut selector_diagnostics = Vec::new();
    let selectors = parse_selector_list(&rule.prelude, &mut selector_diagnostics)?;
    if !selector_diagnostics.is_empty() || selectors.0.len() != 1 {
        return None;
    }
    let selector = &selectors.0[0];
    if !selector.rest.is_empty() {
        return None;
    }
    let compound = &selector.head;
    if compound.nesting
        || compound.type_sel.is_some()
        || compound.id.is_some()
        || !compound.extra_ids.is_empty()
        || !compound.attrs.is_empty()
        || !compound.pseudos.is_empty()
        || compound.pseudo_element.is_some()
        || compound.classes.len() != 1
    {
        return None;
    }
    let name = &compound.classes[0];
    if name.is_empty()
        || name.starts_with(|c: char| c.is_ascii_digit())
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return None;
    }
    let raw = rule.prelude_span.slice(css).trim();
    (raw.strip_prefix('.') == Some(name.as_str())).then(|| name.clone())
}

fn apply_scoped_declaration(
    declaration: &nana_ui_css::Declaration,
    content_offset: usize,
    full_source: &str,
    map: &SourceMap,
    rule: &mut ScopedStyleRule,
    diags: &mut Vec<SkinDiagnostic>,
) {
    let prop = declaration.name.to_ascii_lowercase();
    let mut serialized = serialize_component_values(&declaration.value);
    if declaration.important {
        serialized.push_str(" !important");
    }
    let val = serialized.trim();
    let decl_offset = content_offset + declaration.span.start;
    let err_at = |msg: String| map.error(full_source, decl_offset, format!("style.{prop}"), msg);

    if declaration.important {
        diags.push(err_at(format!(
            "invalid `{prop}` value `{val}`: `!important` is not allowed"
        )));
        return;
    }
    if prop == "color" {
        match CssColorToken::parse(val) {
            Some(token) => rule.color = Some(token),
            None => diags.push(err_at(format!(
                "hardcoded or unknown color `{val}`; use a DesignSystem token `var(--accent | --text | --text-muted | --text-on-accent | --sc-tier-1..6)`"
            ))),
        }
        return;
    }
    if forbidden_visual_property(&prop) {
        diags.push(err_at(format!(
            "property `{prop}` is forbidden in `<style scoped>`; surfaces and borders are owned by the active skin's DesignSystem / Skin Kit"
        )));
        return;
    }
    if !allowed_layout_property(&prop) {
        diags.push(err_at(format!(
            "unsupported CSS property `{prop}` in constrained `<style scoped>`"
        )));
        return;
    }

    let mut css_diagnostics = Vec::new();
    let CompiledDecls {
        ops,
        transitions,
        animations,
        custom_props,
    } = nana_ui_css::compile_declarations(
        std::slice::from_ref(declaration),
        &VarScope::new(),
        None,
        &CompileContext::default(),
        &mut css_diagnostics,
    );
    let reasons = css_diagnostics
        .into_iter()
        .filter(|diagnostic| diagnostic.severity == nana_ui_css::DiagSeverity::Error)
        .map(|diagnostic| diagnostic.message)
        .collect::<Vec<_>>();
    if !reasons.is_empty()
        || !transitions.is_empty()
        || !animations.is_empty()
        || !custom_props.is_empty()
    {
        let detail = if reasons.is_empty() {
            "unsupported CSS lowering".to_owned()
        } else {
            reasons.join("; ")
        };
        diags.push(err_at(format!("invalid `{prop}` value `{val}`: {detail}")));
        return;
    }

    let mut layout = LayoutStyle::default();
    nana_ui_css::apply_style_ops(&mut layout, &ops);
    if let Err(message) = apply_lowered_property(&prop, val, &layout, rule) {
        diags.push(err_at(message));
    }
}

fn forbidden_visual_property(property: &str) -> bool {
    matches!(
        property,
        "background"
            | "background-color"
            | "background-image"
            | "border"
            | "border-color"
            | "border-top-color"
            | "border-right-color"
            | "border-bottom-color"
            | "border-left-color"
            | "outline-color"
            | "box-shadow"
    )
}

fn allowed_layout_property(property: &str) -> bool {
    matches!(
        property,
        "width"
            | "height"
            | "min-width"
            | "max-width"
            | "min-height"
            | "max-height"
            | "padding"
            | "padding-left"
            | "padding-top"
            | "padding-right"
            | "padding-bottom"
            | "margin"
            | "margin-left"
            | "margin-top"
            | "margin-right"
            | "margin-bottom"
            | "gap"
            | "flex-grow"
            | "flex-shrink"
            | "align-items"
            | "justify-content"
            | "overflow"
            | "position"
            | "inset"
            | "top"
            | "right"
            | "bottom"
            | "left"
            | "z-index"
            | "opacity"
            | "border-radius"
    )
}

fn apply_lowered_property(
    property: &str,
    raw: &str,
    layout: &LayoutStyle,
    rule: &mut ScopedStyleRule,
) -> Result<(), String> {
    let invalid = |detail: &str| format!("invalid `{property}` value `{raw}`: {detail}");
    match property {
        "width" => {
            rule.width = Some(size_spec(layout.width).ok_or_else(|| invalid("unsupported size"))?);
        }
        "height" => {
            rule.height =
                Some(size_spec(layout.height).ok_or_else(|| invalid("unsupported size"))?);
        }
        "min-width" => rule.min_width = Some(non_negative_px(layout.min_width, invalid)?),
        "max-width" => rule.max_width = Some(non_negative_px(layout.max_width, invalid)?),
        "min-height" => rule.min_height = Some(non_negative_px(layout.min_height, invalid)?),
        "max-height" => rule.max_height = Some(non_negative_px(layout.max_height, invalid)?),
        "padding" => {
            rule.padding = px_edges(
                layout.padding,
                [
                    layout.padding_top,
                    layout.padding_right,
                    layout.padding_bottom,
                    layout.padding_left,
                ],
                false,
                invalid,
            )?
            .into();
        }
        "padding-top" => rule.padding.top = Some(px_side(layout.padding_top, false, invalid)?),
        "padding-right" => {
            rule.padding.right = Some(px_side(layout.padding_right, false, invalid)?)
        }
        "padding-bottom" => {
            rule.padding.bottom = Some(px_side(layout.padding_bottom, false, invalid)?)
        }
        "padding-left" => rule.padding.left = Some(px_side(layout.padding_left, false, invalid)?),
        "margin" => {
            rule.margin = px_edges(
                layout.margin,
                [
                    layout.margin_top,
                    layout.margin_right,
                    layout.margin_bottom,
                    layout.margin_left,
                ],
                true,
                invalid,
            )?
            .into();
        }
        "margin-top" => rule.margin.top = Some(px_side(layout.margin_top, true, invalid)?),
        "margin-right" => rule.margin.right = Some(px_side(layout.margin_right, true, invalid)?),
        "margin-bottom" => rule.margin.bottom = Some(px_side(layout.margin_bottom, true, invalid)?),
        "margin-left" => rule.margin.left = Some(px_side(layout.margin_left, true, invalid)?),
        "gap" => {
            if layout.row_gap.is_some() || layout.column_gap.is_some() {
                return Err(invalid("two-axis gap is not supported"));
            }
            rule.gap = Some(non_negative_px(layout.gap, invalid)?);
        }
        "flex-grow" => rule.flex_grow = Some(non_negative_number(layout.flex_grow, invalid)?),
        "flex-shrink" => {
            rule.flex_shrink = Some(non_negative_number(layout.flex_shrink, invalid)?);
        }
        "align-items" => {
            rule.align_items = Some(match layout.align_items {
                AlignSpec::Start => AxisAlign::Start,
                AlignSpec::Center => AxisAlign::Center,
                AlignSpec::End => AxisAlign::End,
                AlignSpec::Stretch => AxisAlign::Stretch,
                _ => return Err(invalid("unsupported alignment")),
            });
        }
        "justify-content" => {
            rule.justify_content = Some(match layout.justify_content {
                JustifySpec::Start => JustifyContent::Start,
                JustifySpec::Center => JustifyContent::Center,
                JustifySpec::End => JustifyContent::End,
                JustifySpec::SpaceBetween => JustifyContent::SpaceBetween,
                JustifySpec::SpaceAround => JustifyContent::SpaceAround,
                _ => return Err(invalid("unsupported distribution")),
            });
        }
        "overflow" => {
            if layout.overflow_x != layout.overflow_y {
                return Err(invalid("mixed overflow axes are not supported"));
            }
            rule.clip = Some(match layout.overflow_x {
                OverflowSpec::Hidden => true,
                OverflowSpec::Visible => false,
                _ => return Err(invalid("expected `hidden` or `visible`")),
            });
        }
        "position" => {
            rule.position = Some(match layout.position {
                PositionSpec::Static => PositionMode::Flow,
                PositionSpec::Relative => PositionMode::Relative,
                PositionSpec::Absolute => PositionMode::Absolute,
                _ => return Err(invalid("expected `relative`, `static`, or `absolute`")),
            });
        }
        "inset" => {
            rule.inset = Insets {
                top: Some(inset_side(layout.offset_top, invalid)?),
                right: Some(inset_side(layout.offset_right, invalid)?),
                bottom: Some(inset_side(layout.offset_bottom, invalid)?),
                left: Some(inset_side(layout.offset_left, invalid)?),
            };
        }
        "top" => rule.inset.top = Some(inset_side(layout.offset_top, invalid)?),
        "right" => rule.inset.right = Some(inset_side(layout.offset_right, invalid)?),
        "bottom" => rule.inset.bottom = Some(inset_side(layout.offset_bottom, invalid)?),
        "left" => rule.inset.left = Some(inset_side(layout.offset_left, invalid)?),
        "z-index" => {
            let value = layout
                .z_index
                .and_then(|value| i16::try_from(value).ok())
                .ok_or_else(|| invalid("expected an integer in the 16-bit range"))?;
            rule.z_index = Some(value);
        }
        "opacity" => {
            let value = layout
                .opacity
                .filter(|value| value.is_finite() && (0.0..=1.0).contains(value))
                .ok_or_else(|| invalid("must be 0..=1"))?;
            rule.opacity = Some(value);
        }
        "border-radius" => {
            let value = layout
                .border_radius
                .filter(|value| value.is_finite() && *value >= 0.0)
                .ok_or_else(|| invalid("expected a non-negative pixel length"))?;
            rule.border_radius = Some(value);
        }
        _ => return Err(invalid("property has no template layout mapping")),
    }
    Ok(())
}

fn size_spec(length: Option<LengthSpec>) -> Option<SizeSpec> {
    match length {
        Some(LengthSpec::Px(value)) if value.is_finite() && value >= 0.0 => {
            Some(SizeSpec::Px(value))
        }
        Some(LengthSpec::Percent(value)) if value.is_finite() && (0.0..=400.0).contains(&value) => {
            Some(SizeSpec::Percent(value))
        }
        Some(LengthSpec::Fill) => Some(SizeSpec::Fill),
        Some(
            LengthSpec::Auto
            | LengthSpec::Shrink
            | LengthSpec::MinContent
            | LengthSpec::MaxContent
            | LengthSpec::FitContent,
        )
        | None => Some(SizeSpec::Auto),
        _ => None,
    }
}

fn non_negative_px(
    value: Option<LengthSpec>,
    invalid: impl Fn(&str) -> String,
) -> Result<f32, String> {
    match value {
        Some(LengthSpec::Px(value)) if value.is_finite() && value >= 0.0 => Ok(value),
        _ => Err(invalid("expected a non-negative pixel length")),
    }
}

fn non_negative_number(
    value: Option<f32>,
    invalid: impl Fn(&str) -> String,
) -> Result<f32, String> {
    value
        .filter(|value| value.is_finite() && *value >= 0.0)
        .ok_or_else(|| invalid("expected a non-negative number"))
}

/// A written inset side. The CSS lowering reports `auto` as no length.
fn inset_side(
    value: Option<LengthSpec>,
    invalid: impl Fn(&str) -> String,
) -> Result<InsetSide, String> {
    match value {
        None => Ok(InsetSide::Auto),
        Some(LengthSpec::Px(value)) if value.is_finite() => Ok(InsetSide::Px(value)),
        _ => Err(invalid("expected pixel lengths")),
    }
}

fn px_side(
    value: Option<LengthSpec>,
    allow_negative: bool,
    invalid: impl Fn(&str) -> String,
) -> Result<f32, String> {
    match value {
        Some(LengthSpec::Px(value)) if value.is_finite() && (allow_negative || value >= 0.0) => {
            Ok(value)
        }
        _ => Err(invalid("expected pixel lengths")),
    }
}

fn px_edges(
    uniform: Option<LengthSpec>,
    sides: [Option<LengthSpec>; 4],
    allow_negative: bool,
    invalid: impl Fn(&str) -> String,
) -> Result<Edges, String> {
    let px = |value| px_side(value, allow_negative, &invalid);
    let fallback = match uniform {
        Some(value) => px(Some(value))?,
        None => 0.0,
    };
    Ok(Edges::trbl(
        match sides[0] {
            Some(value) => px(Some(value))?,
            None => fallback,
        },
        match sides[1] {
            Some(value) => px(Some(value))?,
            None => fallback,
        },
        match sides[2] {
            Some(value) => px(Some(value))?,
            None => fallback,
        },
        match sides[3] {
            Some(value) => px(Some(value))?,
            None => fallback,
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use nanatype_pkg::{DiagnosticTarget, Severity};

    fn parse_style(css: &str) -> Result<StyleSheet, Vec<SkinDiagnostic>> {
        let prefix = "<template><Box /></template>\n<style scoped>\n";
        let source = format!("{prefix}{css}\n</style>");
        let map = SourceMap::new("style.vue", &source);
        let block = SfcBlock {
            tag: "style".to_owned(),
            attrs: Vec::new(),
            content: css.to_owned(),
            content_offset: prefix.len(),
            tag_offset: prefix.rfind("<style").unwrap(),
        };
        parse_scoped_style(&source, &map, Some(&block))
    }

    fn line_col(diagnostic: &SkinDiagnostic) -> (usize, usize) {
        let Some(DiagnosticTarget::Source { line, column, .. }) = &diagnostic.target else {
            panic!("expected source target, got {diagnostic:?}");
        };
        (*line, *column)
    }

    #[test]
    fn declarations_use_nana_css_spans_and_preserve_source_order() {
        let errors =
            parse_style(".panel {\n  width: nope;\n  broken;\n  color: #ff0000;\n}").unwrap_err();

        assert_eq!(
            errors
                .iter()
                .map(|diagnostic| diagnostic.field.as_str())
                .collect::<Vec<_>>(),
            vec!["style.width", "style", "style.color"]
        );
        assert_eq!(
            errors.iter().map(line_col).collect::<Vec<_>>(),
            vec![(4, 3), (5, 3), (6, 3)]
        );
        assert!(
            errors
                .iter()
                .all(|diagnostic| diagnostic.severity == Severity::Error)
        );
    }

    #[test]
    fn nana_css_comments_are_removed_but_important_remains_rejected() {
        let sheet = parse_style(".panel { width: /* width */ 320px; }").unwrap();
        assert_eq!(
            sheet.resolve_classes(Some("panel")).width,
            Some(SizeSpec::Px(320.0))
        );

        let errors = parse_style(".panel { width: 320px !important; }").unwrap_err();
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].field, "style.width");
        assert!(errors[0].message.contains("320px !important"));
        assert_eq!(line_col(&errors[0]), (3, 10));
    }

    #[test]
    fn padding_accepts_css_three_value_shorthand_and_width_requires_a_unit() {
        let sheet = parse_style(".panel { padding: 1px 2px 3px; width: 12px; }").unwrap();
        let rule = &sheet.classes["panel"];
        assert_eq!(rule.padding, Edges::trbl(1.0, 2.0, 3.0, 2.0).into());
        assert_eq!(rule.width, Some(SizeSpec::Px(12.0)));

        let errors = parse_style(".panel { width: 10; }").unwrap_err();
        assert_eq!(errors.len(), 1);
        assert!(errors[0].message.contains("invalid `width` value `10`"));
    }

    #[test]
    fn inset_sides_written_separately_are_all_kept() {
        let sheet = parse_style(".panel { left: 40px; top: 20px; }").unwrap();
        assert_eq!(
            sheet.classes["panel"].inset,
            Insets {
                left: Some(InsetSide::Px(40.0)),
                top: Some(InsetSide::Px(20.0)),
                ..Insets::default()
            }
        );
    }

    #[test]
    fn later_inset_declarations_win_side_by_side() {
        let px = |top, right, bottom, left| Insets::from(Edges::trbl(top, right, bottom, left));
        for (css, expected) in [
            ("inset: 1px 2px 3px 4px; left: 9px;", px(1.0, 2.0, 3.0, 9.0)),
            ("left: 9px; inset: 1px 2px 3px 4px;", px(1.0, 2.0, 3.0, 4.0)),
            (
                "left: 9px; left: 0;",
                Insets {
                    left: Some(InsetSide::Px(0.0)),
                    ..Insets::default()
                },
            ),
            (
                "inset: 1px 2px 3px 4px; right: auto;",
                Insets {
                    right: Some(InsetSide::Auto),
                    ..px(1.0, 2.0, 3.0, 4.0)
                },
            ),
        ] {
            let sheet = parse_style(&format!(".panel {{ {css} }}")).unwrap();
            assert_eq!(sheet.classes["panel"].inset, expected, "{css}");
        }
    }

    #[test]
    fn merged_classes_keep_the_inset_sides_the_later_one_did_not_write() {
        let sheet = parse_style(
            ".pin { left: 40px; top: 20px; }
             .move { top: 0; bottom: 5px; }
             .free { left: auto; }
             .split { left: 1px; }
             .split { top: 2px; }",
        )
        .unwrap();
        let px = |value| Some(InsetSide::Px(value));
        assert_eq!(
            sheet.resolve_classes(Some("pin move")).inset,
            Insets {
                top: px(0.0),
                right: None,
                bottom: px(5.0),
                left: px(40.0),
            }
        );
        assert_eq!(
            sheet.resolve_classes(Some("pin free")).inset,
            Insets {
                top: px(20.0),
                left: Some(InsetSide::Auto),
                ..Insets::default()
            }
        );
        assert_eq!(
            sheet.resolve_classes(Some("split")).inset,
            Insets {
                top: px(2.0),
                left: px(1.0),
                ..Insets::default()
            }
        );
    }

    #[test]
    fn later_spacing_declarations_win_side_by_side() {
        for (values, expected) in [
            (
                [("", "8px"), ("-left", "20px")],
                Edges::trbl(8.0, 8.0, 8.0, 20.0).into(),
            ),
            (
                [("-left", "20px"), ("", "1px 2px")],
                Edges::vh(1.0, 2.0).into(),
            ),
            (
                [("-top", "0"), ("-right", "3px")],
                Spacing {
                    top: Some(0.0),
                    right: Some(3.0),
                    ..Spacing::default()
                },
            ),
        ] {
            for property in ["padding", "margin"] {
                let css = values.map(|(side, value)| format!("{property}{side}: {value};"));
                let sheet = parse_style(&format!(".panel {{ {} }}", css.concat())).unwrap();
                let rule = &sheet.classes["panel"];
                let actual = if property == "padding" {
                    rule.padding
                } else {
                    rule.margin
                };
                assert_eq!(actual, expected, "{css:?}");
            }
        }
    }

    #[test]
    fn merged_classes_keep_the_spacing_sides_the_later_one_did_not_write() {
        let sheet = parse_style(
            ".base { padding: 8px; margin: 8px; }
             .shift { padding-left: 20px; margin-top: -4px; }
             .split { padding-top: 1px; }
             .split { padding-bottom: 2px; }",
        )
        .unwrap();
        let merged = sheet.resolve_classes(Some("base shift"));
        assert_eq!(merged.padding, Edges::trbl(8.0, 8.0, 8.0, 20.0).into());
        assert_eq!(merged.margin, Edges::trbl(-4.0, 8.0, 8.0, 8.0).into());
        assert_eq!(
            sheet.resolve_classes(Some("split")).padding,
            Spacing {
                top: Some(1.0),
                bottom: Some(2.0),
                ..Spacing::default()
            }
        );
    }

    #[test]
    fn structural_failures_keep_rule_based_diagnostics() {
        for (css, expected_message) in [
            (".panel { width: 4px", "unclosed `{` in CSS rule"),
            (
                ".panel { .child { width: 4px; } }",
                "unclosed `{` in CSS rule",
            ),
            (".panel /*", "expected `{` after CSS selector"),
            ("/*", "unclosed CSS comment"),
        ] {
            let errors = parse_style(css).unwrap_err();
            assert_eq!(errors.len(), 1, "{css}: {errors:?}");
            assert_eq!(errors[0].field, "style", "{css}");
            assert_eq!(errors[0].message, expected_message, "{css}");
            assert_eq!(line_col(&errors[0]), (3, 1), "{css}");
        }
    }
}
