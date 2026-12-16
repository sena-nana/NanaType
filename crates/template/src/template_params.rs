//! Template fields bound to the template's own params.
//!
//! [`TypedParamBinding`] records typed in-memory [`ParamSite`]s produced by the
//! Vue SFC compiler and build-time template precompiler so user param updates
//! patch [`TemplateSpec`] fields directly without TOML re-parsing.

use std::collections::BTreeMap;

use nanatype_model::ParamValue;

use crate::design_system::{SurfaceRole, ThemeColor};
use crate::params::{ParamSpec, ParamType, Resolved};
use crate::style::TextAlign;
use crate::{
    AxisAlign, ImageFit, JustifyContent, KitDensity, KitPropValue, ListDirection, SizeSpec,
    TemplateNode, TemplateNodeKind, TemplateSpec, TextTemplate,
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
    Child(usize),
    ListItem,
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
    ImageTint,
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
        if diags
            .iter()
            .any(|d| d.severity == nanatype_pkg::Severity::Error)
        {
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

fn coerce_f32(spec: &ParamSpec, value: &ParamValue, integer: bool) -> Option<f32> {
    let Resolved::Number(n) = spec.coerce_clamped(value).ok()? else {
        return None;
    };
    Some(if integer { n.round() } else { n })
}

fn coerce_text(spec: &ParamSpec, value: &ParamValue) -> Option<String> {
    match spec.coerce_clamped(value).ok()? {
        Resolved::Text(t) => Some(t),
        Resolved::Enum { id, .. } => Some(id),
        Resolved::Color(c) => Some(c.to_hex()),
        _ => None,
    }
}

fn coerce_bool(spec: &ParamSpec, value: &ParamValue) -> Option<bool> {
    match spec.coerce_clamped(value).ok()? {
        Resolved::Bool(b) => Some(b),
        _ => None,
    }
}

fn coerce_color(spec: &ParamSpec, value: &ParamValue) -> Option<ThemeColor> {
    match spec.coerce_clamped(value).ok()? {
        Resolved::Color(c) => Some(ThemeColor::Rgba(c)),
        Resolved::Text(t) | Resolved::Enum { id: t, .. } => ThemeColor::parse(&t),
        _ => None,
    }
}

fn parse_size_spec(spec: &ParamSpec, value: &ParamValue, integer: bool) -> Option<SizeSpec> {
    if let Some(n) = coerce_f32(spec, value, integer) {
        return Some(SizeSpec::Px(n));
    }
    SizeSpec::parse(&coerce_text(spec, value)?)
}

fn resolve_node_mut<'a>(
    spec: &'a mut TemplateSpec,
    path: &[NodeStep],
) -> Option<&'a mut TemplateNode> {
    let (first, rest) = path.split_first()?;
    let mut current: &mut TemplateNode = match first {
        NodeStep::Root => &mut spec.root,
        _ => return None,
    };
    for step in rest {
        current = match (step, &mut current.kind) {
            (
                NodeStep::Child(idx),
                TemplateNodeKind::Box { children, .. }
                | TemplateNodeKind::Row { children, .. }
                | TemplateNodeKind::Column { children, .. }
                | TemplateNodeKind::Marquee { children, .. },
            ) => children.get_mut(*idx)?,
            (NodeStep::ListItem, TemplateNodeKind::List { item, .. }) => item.as_mut(),
            (
                NodeStep::KitSlot { slot, index },
                TemplateNodeKind::KitComponent { slots, .. }
                | TemplateNodeKind::LegacyHostStage { slots, .. },
            ) => slots.get_mut(slot)?.get_mut(*index)?,
            _ => return None,
        };
    }
    Some(current)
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
            &mut node.layout.width,
            parse_size_spec(spec, value, integer),
        ),
        ParamField::LayoutHeight => patch_opt(
            &mut node.layout.height,
            parse_size_spec(spec, value, integer),
        ),
        ParamField::LayoutMinWidth => {
            patch_opt(&mut node.layout.min_width, coerce_f32(spec, value, integer))
        }
        ParamField::LayoutMaxWidth => {
            patch_opt(&mut node.layout.max_width, coerce_f32(spec, value, integer))
        }
        ParamField::LayoutMinHeight => patch_opt(
            &mut node.layout.min_height,
            coerce_f32(spec, value, integer),
        ),
        ParamField::LayoutMaxHeight => patch_opt(
            &mut node.layout.max_height,
            coerce_f32(spec, value, integer),
        ),
        ParamField::LayoutFlexGrow => {
            patch_opt(&mut node.layout.flex_grow, coerce_f32(spec, value, integer))
        }
        ParamField::LayoutFlexShrink => patch_opt(
            &mut node.layout.flex_shrink,
            coerce_f32(spec, value, integer),
        ),
        ParamField::LayoutOpacity => {
            patch_val(&mut node.layout.opacity, coerce_f32(spec, value, integer))
        }
        ParamField::LayoutRotate => {
            patch_val(&mut node.layout.rotate, coerce_f32(spec, value, integer))
        }
        ParamField::LayoutClip => patch_val(&mut node.layout.clip, coerce_bool(spec, value)),
        ParamField::Gap => {
            let v = coerce_f32(spec, value, integer);
            match &mut node.kind {
                TemplateNodeKind::Row { gap, .. }
                | TemplateNodeKind::Column { gap, .. }
                | TemplateNodeKind::List { gap, .. } => patch_val(gap, v),
                _ => false,
            }
        }
        ParamField::Align => {
            let v = coerce_text(spec, value)
                .as_deref()
                .and_then(AxisAlign::parse);
            match &mut node.kind {
                TemplateNodeKind::Row { align, .. } | TemplateNodeKind::Column { align, .. } => {
                    patch_val(align, v)
                }
                _ => false,
            }
        }
        ParamField::Justify => {
            let v = coerce_text(spec, value)
                .as_deref()
                .and_then(JustifyContent::parse);
            match &mut node.kind {
                TemplateNodeKind::Row { justify, .. }
                | TemplateNodeKind::Column { justify, .. } => patch_val(justify, v),
                _ => false,
            }
        }
        ParamField::Wrap => {
            let v = coerce_bool(spec, value);
            match &mut node.kind {
                TemplateNodeKind::Row { wrap, .. } => patch_val(wrap, v),
                _ => false,
            }
        }
        ParamField::Surface => {
            let v = coerce_text(spec, value)
                .as_deref()
                .and_then(|s| SurfaceRole::parse(s).ok());
            match &mut node.kind {
                TemplateNodeKind::Box { surface, .. } => patch_val(surface, v),
                _ => false,
            }
        }
        ParamField::TextSize => {
            let v = coerce_f32(spec, value, integer);
            match &mut node.kind {
                TemplateNodeKind::Text { size, .. } => patch_opt(size, v),
                _ => false,
            }
        }
        ParamField::TextColor => {
            let v = coerce_color(spec, value);
            match &mut node.kind {
                TemplateNodeKind::Text { color, .. } => patch_opt(color, v),
                _ => false,
            }
        }
        ParamField::TextAlign => {
            let v = coerce_text(spec, value)
                .as_deref()
                .and_then(TextAlign::parse);
            match &mut node.kind {
                TemplateNodeKind::Text { align, .. } => patch_opt(align, v),
                _ => false,
            }
        }
        ParamField::MaxLines => {
            let v = coerce_f32(spec, value, true)
                .and_then(|n| (0.0..=255.0).contains(&n).then_some(n as u8));
            match &mut node.kind {
                TemplateNodeKind::Text { max_lines, .. }
                | TemplateNodeKind::RichText { max_lines, .. } => patch_opt(max_lines, v),
                _ => false,
            }
        }
        ParamField::Ellipsis => {
            let v = coerce_bool(spec, value);
            match &mut node.kind {
                TemplateNodeKind::Text { ellipsis, .. } => patch_val(ellipsis, v),
                _ => false,
            }
        }
        ParamField::ImageFit => {
            let v = coerce_text(spec, value)
                .as_deref()
                .and_then(ImageFit::parse);
            match &mut node.kind {
                TemplateNodeKind::Image { fit, .. } => patch_val(fit, v),
                _ => false,
            }
        }
        ParamField::ImageRadius => {
            let v = coerce_f32(spec, value, integer);
            match &mut node.kind {
                TemplateNodeKind::Image { radius, .. } => patch_val(radius, v),
                _ => false,
            }
        }
        ParamField::ImageTint => {
            let v = coerce_color(spec, value);
            match &mut node.kind {
                TemplateNodeKind::Image { tint, .. } => patch_opt(tint, v),
                _ => false,
            }
        }
        ParamField::MarqueeSpeed => {
            let v = coerce_f32(spec, value, integer);
            match &mut node.kind {
                TemplateNodeKind::Marquee { speed, .. } => patch_val(speed, v),
                _ => false,
            }
        }
        ParamField::MarqueeReverse => {
            let v = coerce_bool(spec, value);
            match &mut node.kind {
                TemplateNodeKind::Marquee { reverse, .. } => patch_val(reverse, v),
                _ => false,
            }
        }
        ParamField::ListDirection => {
            let v = coerce_text(spec, value)
                .as_deref()
                .and_then(ListDirection::parse);
            match &mut node.kind {
                TemplateNodeKind::List { direction, .. } => patch_val(direction, v),
                _ => false,
            }
        }
        ParamField::ListReverse => {
            let v = coerce_bool(spec, value);
            match &mut node.kind {
                TemplateNodeKind::List { reverse, .. } => patch_val(reverse, v),
                _ => false,
            }
        }
        ParamField::ListMaxItems => {
            let v = coerce_f32(spec, value, true)
                .and_then(|n| (0.0..=f32::from(u16::MAX)).contains(&n).then_some(n as u16));
            match &mut node.kind {
                TemplateNodeKind::List { max_items, .. } => patch_opt(max_items, v),
                _ => false,
            }
        }
        ParamField::KitVariant => {
            let v = coerce_text(spec, value);
            match &mut node.kind {
                TemplateNodeKind::KitComponent { variant, .. }
                | TemplateNodeKind::LegacyHostStage { variant, .. } => patch_opt(variant, v),
                _ => false,
            }
        }
        ParamField::KitDensity => {
            let v = coerce_text(spec, value)
                .as_deref()
                .and_then(KitDensity::parse);
            match &mut node.kind {
                TemplateNodeKind::KitComponent { density, .. }
                | TemplateNodeKind::LegacyHostStage { density, .. } => patch_opt(density, v),
                _ => false,
            }
        }
        ParamField::KitProp(key) => {
            let val = if let Some(n) = coerce_f32(spec, value, integer) {
                Some(KitPropValue::Number(f64::from(n)))
            } else if let Some(b) = coerce_bool(spec, value) {
                Some(KitPropValue::Bool(b))
            } else {
                coerce_text(spec, value).map(|t| KitPropValue::Text(TextTemplate::from(t)))
            };
            match (&mut node.kind, val) {
                (
                    TemplateNodeKind::KitComponent { props, .. }
                    | TemplateNodeKind::LegacyHostStage { props, .. },
                    Some(new_val),
                ) if props.get(key) != Some(&new_val) => {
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
        let TemplateNodeKind::Column {
            children,
            gap,
            align,
            ..
        } = &spec.root.kind
        else {
            panic!("column");
        };
        let TemplateNodeKind::Text { size, .. } = &children[0].kind else {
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
