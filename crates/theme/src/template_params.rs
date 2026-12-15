//! Template fields bound to the template's own params.
//!
//! [`TypedParamBinding`] records typed in-memory [`ParamSite`]s produced by the
//! Vue SFC compiler and build-time template precompiler so user param updates
//! patch [`TemplateSpec`] fields directly without TOML re-parsing.

use std::collections::BTreeMap;

use nanatype_model::ParamValue;

use crate::design_system::{SurfaceRole, ThemeColor};
use crate::manifest::TextAlign;
use crate::params::{ParamSpec, ParamType};
use crate::{
    AxisAlign, ImageFit, JustifyContent, KitDensity, KitPropValue, ListDirection, ProgressVariant,
    SizeSpec, TemplateNode, TemplateSpec, TextTemplate,
};

fn whole_numbers(spec: &ParamSpec) -> bool {
    [spec.min, spec.max, Some(spec.step.unwrap_or(1.0))]
        .iter()
        .flatten()
        .all(|v| v.fract() == 0.0)
}

/// A step from a [`TemplateSpec`] root down to a target [`TemplateNode`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NodeStep {
    Root,
    ResponsivePortrait,
    ResponsiveSingleLine,
    ResponsiveRule(usize),
    BoxChild,
    Child(usize),
    ListItem,
    ListEmpty,
    KitSlot { slot: String, index: usize },
}

/// Which visual or layout field on a [`TemplateNode`] a [`ParamSite`] patches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParamField {
    LayoutWidth,
    LayoutHeight,
    LayoutMinWidth,
    LayoutMaxWidth,
    LayoutMinHeight,
    LayoutMaxHeight,
    LayoutFlexGrow,
    LayoutFlexShrink,
    LayoutOpacity,
    LayoutRotate,
    LayoutClip,
    Gap,
    Align,
    Justify,
    Wrap,
    Surface,
    TextSize,
    TextColor,
    TextAlign,
    MaxLines,
    Ellipsis,
    ImageFit,
    ImageRadius,
    ImageBlur,
    ImageTint,
    ProgressMax,
    ProgressThickness,
    ProgressVariant,
    DividerColor,
    DividerThickness,
    DividerVertical,
    MarqueeSpeed,
    MarqueeReverse,
    ListDirection,
    ListReverse,
    ListMaxItems,
    KitVariant,
    KitDensity,
    KitProp(String),
}

/// Format-agnostic typed binding site connecting a template parameter to a node field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParamSite {
    pub path: Vec<NodeStep>,
    pub field: ParamField,
    pub param: String,
    pub integer: bool,
}

/// Direct in-memory parameter bindings on a [`TemplateSpec`] without `toml::Table` overhead.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TypedParamBinding {
    pub sites: Vec<ParamSite>,
}

impl TypedParamBinding {
    pub fn is_empty(&self) -> bool {
        self.sites.is_empty()
    }

    pub fn params(&self) -> impl Iterator<Item = &str> {
        self.sites.iter().map(|s| s.param.as_str())
    }

    /// Patch `spec` directly in memory. Returns `true` if any field changed.
    pub fn apply_in_place(
        &self,
        spec: &mut TemplateSpec,
        values: &BTreeMap<String, ParamValue>,
    ) -> bool {
        let mut changed = false;
        for site in &self.sites {
            let Some(param_spec) = spec.params.get(&site.param).cloned() else {
                continue;
            };
            let Some(value) = values.get(&site.param) else {
                continue;
            };
            let Some(node) = resolve_node_mut(spec, &site.path) else {
                continue;
            };
            if patch_node_field(node, &site.field, &param_spec, value, site.integer) {
                changed = true;
            }
        }
        changed
    }

    /// Clone `spec`, patch all matching [`ParamSite`]s in memory, and validate.
    /// Returns `None` if validation fails (callers keep defaults).
    pub fn apply(
        &self,
        spec: &TemplateSpec,
        values: &BTreeMap<String, ParamValue>,
    ) -> Option<TemplateSpec> {
        let mut out = spec.clone();
        if !self.apply_in_place(&mut out, values) {
            return Some(out);
        }
        let saved_typed_binding = out.typed_param_binding.take();
        let mut diags = Vec::new();
        crate::validate_template("param", &out, &BTreeMap::new(), &mut diags);
        if diags.iter().any(|d| d.severity == crate::Severity::Error) {
            return None;
        }
        out.typed_param_binding = saved_typed_binding;
        Some(out)
    }

    /// Check that every parameter's extreme/enumerated values keep the template valid.
    pub(crate) fn check_range(&self, spec: &TemplateSpec, id: &str) -> Vec<String> {
        let mut out = Vec::new();
        let mut seen: Vec<&str> = Vec::new();
        for site in &self.sites {
            if seen.contains(&site.param.as_str()) {
                continue;
            }
            seen.push(&site.param);
            let Some(p) = spec.params.get(&site.param) else {
                continue;
            };
            let tries: Vec<ParamValue> = match p.kind {
                ParamType::Number => [p.min, p.max]
                    .into_iter()
                    .flatten()
                    .map(ParamValue::Number)
                    .collect(),
                ParamType::Enum => p
                    .options
                    .iter()
                    .map(|o| ParamValue::Text(o.id.clone()))
                    .collect(),
                ParamType::Bool => vec![ParamValue::Bool(true), ParamValue::Bool(false)],
                ParamType::Text | ParamType::Color => Vec::new(),
            };
            for v in tries {
                let values = BTreeMap::from([(site.param.clone(), v.clone())]);
                if self.apply(spec, &values).is_none() {
                    out.push(format!(
                        "templates.{id}: param `{}` = {v:?} makes the template invalid",
                        site.param
                    ));
                }
            }
        }
        out
    }
}

pub fn is_whole_number_param(spec: &ParamSpec) -> bool {
    spec.kind == ParamType::Number && whole_numbers(spec)
}

fn coerce_number(spec: &ParamSpec, value: &ParamValue, integer: bool) -> Option<f64> {
    if spec.kind != ParamType::Number {
        return None;
    }
    let &ParamValue::Number(mut n) = value else {
        return None;
    };
    if let Some(lo) = spec.min {
        n = n.max(lo);
    }
    if let Some(hi) = spec.max {
        n = n.min(hi);
    }
    if !n.is_finite() {
        return None;
    }
    if integer { Some(n.round()) } else { Some(n) }
}

fn coerce_text<'a>(spec: &ParamSpec, value: &'a ParamValue) -> Option<&'a str> {
    match (spec.kind, value) {
        (ParamType::Text | ParamType::Enum | ParamType::Color, ParamValue::Text(t)) => {
            Some(t.as_str())
        }
        _ => None,
    }
}

fn coerce_bool(spec: &ParamSpec, value: &ParamValue) -> Option<bool> {
    match (spec.kind, value) {
        (ParamType::Bool, ParamValue::Bool(b)) => Some(*b),
        _ => None,
    }
}

fn parse_size_spec(spec: &ParamSpec, value: &ParamValue, integer: bool) -> Option<SizeSpec> {
    if let Some(n) = coerce_number(spec, value, integer) {
        return Some(SizeSpec::Px(n as f32));
    }
    let s = coerce_text(spec, value)?.trim();
    match s {
        "auto" => Some(SizeSpec::Auto),
        "fill" => Some(SizeSpec::Fill),
        _ => {
            if let Some(pct) = s
                .strip_suffix('%')
                .and_then(|p| p.trim().parse::<f32>().ok())
            {
                Some(SizeSpec::Percent(pct))
            } else if let Ok(px) = s.strip_suffix("px").unwrap_or(s).trim().parse::<f32>() {
                Some(SizeSpec::Px(px))
            } else {
                None
            }
        }
    }
}

fn parse_axis_align(s: &str) -> Option<AxisAlign> {
    match s.trim() {
        "start" | "flex-start" => Some(AxisAlign::Start),
        "center" => Some(AxisAlign::Center),
        "end" | "flex-end" => Some(AxisAlign::End),
        "stretch" => Some(AxisAlign::Stretch),
        _ => None,
    }
}

fn parse_justify_content(s: &str) -> Option<JustifyContent> {
    match s.trim() {
        "start" | "flex-start" => Some(JustifyContent::Start),
        "center" => Some(JustifyContent::Center),
        "end" | "flex-end" => Some(JustifyContent::End),
        "space_between" | "space-between" => Some(JustifyContent::SpaceBetween),
        "space_around" | "space-around" => Some(JustifyContent::SpaceAround),
        _ => None,
    }
}

fn parse_text_align(s: &str) -> Option<TextAlign> {
    match s.trim() {
        "start" | "left" => Some(TextAlign::Start),
        "center" => Some(TextAlign::Center),
        "end" | "right" => Some(TextAlign::End),
        _ => None,
    }
}

fn parse_image_fit(s: &str) -> Option<ImageFit> {
    match s.trim() {
        "cover" => Some(ImageFit::Cover),
        "contain" => Some(ImageFit::Contain),
        "fill" => Some(ImageFit::Fill),
        _ => None,
    }
}

fn resolve_node_mut<'a>(
    spec: &'a mut TemplateSpec,
    path: &[NodeStep],
) -> Option<&'a mut TemplateNode> {
    let (first, rest) = path.split_first()?;
    let mut current: &mut TemplateNode = match first {
        NodeStep::Root => &mut spec.root,
        NodeStep::ResponsivePortrait => spec.responsive.as_mut()?.portrait.as_mut()?,
        NodeStep::ResponsiveSingleLine => spec.responsive.as_mut()?.single_line.as_mut()?,
        NodeStep::ResponsiveRule(idx) => &mut spec.responsive.as_mut()?.rules.get_mut(*idx)?.root,
        _ => return None,
    };
    for step in rest {
        current = match (step, current) {
            (NodeStep::BoxChild, TemplateNode::Box { child, .. }) => child.as_deref_mut()?,
            (
                NodeStep::Child(idx),
                TemplateNode::Box { children, .. }
                | TemplateNode::Row { children, .. }
                | TemplateNode::Column { children, .. }
                | TemplateNode::Overlay { children, .. }
                | TemplateNode::Marquee { children, .. }
                | TemplateNode::DialogueFrame { children, .. }
                | TemplateNode::DialogueSurface { children, .. }
                | TemplateNode::DialogueContent { children, .. }
                | TemplateNode::LogFrame { children, .. }
                | TemplateNode::LogPanel { children, .. }
                | TemplateNode::LogRow { children, .. }
                | TemplateNode::LogRowSection { children, .. },
            ) => children.get_mut(*idx)?,
            (NodeStep::ListItem, TemplateNode::List { item, .. }) => item.as_mut(),
            (NodeStep::ListEmpty, TemplateNode::List { empty, .. }) => empty.as_deref_mut()?,
            (NodeStep::KitSlot { slot, index }, TemplateNode::KitComponent { slots, .. }) => {
                slots.get_mut(slot)?.get_mut(*index)?
            }
            _ => return None,
        };
    }
    Some(current)
}

fn node_layout_mut(node: &mut TemplateNode) -> &mut crate::NodeLayout {
    match node {
        TemplateNode::Box { layout, .. }
        | TemplateNode::Row { layout, .. }
        | TemplateNode::Column { layout, .. }
        | TemplateNode::Overlay { layout, .. }
        | TemplateNode::Marquee { layout, .. }
        | TemplateNode::Text { layout, .. }
        | TemplateNode::RichText { layout, .. }
        | TemplateNode::Image { layout, .. }
        | TemplateNode::Progress { layout, .. }
        | TemplateNode::Badge { layout, .. }
        | TemplateNode::Divider { layout, .. }
        | TemplateNode::Decor { layout, .. }
        | TemplateNode::Shader { layout, .. }
        | TemplateNode::List { layout, .. }
        | TemplateNode::Component { layout, .. }
        | TemplateNode::KitComponent { layout, .. }
        | TemplateNode::DialogueFrame { layout, .. }
        | TemplateNode::DialogueSurface { layout, .. }
        | TemplateNode::DialogueContent { layout, .. }
        | TemplateNode::DialogueText { layout, .. }
        | TemplateNode::DialogueReply { layout, .. }
        | TemplateNode::DialogueNameplate { layout, .. }
        | TemplateNode::DialoguePortrait { layout, .. }
        | TemplateNode::DialogueDecor { layout, .. }
        | TemplateNode::DialogueShaders { layout, .. }
        | TemplateNode::DialogueTail { layout, .. }
        | TemplateNode::DialogueContinue { layout, .. }
        | TemplateNode::DialogueSweep { layout, .. }
        | TemplateNode::LogFrame { layout, .. }
        | TemplateNode::LogPanel { layout, .. }
        | TemplateNode::LogDecor { layout, .. }
        | TemplateNode::LogTitle { layout, .. }
        | TemplateNode::LogList { layout, .. }
        | TemplateNode::LogRow { layout, .. }
        | TemplateNode::LogRowField { layout, .. }
        | TemplateNode::LogRowSection { layout, .. }
        | TemplateNode::LogSearch { layout, .. } => layout,
    }
}

fn patch_opt<T: PartialEq>(slot: &mut Option<T>, val: Option<T>) -> bool {
    if let Some(v) = val
        && slot.as_ref() != Some(&v)
    {
        *slot = Some(v);
        return true;
    }
    false
}

fn patch_val<T: PartialEq>(slot: &mut T, val: Option<T>) -> bool {
    if let Some(v) = val
        && *slot != v
    {
        *slot = v;
        return true;
    }
    false
}

fn patch_node_field(
    node: &mut TemplateNode,
    field: &ParamField,
    spec: &ParamSpec,
    value: &ParamValue,
    integer: bool,
) -> bool {
    match field {
        ParamField::LayoutWidth => patch_opt(
            &mut node_layout_mut(node).width,
            parse_size_spec(spec, value, integer),
        ),
        ParamField::LayoutHeight => patch_opt(
            &mut node_layout_mut(node).height,
            parse_size_spec(spec, value, integer),
        ),
        ParamField::LayoutMinWidth => patch_opt(
            &mut node_layout_mut(node).min_width,
            coerce_number(spec, value, integer).map(|n| n as f32),
        ),
        ParamField::LayoutMaxWidth => patch_opt(
            &mut node_layout_mut(node).max_width,
            coerce_number(spec, value, integer).map(|n| n as f32),
        ),
        ParamField::LayoutMinHeight => patch_opt(
            &mut node_layout_mut(node).min_height,
            coerce_number(spec, value, integer).map(|n| n as f32),
        ),
        ParamField::LayoutMaxHeight => patch_opt(
            &mut node_layout_mut(node).max_height,
            coerce_number(spec, value, integer).map(|n| n as f32),
        ),
        ParamField::LayoutFlexGrow => patch_opt(
            &mut node_layout_mut(node).flex_grow,
            coerce_number(spec, value, integer).map(|n| n as f32),
        ),
        ParamField::LayoutFlexShrink => patch_opt(
            &mut node_layout_mut(node).flex_shrink,
            coerce_number(spec, value, integer).map(|n| n as f32),
        ),
        ParamField::LayoutOpacity => patch_val(
            &mut node_layout_mut(node).opacity,
            coerce_number(spec, value, integer).map(|n| n as f32),
        ),
        ParamField::LayoutRotate => patch_val(
            &mut node_layout_mut(node).rotate,
            coerce_number(spec, value, integer).map(|n| n as f32),
        ),
        ParamField::LayoutClip => {
            patch_val(&mut node_layout_mut(node).clip, coerce_bool(spec, value))
        }
        ParamField::Gap => {
            let v = coerce_number(spec, value, integer).map(|n| n as f32);
            match node {
                TemplateNode::Row { gap, .. }
                | TemplateNode::Column { gap, .. }
                | TemplateNode::List { gap, .. } => patch_val(gap, v),
                _ => false,
            }
        }
        ParamField::Align => {
            let v = coerce_text(spec, value).and_then(parse_axis_align);
            match node {
                TemplateNode::Row { align, .. } | TemplateNode::Column { align, .. } => {
                    patch_val(align, v)
                }
                _ => false,
            }
        }
        ParamField::Justify => {
            let v = coerce_text(spec, value).and_then(parse_justify_content);
            match node {
                TemplateNode::Row { justify, .. } | TemplateNode::Column { justify, .. } => {
                    patch_val(justify, v)
                }
                _ => false,
            }
        }
        ParamField::Wrap => {
            let v = coerce_bool(spec, value);
            match node {
                TemplateNode::Row { wrap, .. } => patch_val(wrap, v),
                _ => false,
            }
        }
        ParamField::Surface => {
            let v = coerce_text(spec, value).and_then(|s| SurfaceRole::parse(s).ok());
            match node {
                TemplateNode::Box { surface, .. } | TemplateNode::Badge { surface, .. } => {
                    patch_val(surface, v)
                }
                _ => false,
            }
        }
        ParamField::TextSize => {
            let v = coerce_number(spec, value, integer).map(|n| n as f32);
            match node {
                TemplateNode::Text { size, .. } => patch_opt(size, v),
                _ => false,
            }
        }
        ParamField::TextColor => {
            let v = coerce_text(spec, value).and_then(ThemeColor::parse);
            match node {
                TemplateNode::Text { color, .. } => patch_opt(color, v),
                _ => false,
            }
        }
        ParamField::TextAlign => {
            let v = coerce_text(spec, value).and_then(parse_text_align);
            match node {
                TemplateNode::Text { align, .. } => patch_opt(align, v),
                _ => false,
            }
        }
        ParamField::MaxLines => {
            let v = coerce_number(spec, value, true)
                .and_then(|n| (0.0..=255.0).contains(&n).then_some(n as u8));
            match node {
                TemplateNode::Text { max_lines, .. } | TemplateNode::RichText { max_lines, .. } => {
                    patch_opt(max_lines, v)
                }
                _ => false,
            }
        }
        ParamField::Ellipsis => {
            let v = coerce_bool(spec, value);
            match node {
                TemplateNode::Text { ellipsis, .. } => patch_val(ellipsis, v),
                _ => false,
            }
        }
        ParamField::ImageFit => {
            let v = coerce_text(spec, value).and_then(parse_image_fit);
            match node {
                TemplateNode::Image { fit, .. } => patch_val(fit, v),
                _ => false,
            }
        }
        ParamField::ImageRadius => {
            let v = coerce_number(spec, value, integer).map(|n| n as f32);
            match node {
                TemplateNode::Image { radius, .. } => patch_val(radius, v),
                _ => false,
            }
        }
        ParamField::ImageBlur => {
            let v = coerce_number(spec, value, integer).map(|n| n as f32);
            match node {
                TemplateNode::Image { blur, .. } => patch_opt(blur, v),
                _ => false,
            }
        }
        ParamField::ImageTint => {
            let v = coerce_text(spec, value).and_then(ThemeColor::parse);
            match node {
                TemplateNode::Image { tint, .. } => patch_opt(tint, v),
                _ => false,
            }
        }
        ParamField::ProgressMax => {
            let v = coerce_number(spec, value, integer).map(|n| n as f32);
            match node {
                TemplateNode::Progress { max, .. } => patch_val(max, v),
                _ => false,
            }
        }
        ParamField::ProgressThickness => {
            let v = coerce_number(spec, value, integer).map(|n| n as f32);
            match node {
                TemplateNode::Progress { thickness, .. } => patch_val(thickness, v),
                _ => false,
            }
        }
        ParamField::ProgressVariant => {
            let v = coerce_text(spec, value).and_then(|s| match s.trim() {
                "bar" => Some(ProgressVariant::Bar),
                "ring" => Some(ProgressVariant::Ring),
                _ => None,
            });
            match node {
                TemplateNode::Progress { variant, .. } => patch_val(variant, v),
                _ => false,
            }
        }
        ParamField::DividerColor => {
            let v = coerce_text(spec, value).and_then(ThemeColor::parse);
            match node {
                TemplateNode::Divider { color, .. } => patch_val(color, v),
                _ => false,
            }
        }
        ParamField::DividerThickness => {
            let v = coerce_number(spec, value, integer).map(|n| n as f32);
            match node {
                TemplateNode::Divider { thickness, .. } => patch_val(thickness, v),
                _ => false,
            }
        }
        ParamField::DividerVertical => {
            let v = coerce_bool(spec, value);
            match node {
                TemplateNode::Divider { vertical, .. } => patch_val(vertical, v),
                _ => false,
            }
        }
        ParamField::MarqueeSpeed => {
            let v = coerce_number(spec, value, integer).map(|n| n as f32);
            match node {
                TemplateNode::Marquee { speed, .. } => patch_val(speed, v),
                _ => false,
            }
        }
        ParamField::MarqueeReverse => {
            let v = coerce_bool(spec, value);
            match node {
                TemplateNode::Marquee { reverse, .. } => patch_val(reverse, v),
                _ => false,
            }
        }
        ParamField::ListDirection => {
            let v = coerce_text(spec, value).and_then(|s| match s.trim() {
                "column" => Some(ListDirection::Column),
                "row" => Some(ListDirection::Row),
                _ => None,
            });
            match node {
                TemplateNode::List { direction, .. } => patch_val(direction, v),
                _ => false,
            }
        }
        ParamField::ListReverse => {
            let v = coerce_bool(spec, value);
            match node {
                TemplateNode::List { reverse, .. } => patch_val(reverse, v),
                _ => false,
            }
        }
        ParamField::ListMaxItems => {
            let v = coerce_number(spec, value, true)
                .and_then(|n| (0.0..=f64::from(u16::MAX)).contains(&n).then_some(n as u16));
            match node {
                TemplateNode::List { max_items, .. } => patch_opt(max_items, v),
                _ => false,
            }
        }
        ParamField::KitVariant => {
            let v = coerce_text(spec, value).map(str::to_owned);
            match node {
                TemplateNode::KitComponent { variant, .. } => patch_opt(variant, v),
                _ => false,
            }
        }
        ParamField::KitDensity => {
            let v = coerce_text(spec, value).and_then(KitDensity::parse);
            match node {
                TemplateNode::KitComponent { density, .. } => patch_opt(density, v),
                _ => false,
            }
        }
        ParamField::KitProp(key) => {
            let val = if let Some(n) = coerce_number(spec, value, integer) {
                Some(KitPropValue::Number(n))
            } else if let Some(b) = coerce_bool(spec, value) {
                Some(KitPropValue::Bool(b))
            } else {
                coerce_text(spec, value).map(|t| KitPropValue::Text(TextTemplate::from(t)))
            };
            match (node, val) {
                (TemplateNode::KitComponent { props, .. }, Some(new_val))
                    if props.get(key) != Some(&new_val) =>
                {
                    props.insert(key.clone(), new_val);
                    true
                }
                _ => false,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SFC_SRC: &str = r#"<script setup>
defineParams({
  size: { type: "number", default: 24.0, min: 12.0, max: 48.0 },
  gap: { type: "number", default: 4, min: 0, max: 20 },
  align: {
    type: "enum",
    default: "center",
    options: [{ id: "start" }, { id: "center" }, { id: "end" }],
  },
});
</script>
<template>
  <Col :gap="param.gap" :align="param.align">
    <Text :size="param.size">hi</Text>
  </Col>
</template>
"#;

    fn text_node(spec: &TemplateSpec) -> (Option<f32>, String) {
        let crate::TemplateNode::Column {
            children,
            gap,
            align,
            ..
        } = &spec.root
        else {
            panic!("column");
        };
        let crate::TemplateNode::Text { size, .. } = &children[0] else {
            panic!("text");
        };
        (*size, format!("{align:?}:{gap}"))
    }

    #[test]
    fn typed_param_binding_takes_defaults_clamps_and_checks_range() {
        let compiled = crate::vue_sfc::compile_sfc("test.vue", SFC_SRC).unwrap();
        let spec = compiled.spec;
        assert_eq!(text_node(&spec), (Some(24.0), "Center:4".into()));
        let b = spec.typed_param_binding.clone().unwrap();
        let values = BTreeMap::from([
            ("size".to_owned(), ParamValue::Number(99.0)),
            ("gap".to_owned(), ParamValue::Number(7.4)),
            ("align".to_owned(), ParamValue::Text("end".into())),
        ]);
        let out = b.apply(&spec, &values).unwrap();
        assert_eq!(
            text_node(&out),
            (Some(48.0), "End:7".into()),
            "clamped and rounded"
        );
        assert!(b.check_range(&spec, "t").is_empty());
    }
}
