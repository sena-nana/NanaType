//! Vue 3 `<template>` compiler targeting [`TemplateSpec`] / [`TemplateNode`].

use std::collections::BTreeMap;
use std::sync::Arc;

use nanatype_model::ParamValue;

use crate::design_system::{SurfaceRole, TextRole, ThemeColor};
use crate::load::SkinDiagnostic;
use crate::manifest::{DecorLayer, DecorSpec, TextAlign};
use crate::skin_kit::{KitComponent, KitDensity};
use crate::template::DynamicTextureSlot;
use crate::template::{
    AxisAlign, BindingPath, Condition, ConditionLiteral, ImageFit, ImageSource, JustifyContent,
    KitPropValue, ListDirection, MAX_CONDITION_DEPTH, NodeLayout, ProgressVariant,
    RevealBindingMode, SizeSpec, TemplateNode, TemplateSpec, TextTemplate, ValueFormatter,
};
use crate::template::{LogFeed, LogField, LogRows, LogSection, NameplatePlacement};
use crate::template_params::{
    NodeStep, ParamField, ParamSite, TypedParamBinding, is_whole_number_param,
};
use crate::wgsl::{ShaderActive, ShaderEffect};

use super::script::ScriptAnalysis;
use super::sfc::{SfcBlock, SourceMap};
use super::style::{ScopedStyleRule, StyleSheet};

#[derive(Debug, Clone)]
struct RawAttr {
    name: String,
    value: Option<String>,
    offset: usize,
    value_offset: usize,
}

#[derive(Debug, Clone)]
enum RawNode {
    Element {
        tag: String,
        attrs: Vec<RawAttr>,
        children: Vec<RawNode>,
        offset: usize,
    },
    Text {
        text: String,
        offset: usize,
    },
}

#[derive(Debug, Clone)]
struct LoopAlias {
    item_var: String,
    index_var: Option<String>,
}

struct CompileCtx<'a> {
    full_source: &'a str,
    map: &'a SourceMap,
    script: &'a ScriptAnalysis,
    styles: &'a StyleSheet,
    sites: Vec<ParamSite>,
    diags: Vec<SkinDiagnostic>,
}

impl<'a> CompileCtx<'a> {
    fn error(&mut self, offset: usize, field: impl Into<String>, msg: impl Into<String>) {
        self.diags
            .push(self.map.error(self.full_source, offset, field, msg));
    }

    fn record_param_site(
        &mut self,
        path: &[NodeStep],
        field: ParamField,
        param_id: &str,
        offset: usize,
    ) -> Option<ParamValue> {
        let Some(spec) = self.script.params.get(param_id) else {
            self.error(
                offset,
                "template.param",
                format!("undeclared parameter `{param_id}` (declare it in `defineParams(...)`)"),
            );
            return None;
        };
        let Some(def) = spec.default.clone() else {
            self.error(
                offset,
                "template.param",
                format!("parameter `{param_id}` has no default value"),
            );
            return None;
        };
        let integer = is_whole_number_param(spec);
        self.sites.push(ParamSite {
            path: path.to_vec(),
            field,
            param: param_id.to_owned(),
            integer,
        });
        Some(def)
    }
}

/// Compile the `<template>` block into a [`TemplateSpec`], folding `<style scoped>`
/// layout rules, recording typed [`ParamSite`] bindings, and computing static
/// `used_components` / `used_namespaces` / `used_state_keys`.
pub fn compile_template(
    full_source: &str,
    map: &SourceMap,
    block: &SfcBlock,
    script: &ScriptAnalysis,
    styles: &StyleSheet,
) -> Result<TemplateSpec, Vec<SkinDiagnostic>> {
    let mut ctx = CompileCtx {
        full_source,
        map,
        script,
        styles,
        sites: Vec::new(),
        diags: Vec::new(),
    };

    let raw_nodes = parse_html_nodes(&block.content, block.content_offset, &mut ctx);
    if !ctx.diags.is_empty() {
        return Err(ctx.diags);
    }

    let root_path = vec![NodeStep::Root];
    let compiled_roots = compile_sibling_list(&raw_nodes, None, &root_path, false, &mut ctx);

    let root = match compiled_roots.len() {
        0 => {
            ctx.error(block.tag_offset, "template", "`<template>` cannot be empty");
            TemplateNode::Column {
                id: None,
                when: None,
                layout: NodeLayout::default(),
                gap: 0.0,
                align: AxisAlign::Start,
                justify: JustifyContent::Start,
                children: Vec::new(),
            }
        }
        1 => compiled_roots.into_iter().next().unwrap(),
        _ => {
            // Multiple root nodes: re-compile under a Column root so NodeStep paths stay exact.
            ctx.sites.clear();
            let children = compile_sibling_list(&raw_nodes, None, &root_path, true, &mut ctx);
            TemplateNode::Column {
                id: None,
                when: None,
                layout: NodeLayout {
                    width: Some(SizeSpec::Fill),
                    height: Some(SizeSpec::Fill),
                    ..NodeLayout::default()
                },
                gap: 0.0,
                align: AxisAlign::Start,
                justify: JustifyContent::Start,
                children,
            }
        }
    };

    if ctx
        .diags
        .iter()
        .any(|d| d.severity == crate::Severity::Error)
    {
        return Err(ctx.diags);
    }

    let mut spec = TemplateSpec {
        name: script.name.clone(),
        description: script.description.clone(),
        overrides: script.overrides.clone(),
        default_size: script.default_size.unwrap_or([480.0, 140.0]),
        overscan: script.overscan.unwrap_or(12.0),
        supports_vertical: script.supports_vertical.unwrap_or(false),
        fit: script.fit.unwrap_or_default(),
        params: script.params.clone(),
        param_groups: script.param_groups.clone(),
        presets: script.presets.clone(),
        root,
        responsive: None,
        used_components: Vec::new(),
        used_namespaces: Vec::new(),
        used_state_keys: Vec::new(),
        typed_param_binding: (!ctx.sites.is_empty())
            .then(|| Arc::new(TypedParamBinding { sites: ctx.sites })),
    };
    spec.refresh_static_usage();

    let empty_skin_params = BTreeMap::new();
    let mut val_diags = Vec::new();
    crate::validate_template("sfc", &spec, &empty_skin_params, &mut val_diags);
    if val_diags
        .iter()
        .any(|d| d.severity == crate::Severity::Error)
    {
        return Err(val_diags);
    }

    Ok(spec)
}

fn parse_html_nodes(content: &str, base_offset: usize, ctx: &mut CompileCtx<'_>) -> Vec<RawNode> {
    let mut p = HtmlParser {
        src: content,
        bytes: content.as_bytes(),
        pos: 0,
        base: base_offset,
    };
    p.parse_children(None, ctx)
}

struct HtmlParser<'a> {
    src: &'a str,
    bytes: &'a [u8],
    pos: usize,
    base: usize,
}

impl<'a> HtmlParser<'a> {
    fn parse_children(
        &mut self,
        closing_tag: Option<&str>,
        ctx: &mut CompileCtx<'_>,
    ) -> Vec<RawNode> {
        let mut out = Vec::new();
        while self.pos < self.bytes.len() {
            if self.src[self.pos..].starts_with("<!--") {
                match self.src[self.pos + 4..].find("-->") {
                    Some(rel) => {
                        self.pos = self.pos + 4 + rel + 3;
                        continue;
                    }
                    None => {
                        ctx.error(
                            self.base + self.pos,
                            "template",
                            "unclosed HTML comment in `<template>`",
                        );
                        self.pos = self.bytes.len();
                        break;
                    }
                }
            }
            if self.bytes[self.pos] == b'<' {
                if self.src[self.pos..].starts_with("</") {
                    let close_offset = self.base + self.pos;
                    let Some((end_tag, next_pos)) = self.parse_close_tag() else {
                        ctx.error(close_offset, "template", "malformed closing tag");
                        self.pos = self.bytes.len();
                        break;
                    };
                    match closing_tag {
                        Some(expected) if expected == end_tag => {
                            self.pos = next_pos;
                            return out;
                        }
                        Some(expected) => {
                            ctx.error(
                                close_offset,
                                "template",
                                format!("mismatched closing tag `</{end_tag}>`; expected `</{expected}>`"),
                            );
                            self.pos = next_pos;
                            return out;
                        }
                        None => {
                            ctx.error(
                                close_offset,
                                "template",
                                format!("unexpected closing tag `</{end_tag}>`"),
                            );
                            self.pos = next_pos;
                            continue;
                        }
                    }
                }
                let tag_offset = self.base + self.pos;
                let Some((tag, attrs, open_end, self_closing)) = self.parse_open_tag() else {
                    ctx.error(
                        tag_offset,
                        "template",
                        "malformed opening tag in `<template>`",
                    );
                    self.pos = self.bytes.len();
                    break;
                };
                self.pos = open_end;
                let children = if self_closing {
                    Vec::new()
                } else {
                    self.parse_children(Some(&tag), ctx)
                };
                out.push(RawNode::Element {
                    tag,
                    attrs,
                    children,
                    offset: tag_offset,
                });
            } else {
                let text_start = self.pos;
                while self.pos < self.bytes.len() && self.bytes[self.pos] != b'<' {
                    self.pos += 1;
                }
                let text = &self.src[text_start..self.pos];
                if !text.trim().is_empty() {
                    out.push(RawNode::Text {
                        text: text.to_owned(),
                        offset: self.base + text_start,
                    });
                }
            }
        }
        if let Some(expected) = closing_tag {
            ctx.error(
                self.base + self.pos,
                "template",
                format!("unclosed tag `<{expected}>`"),
            );
        }
        out
    }

    fn parse_close_tag(&mut self) -> Option<(String, usize)> {
        let mut i = self.pos + 2;
        while i < self.bytes.len() && self.bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let start = i;
        while i < self.bytes.len()
            && (self.bytes[i].is_ascii_alphanumeric()
                || self.bytes[i] == b'-'
                || self.bytes[i] == b'_')
        {
            i += 1;
        }
        if i == start {
            return None;
        }
        let name = self.src[start..i].to_owned();
        while i < self.bytes.len() && self.bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if self.bytes.get(i) != Some(&b'>') {
            return None;
        }
        Some((name, i + 1))
    }

    fn parse_open_tag(&mut self) -> Option<(String, Vec<RawAttr>, usize, bool)> {
        let mut i = self.pos + 1;
        let name_start = i;
        while i < self.bytes.len()
            && (self.bytes[i].is_ascii_alphanumeric()
                || self.bytes[i] == b'-'
                || self.bytes[i] == b'_')
        {
            i += 1;
        }
        if i == name_start {
            return None;
        }
        let tag = self.src[name_start..i].to_owned();
        let mut attrs = Vec::new();
        loop {
            while i < self.bytes.len() && self.bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if i >= self.bytes.len() {
                return None;
            }
            if self.bytes[i] == b'>' {
                return Some((tag, attrs, i + 1, false));
            }
            if self.src[i..].starts_with("/>") {
                return Some((tag, attrs, i + 2, true));
            }
            let attr_offset = self.base + i;
            let attr_start = i;
            while i < self.bytes.len()
                && !self.bytes[i].is_ascii_whitespace()
                && self.bytes[i] != b'='
                && self.bytes[i] != b'>'
                && !self.src[i..].starts_with("/>")
            {
                i += 1;
            }
            if i == attr_start {
                return None;
            }
            let name = self.src[attr_start..i].to_owned();
            while i < self.bytes.len() && self.bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            let (value, value_offset) = if i < self.bytes.len() && self.bytes[i] == b'=' {
                i += 1;
                while i < self.bytes.len() && self.bytes[i].is_ascii_whitespace() {
                    i += 1;
                }
                if i >= self.bytes.len() {
                    return None;
                }
                if self.bytes[i] == b'"' || self.bytes[i] == b'\'' {
                    let q = self.bytes[i];
                    i += 1;
                    let v_start = i;
                    while i < self.bytes.len() && self.bytes[i] != q {
                        i += 1;
                    }
                    if i >= self.bytes.len() {
                        return None;
                    }
                    let val = self.src[v_start..i].to_owned();
                    i += 1;
                    (Some(val), self.base + v_start)
                } else {
                    let v_start = i;
                    while i < self.bytes.len()
                        && !self.bytes[i].is_ascii_whitespace()
                        && self.bytes[i] != b'>'
                    {
                        i += 1;
                    }
                    (Some(self.src[v_start..i].to_owned()), self.base + v_start)
                }
            } else {
                (None, attr_offset)
            };
            attrs.push(RawAttr {
                name,
                value,
                offset: attr_offset,
                value_offset,
            });
        }
    }
}

fn compile_sibling_list(
    nodes: &[RawNode],
    loop_alias: Option<&LoopAlias>,
    parent_path: &[NodeStep],
    indexed_children: bool,
    ctx: &mut CompileCtx<'_>,
) -> Vec<TemplateNode> {
    let mut out = Vec::new();
    let mut active_if_branches: Vec<Condition> = Vec::new();

    for raw in nodes {
        let mut child_path = parent_path.to_vec();
        if indexed_children {
            child_path.push(NodeStep::Child(out.len()));
        }

        match raw {
            RawNode::Text { text, offset } => {
                active_if_branches.clear();
                let tmpl = parse_mustache_text(text.trim(), loop_alias, *offset, ctx);
                out.push(TemplateNode::Text {
                    id: None,
                    when: None,
                    layout: NodeLayout::default(),
                    text: tmpl,
                    role: TextRole::Body,
                    color: None,
                    size: None,
                    align: None,
                    max_lines: None,
                    ellipsis: false,
                });
            }
            RawNode::Element {
                tag,
                attrs,
                children,
                offset,
            } => {
                let v_if = find_attr(attrs, "v-if");
                let v_else_if = find_attr(attrs, "v-else-if");
                let v_else = find_attr(attrs, "v-else");

                let directive_count = [v_if.is_some(), v_else_if.is_some(), v_else.is_some()]
                    .into_iter()
                    .filter(|b| *b)
                    .count();
                if directive_count > 1 {
                    ctx.error(
                        *offset,
                        "template.directive",
                        "an element cannot combine `v-if`, `v-else-if`, and `v-else`",
                    );
                }

                let when = if let Some(attr) = v_if {
                    let expr = attr.value.as_deref().unwrap_or("");
                    let cond = parse_condition_expr(expr, loop_alias, attr.value_offset, ctx);
                    active_if_branches.clear();
                    if let Some(c) = &cond {
                        active_if_branches.push(c.clone());
                    }
                    cond
                } else if let Some(attr) = v_else_if {
                    if active_if_branches.is_empty() {
                        ctx.error(
                            attr.offset,
                            "template.directive",
                            "`v-else-if` has no preceding `v-if` sibling",
                        );
                        None
                    } else {
                        let expr = attr.value.as_deref().unwrap_or("");
                        let cond = parse_condition_expr(expr, loop_alias, attr.value_offset, ctx);
                        let negated_prev = negate_branches(&active_if_branches);
                        if let Some(c) = cond {
                            active_if_branches.push(c.clone());
                            Some(combine_all(negated_prev, c))
                        } else {
                            None
                        }
                    }
                } else if let Some(attr) = v_else {
                    if active_if_branches.is_empty() {
                        ctx.error(
                            attr.offset,
                            "template.directive",
                            "`v-else` has no preceding `v-if` or `v-else-if` sibling",
                        );
                        None
                    } else {
                        let negated_prev = negate_branches(&active_if_branches);
                        active_if_branches.clear();
                        Some(negated_prev)
                    }
                } else {
                    active_if_branches.clear();
                    None
                };

                // `<template v-if="...">` / `<template v-for="...">` transparent fragment
                if tag == "template" && find_attr(attrs, "v-for").is_none() {
                    if find_slot_name(attrs).is_some() {
                        ctx.error(
                            *offset,
                            "template.slot",
                            "`<template #slot>` is only allowed as a direct child of a `<Nana*>` Skin Kit component",
                        );
                        continue;
                    }
                    let expanded = compile_sibling_list(
                        children,
                        loop_alias,
                        &child_path,
                        children.len() > 1,
                        ctx,
                    );
                    if expanded.len() == 1 {
                        let mut single = expanded.into_iter().next().unwrap();
                        if let Some(w) = when {
                            attach_when(&mut single, w);
                        }
                        out.push(single);
                    } else if !expanded.is_empty() {
                        out.push(TemplateNode::Column {
                            id: None,
                            when,
                            layout: NodeLayout::default(),
                            gap: 0.0,
                            align: AxisAlign::Start,
                            justify: JustifyContent::Start,
                            children: expanded,
                        });
                    }
                    continue;
                }

                let node = compile_element(
                    tag,
                    attrs,
                    children,
                    *offset,
                    when,
                    loop_alias,
                    &child_path,
                    ctx,
                );
                out.push(node);
            }
        }
    }
    out
}

fn negate_branches(branches: &[Condition]) -> Condition {
    if branches.len() == 1 {
        Condition::Not(Box::new(branches[0].clone()))
    } else {
        Condition::Not(Box::new(Condition::Any(branches.to_vec())))
    }
}

fn combine_all(a: Condition, b: Condition) -> Condition {
    match a {
        Condition::All(mut list) => {
            list.push(b);
            Condition::All(list)
        }
        other => Condition::All(vec![other, b]),
    }
}

fn attach_when(node: &mut TemplateNode, cond: Condition) {
    let slot = node.when_mut();
    *slot = Some(match slot.take() {
        Some(existing) => combine_all(cond, existing),
        None => cond,
    });
}

#[allow(clippy::too_many_arguments)]
fn compile_element(
    tag: &str,
    attrs: &[RawAttr],
    children: &[RawNode],
    offset: usize,
    when: Option<Condition>,
    loop_alias: Option<&LoopAlias>,
    node_path: &[NodeStep],
    ctx: &mut CompileCtx<'_>,
) -> TemplateNode {
    // Check for `v-for`
    if let Some(v_for_attr) = find_attr(attrs, "v-for") {
        let Some((alias, list_expr)) = parse_v_for(
            v_for_attr.value.as_deref().unwrap_or(""),
            v_for_attr.value_offset,
            ctx,
        ) else {
            return dummy_column(when);
        };
        let list_path = resolve_binding_path(&list_expr, loop_alias, v_for_attr.value_offset, ctx);
        let key_expr = find_attr(attrs, ":key")
            .or_else(|| find_attr(attrs, "v-bind:key"))
            .map(|a| {
                let raw_key = a.value.as_deref().unwrap_or("").trim();
                if raw_key.is_empty() {
                    ctx.error(
                        a.value_offset,
                        "template.v-for.key",
                        "`:key` expression cannot be empty",
                    );
                }
                rewrite_loop_var(raw_key, Some(&alias))
            });

        let class_attr = find_attr(attrs, "class").and_then(|a| a.value.as_deref());
        let style = ctx.styles.resolve_classes(class_attr);
        let gap = parse_f32_attr(attrs, "gap").or(style.gap).unwrap_or(0.0);
        let direction = find_attr(attrs, "direction")
            .and_then(|a| a.value.as_deref())
            .and_then(|s| match s.trim() {
                "row" => Some(ListDirection::Row),
                "column" | "col" => Some(ListDirection::Column),
                _ => None,
            })
            .unwrap_or(ListDirection::Column);
        let reverse = has_bool_attr(attrs, "reverse");
        let max_items = parse_f32_attr(attrs, "max-items")
            .or_else(|| parse_f32_attr(attrs, "max_items"))
            .and_then(|n| (n >= 0.0 && n <= f32::from(u16::MAX)).then_some(n as u16));

        let mut item_path = node_path.to_vec();
        item_path.push(NodeStep::ListItem);

        // Compile the item element itself without `v-for`/`v-if`/`v-else-if`/`v-else`/`:key`
        let filtered_attrs: Vec<RawAttr> = attrs
            .iter()
            .filter(|a| {
                !matches!(
                    a.name.as_str(),
                    "v-for" | "v-if" | "v-else-if" | "v-else" | ":key" | "v-bind:key"
                )
            })
            .cloned()
            .collect();

        let item_node = if tag == "template" {
            let expanded =
                compile_sibling_list(children, Some(&alias), &item_path, children.len() > 1, ctx);
            if expanded.len() == 1 {
                expanded.into_iter().next().unwrap()
            } else {
                TemplateNode::Column {
                    id: None,
                    when: None,
                    layout: NodeLayout::default(),
                    gap: 0.0,
                    align: AxisAlign::Start,
                    justify: JustifyContent::Start,
                    children: expanded,
                }
            }
        } else {
            compile_concrete_element(
                tag,
                &filtered_attrs,
                children,
                offset,
                None,
                Some(&alias),
                &item_path,
                ctx,
            )
        };

        let mut list_layout = NodeLayout::default();
        if let Some(w) = style.width {
            list_layout.width = Some(w);
        }
        if let Some(h) = style.height {
            list_layout.height = Some(h);
        }
        if let Some(fg) = style.flex_grow {
            list_layout.flex_grow = Some(fg);
        }
        if let Some(clip) = style.clip {
            list_layout.clip = clip;
        }

        return TemplateNode::List {
            id: None,
            when,
            layout: list_layout,
            bind: list_path.unwrap_or_else(|| BindingPath::parse("chat.messages").unwrap()),
            key_expr,
            gap,
            direction,
            reverse,
            max_items,
            item: Box::new(item_node),
            empty: None,
        };
    }

    compile_concrete_element(
        tag, attrs, children, offset, when, loop_alias, node_path, ctx,
    )
}

#[allow(clippy::too_many_arguments)]
fn compile_concrete_element(
    tag: &str,
    attrs: &[RawAttr],
    children: &[RawNode],
    offset: usize,
    when: Option<Condition>,
    loop_alias: Option<&LoopAlias>,
    node_path: &[NodeStep],
    ctx: &mut CompileCtx<'_>,
) -> TemplateNode {
    // Reject unknown `v-*` directives fail-closed
    for a in attrs {
        if a.name.starts_with("v-")
            && !matches!(a.name.as_str(), "v-if" | "v-else-if" | "v-else" | "v-for")
            && !a.name.starts_with("v-bind:")
            && !a.name.starts_with("v-on:")
            && !a.name.starts_with("v-slot:")
        {
            ctx.error(
                a.offset,
                "template.directive",
                format!("unsupported Vue directive `{}`", a.name),
            );
        }
    }

    let id = find_attr(attrs, "id").and_then(|a| a.value.clone());
    let class_attr = find_attr(attrs, "class").and_then(|a| a.value.as_deref());
    let style = ctx.styles.resolve_classes(class_attr);
    let mut layout = NodeLayout::default();
    style.apply_to_layout(&mut layout);
    apply_layout_attrs(attrs, &mut layout, node_path, loop_alias, ctx);

    // 1. Check 14 Skin Kit v1 components
    if let Some(component) = KitComponent::from_tag(tag) {
        return compile_kit_component(
            component, id, when, layout, attrs, children, loop_alias, node_path, ctx,
        );
    }

    // 2. Layout & primitive tags
    let tag_lower = tag.to_ascii_lowercase();
    let effective_tag = if tag_lower == "div" {
        let classes: Vec<&str> = class_attr
            .map(|c| c.split_whitespace().collect())
            .unwrap_or_default();
        if classes.contains(&"row") {
            "row"
        } else if classes.contains(&"overlay") {
            "overlay"
        } else if classes.contains(&"marquee") {
            "marquee"
        } else {
            "col"
        }
    } else {
        tag_lower.as_str()
    };

    match effective_tag {
        "row" => {
            let gap =
                resolve_f32_or_param(attrs, "gap", style.gap, ParamField::Gap, node_path, ctx)
                    .unwrap_or(0.0);
            let align = resolve_align(attrs, &style, node_path, ctx);
            let justify = resolve_justify(attrs, &style, node_path, ctx);
            let wrap = resolve_bool_or_param(attrs, "wrap", ParamField::Wrap, node_path, ctx)
                .unwrap_or(false);
            let compiled_children =
                compile_sibling_list(children, loop_alias, node_path, true, ctx);
            TemplateNode::Row {
                id,
                when,
                layout,
                gap,
                align,
                justify,
                wrap,
                children: compiled_children,
            }
        }
        "col" | "column" => {
            let gap =
                resolve_f32_or_param(attrs, "gap", style.gap, ParamField::Gap, node_path, ctx)
                    .unwrap_or(0.0);
            let align = resolve_align(attrs, &style, node_path, ctx);
            let justify = resolve_justify(attrs, &style, node_path, ctx);
            let compiled_children =
                compile_sibling_list(children, loop_alias, node_path, true, ctx);
            TemplateNode::Column {
                id,
                when,
                layout,
                gap,
                align,
                justify,
                children: compiled_children,
            }
        }
        "box" => {
            let surface = find_attr(attrs, "surface")
                .and_then(|a| a.value.as_deref())
                .and_then(|s| SurfaceRole::parse(s).ok())
                .unwrap_or(SurfaceRole::Primary);
            let compiled_children =
                compile_sibling_list(children, loop_alias, node_path, true, ctx);
            TemplateNode::Box {
                id,
                when,
                layout,
                surface,
                tail: None,
                child: None,
                children: compiled_children,
            }
        }
        "overlay" => {
            let compiled_children =
                compile_sibling_list(children, loop_alias, node_path, true, ctx);
            TemplateNode::Overlay {
                id,
                when,
                layout,
                children: compiled_children,
            }
        }
        "marquee" => {
            let speed = resolve_f32_or_param(
                attrs,
                "speed",
                None,
                ParamField::MarqueeSpeed,
                node_path,
                ctx,
            )
            .unwrap_or(60.0);
            let gap = parse_f32_attr(attrs, "gap").or(style.gap).unwrap_or(48.0);
            let reverse =
                resolve_bool_or_param(attrs, "reverse", ParamField::MarqueeReverse, node_path, ctx)
                    .unwrap_or(false);
            let compiled_children =
                compile_sibling_list(children, loop_alias, node_path, true, ctx);
            TemplateNode::Marquee {
                id,
                when,
                layout,
                speed,
                gap,
                reverse,
                children: compiled_children,
            }
        }
        "spacer" => {
            if layout.flex_grow.is_none() {
                layout.flex_grow = Some(1.0);
            }
            TemplateNode::Box {
                id,
                when,
                layout,
                surface: SurfaceRole::Transparent,
                tail: None,
                child: None,
                children: Vec::new(),
            }
        }
        "text" | "span" | "p" => {
            let text = extract_text_template(attrs, children, loop_alias, offset, ctx);
            let role = find_attr(attrs, "role")
                .and_then(|a| a.value.as_deref())
                .and_then(|s| TextRole::parse(s).ok())
                .unwrap_or(TextRole::Body);
            let color = find_attr(attrs, "color")
                .and_then(|a| a.value.as_deref())
                .and_then(ThemeColor::parse)
                .or_else(|| style.color.map(|c| c.to_theme_color()));
            let size =
                resolve_f32_or_param(attrs, "size", None, ParamField::TextSize, node_path, ctx);
            let align = find_attr(attrs, "align")
                .and_then(|a| a.value.as_deref())
                .and_then(parse_text_align);
            let max_lines = parse_f32_attr(attrs, "max-lines")
                .or_else(|| parse_f32_attr(attrs, "max_lines"))
                .and_then(|n| (0.0..=255.0).contains(&n).then_some(n as u8));
            let ellipsis = has_bool_attr(attrs, "ellipsis");
            TemplateNode::Text {
                id,
                when,
                layout,
                text,
                role,
                color,
                size,
                align,
                max_lines,
                ellipsis,
            }
        }
        "richtext" | "rich-text" => {
            let bind = find_bound_or_static_attr(attrs, "bind")
                .and_then(|a| {
                    resolve_binding_path(
                        a.value.as_deref().unwrap_or(""),
                        loop_alias,
                        a.value_offset,
                        ctx,
                    )
                })
                .unwrap_or_else(|| {
                    ctx.error(
                        offset,
                        "template.richtext",
                        "`<RichText>` requires a `:bind` or `bind` attribute",
                    );
                    BindingPath::parse("dialogue.document").unwrap()
                });
            let role = find_attr(attrs, "role")
                .and_then(|a| a.value.as_deref())
                .and_then(|s| TextRole::parse(s).ok())
                .unwrap_or(TextRole::Body);
            let reveal_mode = find_attr(attrs, "reveal-mode")
                .or_else(|| find_attr(attrs, "reveal_mode"))
                .and_then(|a| a.value.as_deref())
                .and_then(|s| match s {
                    "dialogue" => Some(RevealBindingMode::Dialogue),
                    "lyrics_word_sync" | "lyrics-word-sync" => {
                        Some(RevealBindingMode::LyricsWordSync)
                    }
                    "lyrics_line" | "lyrics-line" => Some(RevealBindingMode::LyricsLine),
                    "instant" => Some(RevealBindingMode::Instant),
                    _ => None,
                })
                .unwrap_or(RevealBindingMode::Dialogue);
            let max_lines = parse_f32_attr(attrs, "max-lines")
                .or_else(|| parse_f32_attr(attrs, "max_lines"))
                .and_then(|n| (0.0..=255.0).contains(&n).then_some(n as u8));
            TemplateNode::RichText {
                id,
                when,
                layout,
                bind,
                role,
                reveal_mode,
                vertical_capable: true,
                max_lines,
            }
        }
        "image" | "img" => {
            let source = if let Some(a) =
                find_bound_attr(attrs, "src").or_else(|| find_bound_attr(attrs, "source"))
            {
                let p = resolve_binding_path(
                    a.value.as_deref().unwrap_or(""),
                    loop_alias,
                    a.value_offset,
                    ctx,
                )
                .unwrap_or_else(|| BindingPath::parse("media.cover").unwrap());
                ImageSource::Bind(p)
            } else if let Some(a) = find_attr(attrs, "src").or_else(|| find_attr(attrs, "source")) {
                let raw = a.value.as_deref().unwrap_or("");
                match ImageSource::parse(raw) {
                    Ok(s) => s,
                    Err(e) => {
                        ctx.error(a.value_offset, "template.image.source", e);
                        ImageSource::Asset("missing.png".into())
                    }
                }
            } else {
                ctx.error(
                    offset,
                    "template.image",
                    "`<Image>` requires `src` / `:src` or `source` / `:source`",
                );
                ImageSource::Asset("missing.png".into())
            };
            let fit = find_attr(attrs, "fit")
                .and_then(|a| a.value.as_deref())
                .and_then(|s| match s {
                    "cover" => Some(ImageFit::Cover),
                    "contain" => Some(ImageFit::Contain),
                    "fill" => Some(ImageFit::Fill),
                    _ => None,
                })
                .unwrap_or(ImageFit::Cover);
            let radius = parse_f32_attr(attrs, "radius")
                .or(style.border_radius)
                .unwrap_or(0.0);
            let fallback = find_attr(attrs, "fallback").and_then(|a| a.value.clone());
            let blur = parse_f32_attr(attrs, "blur");
            let tint = find_attr(attrs, "tint")
                .and_then(|a| a.value.as_deref())
                .and_then(ThemeColor::parse);
            TemplateNode::Image {
                id,
                when,
                layout,
                source,
                fit,
                radius,
                fallback,
                blur,
                tint,
            }
        }
        "progress" => {
            let value = find_bound_or_static_attr(attrs, "value")
                .and_then(|a| {
                    resolve_binding_path(
                        a.value.as_deref().unwrap_or(""),
                        loop_alias,
                        a.value_offset,
                        ctx,
                    )
                })
                .unwrap_or_else(|| {
                    ctx.error(
                        offset,
                        "template.progress",
                        "`<Progress>` requires `:value` or `value`",
                    );
                    BindingPath::parse("media.progress").unwrap()
                });
            let max =
                resolve_f32_or_param(attrs, "max", None, ParamField::ProgressMax, node_path, ctx)
                    .unwrap_or(1.0);
            let max_bind = find_bound_attr(attrs, "max-bind")
                .or_else(|| find_bound_attr(attrs, "max_bind"))
                .or_else(|| find_attr(attrs, "max-bind"))
                .or_else(|| find_attr(attrs, "max_bind"))
                .and_then(|a| {
                    resolve_binding_path(
                        a.value.as_deref().unwrap_or(""),
                        loop_alias,
                        a.value_offset,
                        ctx,
                    )
                });
            let variant = find_attr(attrs, "variant")
                .and_then(|a| a.value.as_deref())
                .and_then(|s| match s {
                    "bar" => Some(ProgressVariant::Bar),
                    "ring" => Some(ProgressVariant::Ring),
                    _ => None,
                })
                .unwrap_or(ProgressVariant::Bar);
            let thickness = resolve_f32_or_param(
                attrs,
                "thickness",
                None,
                ParamField::ProgressThickness,
                node_path,
                ctx,
            )
            .unwrap_or(4.0);
            TemplateNode::Progress {
                id,
                when,
                layout,
                value,
                max,
                max_bind,
                variant,
                track_surface: SurfaceRole::Track,
                fill_surface: SurfaceRole::Fill,
                thickness,
            }
        }
        "badge" => {
            let text = extract_text_template(attrs, children, loop_alias, offset, ctx);
            let surface = find_attr(attrs, "surface")
                .and_then(|a| a.value.as_deref())
                .and_then(|s| SurfaceRole::parse(s).ok())
                .unwrap_or(SurfaceRole::Pill);
            let text_role = find_attr(attrs, "text-role")
                .or_else(|| find_attr(attrs, "role"))
                .and_then(|a| a.value.as_deref())
                .and_then(|s| TextRole::parse(s).ok())
                .unwrap_or(TextRole::Caption);
            TemplateNode::Badge {
                id,
                when,
                layout,
                text,
                surface,
                text_role,
            }
        }
        "divider" => {
            let color = find_attr(attrs, "color")
                .and_then(|a| a.value.as_deref())
                .and_then(ThemeColor::parse)
                .or_else(|| style.color.map(|c| c.to_theme_color()))
                .unwrap_or(ThemeColor::Legacy(crate::ColorRole::Border));
            let thickness = resolve_f32_or_param(
                attrs,
                "thickness",
                None,
                ParamField::DividerThickness,
                node_path,
                ctx,
            )
            .unwrap_or(1.0);
            let vertical = has_bool_attr(attrs, "vertical");
            TemplateNode::Divider {
                id,
                when,
                layout,
                color,
                thickness,
                vertical,
            }
        }
        "decor" => {
            // The ornament's own keys, as a skin writes them under `[[dialogue.decor]]`.
            match attrs_spec::<DecorSpec>(attrs) {
                Ok(spec) => TemplateNode::Decor {
                    id,
                    when,
                    layout,
                    spec,
                },
                Err(e) => {
                    ctx.error(offset, "template.decor", format!("`<Decor>`: {e}"));
                    dummy_column(when)
                }
            }
        }
        "shader" => {
            let effect = match attrs_spec::<ShaderEffect>(attrs) {
                Ok(effect) => effect,
                Err(e) => {
                    ctx.error(offset, "template.shader", format!("`<Shader>`: {e}"));
                    return dummy_column(when);
                }
            };
            // `:texture0="media.cover"` feeds a bound picture to that slot.
            let mut dynamic_textures = Vec::new();
            for a in attrs {
                let name = a
                    .name
                    .strip_prefix(':')
                    .or_else(|| a.name.strip_prefix("v-bind:"));
                let Some(slot) = name.and_then(|n| n.strip_prefix("texture")) else {
                    continue;
                };
                let raw = a.value.as_deref().unwrap_or("").trim();
                match (
                    slot.parse::<u8>(),
                    resolve_binding_path(raw, loop_alias, a.value_offset, ctx),
                ) {
                    (Ok(slot @ 0..=1), Some(bind)) => {
                        dynamic_textures.push(DynamicTextureSlot { slot, bind })
                    }
                    (Ok(0..=1), None) => {}
                    _ => ctx.error(
                        a.offset,
                        "template.shader",
                        "a texture slot is `:texture0` or `:texture1`",
                    ),
                }
            }
            let mut active = Vec::new();
            if let Some(a) = find_attr(attrs, "active") {
                for word in a
                    .value
                    .as_deref()
                    .unwrap_or("")
                    .split(',')
                    .map(str::trim)
                    .filter(|w| !w.is_empty())
                {
                    match ShaderActive::try_from(word.to_owned()) {
                        Ok(v) => active.push(v),
                        Err(e) => {
                            ctx.error(a.value_offset, "template.shader", format!("`active`: {e}"))
                        }
                    }
                }
            }
            TemplateNode::Shader {
                id,
                when,
                layout,
                effect,
                dynamic_textures,
                active,
            }
        }
        "component" => {
            let text = |name: &str| {
                find_attr(attrs, name)
                    .and_then(|a| a.value.clone())
                    .filter(|v| !v.is_empty())
            };
            match (text("plugin"), text("name")) {
                (Some(plugin), Some(component)) => {
                    let mut props = BTreeMap::new();
                    for a in attrs {
                        let Some(bound_name) = a
                            .name
                            .strip_prefix(':')
                            .or_else(|| a.name.strip_prefix("v-bind:"))
                        else {
                            continue;
                        };
                        if matches!(
                            bound_name,
                            "key"
                                | "width"
                                | "height"
                                | "min-width"
                                | "max-width"
                                | "min-height"
                                | "max-height"
                                | "flex-grow"
                                | "flex-shrink"
                                | "opacity"
                                | "rotate"
                                | "clip"
                        ) {
                            continue;
                        }
                        let raw = a.value.as_deref().unwrap_or("").trim();
                        if let Some(bind) =
                            resolve_binding_path(raw, loop_alias, a.value_offset, ctx)
                        {
                            props.insert(normalize_prop_key(bound_name), bind);
                        }
                    }
                    TemplateNode::Component {
                        id,
                        when,
                        layout,
                        plugin,
                        component,
                        props,
                    }
                }
                _ => {
                    ctx.error(
                        offset,
                        "template.component",
                        "`<Component>` needs `plugin` and `name`",
                    );
                    dummy_column(when)
                }
            }
        }
        part if part_tag(part).is_some() => compile_part(
            part_tag(part).unwrap(),
            id,
            when,
            layout,
            attrs,
            children,
            offset,
            loop_alias,
            node_path,
            ctx,
        ),
        other => {
            ctx.error(
                offset,
                "template.tag",
                format!(
                    "unsupported tag `<{tag}>` (`{other}`); use a `<Nana*>` Skin Kit component or layout primitive (`Row`, `Col`, `Box`, `Text`, `RichText`, `Image`, `Progress`, `Badge`, `Divider`, `Spacer`, `Overlay`, `Marquee`, `div`) or a dialogue / log part (`DialogueFrame`, `LogFrame`, …)"
                ),
            );
            dummy_column(when)
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn compile_kit_component(
    component: KitComponent,
    id: Option<String>,
    when: Option<Condition>,
    layout: NodeLayout,
    attrs: &[RawAttr],
    children: &[RawNode],
    loop_alias: Option<&LoopAlias>,
    node_path: &[NodeStep],
    ctx: &mut CompileCtx<'_>,
) -> TemplateNode {
    let mut variant = find_attr(attrs, "variant").and_then(|a| a.value.clone());
    if let Some(a) = find_bound_attr(attrs, "variant") {
        let raw = a.value.as_deref().unwrap_or("").trim();
        if let Some(param_id) = raw.strip_prefix("param.") {
            if let Some(ParamValue::Text(def)) =
                ctx.record_param_site(node_path, ParamField::KitVariant, param_id, a.value_offset)
            {
                variant = Some(def);
            }
        } else {
            let unquoted = strip_quotes(raw);
            if !unquoted.is_empty() {
                variant = Some(unquoted.to_owned());
            }
        }
    }

    let mut density = find_attr(attrs, "density").and_then(|a| {
        let raw = a.value.as_deref().unwrap_or("");
        match KitDensity::parse(raw) {
            Some(d) => Some(d),
            None => {
                ctx.error(
                    a.value_offset,
                    "template.kit.density",
                    format!("invalid `density` `{raw}`; expected `compact`, `normal`, or `roomy`"),
                );
                None
            }
        }
    });
    if let Some(a) = find_bound_attr(attrs, "density") {
        let raw = a.value.as_deref().unwrap_or("").trim();
        if let Some(param_id) = raw.strip_prefix("param.") {
            if let Some(ParamValue::Text(def)) =
                ctx.record_param_site(node_path, ParamField::KitDensity, param_id, a.value_offset)
            {
                density = KitDensity::parse(&def);
            }
        } else if let Some(d) = KitDensity::parse(strip_quotes(raw)) {
            density = Some(d);
        }
    }

    let mut props = BTreeMap::new();
    let mut actions = BTreeMap::new();

    for a in attrs {
        if let Some(ev) = a
            .name
            .strip_prefix('@')
            .or_else(|| a.name.strip_prefix("v-on:"))
        {
            let handler = a.value.as_deref().unwrap_or("").trim();
            if handler.is_empty() {
                ctx.error(
                    a.offset,
                    "template.action",
                    format!("event handler `@{ev}` cannot be empty"),
                );
            } else {
                actions.insert(ev.to_owned(), handler.to_owned());
            }
            continue;
        }
        if let Some(bound_name) = a
            .name
            .strip_prefix(':')
            .or_else(|| a.name.strip_prefix("v-bind:"))
        {
            if matches!(
                bound_name,
                "key"
                    | "variant"
                    | "density"
                    | "width"
                    | "height"
                    | "min-width"
                    | "max-width"
                    | "min-height"
                    | "max-height"
                    | "flex-grow"
                    | "flex-shrink"
                    | "opacity"
                    | "rotate"
                    | "clip"
            ) {
                continue;
            }
            let raw = a.value.as_deref().unwrap_or("").trim();
            let val =
                parse_kit_bound_prop(bound_name, raw, a.value_offset, loop_alias, node_path, ctx);
            props.insert(normalize_prop_key(bound_name), val);
            continue;
        }
        if matches!(
            a.name.as_str(),
            "id" | "class"
                | "variant"
                | "density"
                | "v-if"
                | "v-else-if"
                | "v-else"
                | "v-for"
                | "width"
                | "height"
                | "min-width"
                | "max-width"
                | "min-height"
                | "max-height"
                | "flex-grow"
                | "flex-shrink"
                | "opacity"
                | "rotate"
                | "clip"
        ) {
            continue;
        }
        let prop_key = normalize_prop_key(&a.name);
        let prop_val = match &a.value {
            None => KitPropValue::Bool(true),
            Some(s) => KitPropValue::Text(TextTemplate::from(s.as_str())),
        };
        props.insert(prop_key, prop_val);
    }

    // Partition children into named slots (`<template #name>` or `<slot name="...">`) vs `"default"`
    let mut slots: BTreeMap<String, Vec<TemplateNode>> = BTreeMap::new();
    let mut default_raw = Vec::new();

    for child in children {
        if let RawNode::Element {
            tag,
            attrs: child_attrs,
            children: slot_children,
            offset: child_offset,
        } = child
        {
            if tag == "template"
                && let Some(slot_name) = find_slot_name(child_attrs)
            {
                let slot_path = node_path.to_vec();
                // Compile under a placeholder index and re-evaluate per item if needed:
                // Actually each child inside slots[slot_name] has NodeStep::KitSlot { slot, index }.
                let entry = slots.entry(slot_name.clone()).or_default();
                let start_idx = entry.len();
                let compiled = compile_slot_children(
                    slot_children,
                    loop_alias,
                    &slot_path,
                    &slot_name,
                    start_idx,
                    ctx,
                );
                entry.extend(compiled);
                continue;
            }
            if tag == "slot" {
                let slot_name = find_attr(child_attrs, "name")
                    .and_then(|a| a.value.clone())
                    .unwrap_or_else(|| "default".into());
                if !slot_children.is_empty() {
                    let slot_path = node_path.to_vec();
                    let entry = slots.entry(slot_name.clone()).or_default();
                    let start_idx = entry.len();
                    let compiled = compile_slot_children(
                        slot_children,
                        loop_alias,
                        &slot_path,
                        &slot_name,
                        start_idx,
                        ctx,
                    );
                    entry.extend(compiled);
                } else {
                    ctx.error(
                        *child_offset,
                        "template.slot",
                        "`<slot>` placeholder inside a `<Nana*>` component must have a `name` and fallback content or use `<template #slotName>`",
                    );
                }
                continue;
            }
        }
        default_raw.push(child.clone());
    }

    if !default_raw.is_empty() {
        let slot_path = node_path.to_vec();
        let entry = slots.entry("default".into()).or_default();
        let start_idx = entry.len();
        let compiled = compile_slot_children(
            &default_raw,
            loop_alias,
            &slot_path,
            "default",
            start_idx,
            ctx,
        );
        entry.extend(compiled);
    }

    TemplateNode::KitComponent {
        id,
        when,
        layout,
        component,
        variant,
        density,
        props,
        slots,
        actions,
    }
}

fn compile_slot_children(
    nodes: &[RawNode],
    loop_alias: Option<&LoopAlias>,
    parent_path: &[NodeStep],
    slot_name: &str,
    _start_idx: usize,
    ctx: &mut CompileCtx<'_>,
) -> Vec<TemplateNode> {
    // Compile siblings with KitSlot path tracking
    // Use parent_path with placeholder; compile_sibling_list uses Child(i), whereas for KitSlot
    // we want NodeStep::KitSlot { slot, index }. We can record sites against KitSlot cleanly by
    // passing a path that swaps Child -> KitSlot or handling each node with its exact slot index.
    let before_len = ctx.sites.len();
    let base_depth = parent_path.len();
    let compiled = compile_sibling_list(nodes, loop_alias, parent_path, true, ctx);
    for site in &mut ctx.sites[before_len..] {
        if let Some(NodeStep::Child(idx)) = site.path.get(base_depth).cloned() {
            site.path[base_depth] = NodeStep::KitSlot {
                slot: slot_name.to_owned(),
                index: idx,
            };
        }
    }
    compiled
}

fn parse_kit_bound_prop(
    prop_name: &str,
    raw: &str,
    offset: usize,
    loop_alias: Option<&LoopAlias>,
    node_path: &[NodeStep],
    ctx: &mut CompileCtx<'_>,
) -> KitPropValue {
    if raw == "true" {
        return KitPropValue::Bool(true);
    }
    if raw == "false" {
        return KitPropValue::Bool(false);
    }
    if let Ok(n) = raw.parse::<f64>()
        && n.is_finite()
    {
        return KitPropValue::Number(n);
    }
    if (raw.starts_with('\'') && raw.ends_with('\''))
        || (raw.starts_with('"') && raw.ends_with('"'))
    {
        return KitPropValue::Text(TextTemplate::from(strip_quotes(raw)));
    }
    if let Some(param_id) = raw.strip_prefix("param.") {
        let key = normalize_prop_key(prop_name);
        if let Some(def) =
            ctx.record_param_site(node_path, ParamField::KitProp(key), param_id, offset)
        {
            return match def {
                ParamValue::Bool(b) => KitPropValue::Bool(b),
                ParamValue::Number(n) => KitPropValue::Number(n),
                ParamValue::Text(t) => KitPropValue::Text(TextTemplate::from(t.as_str())),
            };
        }
    }
    let rewritten = rewrite_loop_var(raw, loop_alias);
    match BindingPath::parse(&rewritten) {
        Ok(bp) => KitPropValue::Bind(bp),
        Err(e) => {
            ctx.error(offset, format!("template.prop.{prop_name}"), e);
            KitPropValue::Text(TextTemplate::from(raw))
        }
    }
}

fn normalize_prop_key(raw: &str) -> String {
    raw.trim().replace('-', "_")
}

fn strip_quotes(raw: &str) -> &str {
    raw.strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .or_else(|| raw.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')))
        .unwrap_or(raw)
}

fn find_slot_name(attrs: &[RawAttr]) -> Option<String> {
    for a in attrs {
        if let Some(name) = a.name.strip_prefix('#') {
            return Some(if name.is_empty() {
                "default".into()
            } else {
                name.to_owned()
            });
        }
        if let Some(name) = a.name.strip_prefix("v-slot:") {
            return Some(if name.is_empty() {
                "default".into()
            } else {
                name.to_owned()
            });
        }
        if a.name == "v-slot" {
            return Some("default".into());
        }
    }
    None
}

fn apply_layout_attrs(
    attrs: &[RawAttr],
    layout: &mut NodeLayout,
    node_path: &[NodeStep],
    loop_alias: Option<&LoopAlias>,
    ctx: &mut CompileCtx<'_>,
) {
    let _ = loop_alias;
    if let Some(w) = resolve_size_attr(attrs, "width", ParamField::LayoutWidth, node_path, ctx) {
        layout.width = Some(w);
    }
    if let Some(h) = resolve_size_attr(attrs, "height", ParamField::LayoutHeight, node_path, ctx) {
        layout.height = Some(h);
    }
    if let Some(v) = resolve_f32_or_param(
        attrs,
        "min-width",
        None,
        ParamField::LayoutMinWidth,
        node_path,
        ctx,
    ) {
        layout.min_width = Some(v);
    }
    if let Some(v) = resolve_f32_or_param(
        attrs,
        "max-width",
        None,
        ParamField::LayoutMaxWidth,
        node_path,
        ctx,
    ) {
        layout.max_width = Some(v);
    }
    if let Some(v) = resolve_f32_or_param(
        attrs,
        "min-height",
        None,
        ParamField::LayoutMinHeight,
        node_path,
        ctx,
    ) {
        layout.min_height = Some(v);
    }
    if let Some(v) = resolve_f32_or_param(
        attrs,
        "max-height",
        None,
        ParamField::LayoutMaxHeight,
        node_path,
        ctx,
    ) {
        layout.max_height = Some(v);
    }
    if let Some(v) = resolve_f32_or_param(
        attrs,
        "flex-grow",
        None,
        ParamField::LayoutFlexGrow,
        node_path,
        ctx,
    ) {
        layout.flex_grow = Some(v);
    }
    if let Some(v) = resolve_f32_or_param(
        attrs,
        "flex-shrink",
        None,
        ParamField::LayoutFlexShrink,
        node_path,
        ctx,
    ) {
        layout.flex_shrink = Some(v);
    }
    if let Some(v) = resolve_f32_or_param(
        attrs,
        "opacity",
        None,
        ParamField::LayoutOpacity,
        node_path,
        ctx,
    ) {
        layout.opacity = v;
    }
    if let Some(v) = resolve_f32_or_param(
        attrs,
        "rotate",
        None,
        ParamField::LayoutRotate,
        node_path,
        ctx,
    ) {
        layout.rotate = v;
    }
    if let Some(c) = resolve_bool_or_param(attrs, "clip", ParamField::LayoutClip, node_path, ctx) {
        layout.clip = c;
    }
}

fn resolve_size_attr(
    attrs: &[RawAttr],
    name: &str,
    field: ParamField,
    node_path: &[NodeStep],
    ctx: &mut CompileCtx<'_>,
) -> Option<SizeSpec> {
    if let Some(a) = find_bound_attr(attrs, name) {
        let raw = a.value.as_deref().unwrap_or("").trim();
        if let Some(param_id) = raw.strip_prefix("param.") {
            if let Some(def) = ctx.record_param_site(node_path, field, param_id, a.value_offset) {
                return match def {
                    ParamValue::Number(n) => Some(SizeSpec::Px(n as f32)),
                    ParamValue::Text(s) => parse_size_str(&s),
                    ParamValue::Bool(_) => None,
                };
            }
        } else if let Ok(n) = raw.parse::<f32>() {
            return Some(SizeSpec::Px(n));
        } else if let Some(s) = parse_size_str(strip_quotes(raw)) {
            return Some(s);
        }
    }
    find_attr(attrs, name)
        .and_then(|a| a.value.as_deref())
        .and_then(parse_size_str)
}

fn parse_size_str(raw: &str) -> Option<SizeSpec> {
    let t = raw.trim();
    match t {
        "auto" => Some(SizeSpec::Auto),
        "fill" => Some(SizeSpec::Fill),
        _ if t.ends_with('%') => t
            .strip_suffix('%')?
            .trim()
            .parse::<f32>()
            .ok()
            .map(SizeSpec::Percent),
        _ => t
            .strip_suffix("px")
            .unwrap_or(t)
            .trim()
            .parse::<f32>()
            .ok()
            .map(SizeSpec::Px),
    }
}

fn resolve_f32_or_param(
    attrs: &[RawAttr],
    name: &str,
    fallback: Option<f32>,
    field: ParamField,
    node_path: &[NodeStep],
    ctx: &mut CompileCtx<'_>,
) -> Option<f32> {
    let snake = name.replace('-', "_");
    if let Some(a) = find_bound_attr(attrs, name).or_else(|| find_bound_attr(attrs, &snake)) {
        let raw = a.value.as_deref().unwrap_or("").trim();
        if let Some(param_id) = raw.strip_prefix("param.") {
            if let Some(ParamValue::Number(n)) =
                ctx.record_param_site(node_path, field, param_id, a.value_offset)
            {
                return Some(n as f32);
            }
        } else if let Ok(n) = raw.parse::<f32>() {
            return Some(n);
        }
    }
    parse_f32_attr(attrs, name)
        .or_else(|| parse_f32_attr(attrs, &snake))
        .or(fallback)
}

fn resolve_bool_or_param(
    attrs: &[RawAttr],
    name: &str,
    field: ParamField,
    node_path: &[NodeStep],
    ctx: &mut CompileCtx<'_>,
) -> Option<bool> {
    if let Some(a) = find_bound_attr(attrs, name) {
        let raw = a.value.as_deref().unwrap_or("").trim();
        if let Some(param_id) = raw.strip_prefix("param.") {
            if let Some(ParamValue::Bool(b)) =
                ctx.record_param_site(node_path, field, param_id, a.value_offset)
            {
                return Some(b);
            }
        } else if raw == "true" {
            return Some(true);
        } else if raw == "false" {
            return Some(false);
        }
    }
    if has_bool_attr(attrs, name) {
        Some(true)
    } else {
        None
    }
}

fn resolve_align(
    attrs: &[RawAttr],
    style: &ScopedStyleRule,
    node_path: &[NodeStep],
    ctx: &mut CompileCtx<'_>,
) -> AxisAlign {
    if let Some(a) = find_bound_attr(attrs, "align") {
        let raw = a.value.as_deref().unwrap_or("").trim();
        if let Some(param_id) = raw.strip_prefix("param.")
            && let Some(ParamValue::Text(t)) =
                ctx.record_param_site(node_path, ParamField::Align, param_id, a.value_offset)
            && let Some(al) = parse_axis_align(&t)
        {
            return al;
        }
    }
    find_attr(attrs, "align")
        .and_then(|a| a.value.as_deref())
        .and_then(parse_axis_align)
        .or(style.align_items)
        .unwrap_or(AxisAlign::Start)
}

fn resolve_justify(
    attrs: &[RawAttr],
    style: &ScopedStyleRule,
    node_path: &[NodeStep],
    ctx: &mut CompileCtx<'_>,
) -> JustifyContent {
    if let Some(a) = find_bound_attr(attrs, "justify") {
        let raw = a.value.as_deref().unwrap_or("").trim();
        if let Some(param_id) = raw.strip_prefix("param.")
            && let Some(ParamValue::Text(t)) =
                ctx.record_param_site(node_path, ParamField::Justify, param_id, a.value_offset)
            && let Some(j) = parse_justify_content(&t)
        {
            return j;
        }
    }
    find_attr(attrs, "justify")
        .and_then(|a| a.value.as_deref())
        .and_then(parse_justify_content)
        .or(style.justify_content)
        .unwrap_or(JustifyContent::Start)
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

fn find_attr<'a>(attrs: &'a [RawAttr], name: &str) -> Option<&'a RawAttr> {
    attrs.iter().find(|a| a.name == name)
}

fn find_bound_attr<'a>(attrs: &'a [RawAttr], name: &str) -> Option<&'a RawAttr> {
    attrs.iter().find(|a| {
        a.name.strip_prefix(':') == Some(name) || a.name.strip_prefix("v-bind:") == Some(name)
    })
}

fn find_bound_or_static_attr<'a>(attrs: &'a [RawAttr], name: &str) -> Option<&'a RawAttr> {
    find_bound_attr(attrs, name).or_else(|| find_attr(attrs, name))
}

fn parse_f32_attr(attrs: &[RawAttr], name: &str) -> Option<f32> {
    let raw = find_attr(attrs, name)?.value.as_deref()?;
    raw.trim()
        .strip_suffix("px")
        .unwrap_or(raw.trim())
        .parse()
        .ok()
}

fn has_bool_attr(attrs: &[RawAttr], name: &str) -> bool {
    find_attr(attrs, name).is_some_and(|a| match a.value.as_deref() {
        None => true,
        Some(v) => v.trim().is_empty() || v.trim() == "true",
    })
}

fn extract_text_template(
    attrs: &[RawAttr],
    children: &[RawNode],
    loop_alias: Option<&LoopAlias>,
    offset: usize,
    ctx: &mut CompileCtx<'_>,
) -> TextTemplate {
    if let Some(a) = find_bound_attr(attrs, "text") {
        let raw = a.value.as_deref().unwrap_or("").trim();
        let rewritten = rewrite_loop_var(raw, loop_alias);
        return match BindingPath::parse(&rewritten) {
            Ok(bp) => TextTemplate(format!("{{{}}}", bp.as_str())),
            Err(e) => {
                ctx.error(a.value_offset, "template.text", e);
                TextTemplate::default()
            }
        };
    }
    if let Some(a) = find_attr(attrs, "text") {
        let raw = a.value.as_deref().unwrap_or("");
        return parse_mustache_text(raw, loop_alias, a.value_offset, ctx);
    }
    let mut combined = String::new();
    let mut first_offset = offset;
    for child in children {
        if let RawNode::Text {
            text,
            offset: t_off,
        } = child
        {
            if combined.is_empty() {
                first_offset = *t_off;
            }
            combined.push_str(text);
        }
    }
    let normalized = combined.split_whitespace().collect::<Vec<_>>().join(" ");
    parse_mustache_text(&normalized, loop_alias, first_offset, ctx)
}

/// Convert Vue mustache `{{ expr }}` and `{{ expr | fmt }}` into [`TextTemplate`] syntax `{expr}` / `{expr|fmt}`.
fn parse_mustache_text(
    raw: &str,
    loop_alias: Option<&LoopAlias>,
    base_offset: usize,
    ctx: &mut CompileCtx<'_>,
) -> TextTemplate {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    let mut consumed = 0usize;

    while let Some(rel) = rest.find("{{") {
        let prefix = &rest[..rel];
        push_escaped_braces(&mut out, prefix);
        consumed += rel + 2;
        let after_open = &rest[rel + 2..];
        let Some(close_rel) = after_open.find("}}") else {
            ctx.error(
                base_offset + consumed.saturating_sub(2),
                "template.mustache",
                "unclosed `{{` mustache interpolation",
            );
            break;
        };
        let expr_raw = after_open[..close_rel].trim();
        let expr_offset = base_offset + consumed;
        let (path_raw, fmt_raw) = match expr_raw.split_once('|') {
            Some((p, f)) => (p.trim(), Some(f.trim())),
            None => (expr_raw, None),
        };
        let rewritten = rewrite_loop_var(path_raw, loop_alias);
        if let Err(e) = BindingPath::parse(&rewritten) {
            ctx.error(expr_offset, "template.mustache", e);
        } else if let Some(fmt) = fmt_raw {
            if let Err(e) = ValueFormatter::parse(fmt) {
                ctx.error(expr_offset, "template.mustache", e);
            } else {
                out.push('{');
                out.push_str(&rewritten);
                out.push('|');
                out.push_str(fmt);
                out.push('}');
            }
        } else {
            out.push('{');
            out.push_str(&rewritten);
            out.push('}');
        }
        consumed += close_rel + 2;
        rest = &after_open[close_rel + 2..];
    }
    push_escaped_braces(&mut out, rest);
    TextTemplate(out)
}

fn push_escaped_braces(out: &mut String, text: &str) {
    for ch in text.chars() {
        match ch {
            '{' => out.push_str("{{"),
            '}' => out.push_str("}}"),
            _ => out.push(ch),
        }
    }
}

fn parse_v_for(raw: &str, offset: usize, ctx: &mut CompileCtx<'_>) -> Option<(LoopAlias, String)> {
    let trimmed = raw.trim();
    let (lhs, rhs) = trimmed
        .split_once(" in ")
        .or_else(|| trimmed.split_once(" of "))
        .or_else(|| {
            ctx.error(
                offset,
                "template.v-for",
                format!("invalid `v-for` syntax `{trimmed}`; expected `item in list` or `(item, idx) in list`"),
            );
            None
        })?;
    let lhs = lhs.trim();
    let list_expr = rhs.trim().to_owned();
    let (item_var, index_var) =
        if let Some(inner) = lhs.strip_prefix('(').and_then(|s| s.strip_suffix(')')) {
            let mut parts = inner.split(',').map(str::trim);
            let item = parts.next().unwrap_or("").to_owned();
            let idx = parts.next().map(str::to_owned);
            (item, idx)
        } else {
            (lhs.to_owned(), None)
        };
    if item_var.is_empty() || list_expr.is_empty() {
        ctx.error(
            offset,
            "template.v-for",
            "invalid `v-for` alias or list expression",
        );
        return None;
    }
    Some((
        LoopAlias {
            item_var,
            index_var,
        },
        list_expr,
    ))
}

fn rewrite_loop_var(expr: &str, loop_alias: Option<&LoopAlias>) -> String {
    let trimmed = expr.trim();
    let Some(alias) = loop_alias else {
        return trimmed.to_owned();
    };
    if alias.item_var != "item" {
        if let Some(rest) = trimmed.strip_prefix(&format!("{}.", alias.item_var)) {
            return format!("item.{rest}");
        }
        if trimmed == alias.item_var {
            return "item.text".into();
        }
    }
    if let Some(idx) = &alias.index_var
        && trimmed == idx
    {
        return "item.index".into();
    }
    trimmed.to_owned()
}

fn resolve_binding_path(
    raw: &str,
    loop_alias: Option<&LoopAlias>,
    offset: usize,
    ctx: &mut CompileCtx<'_>,
) -> Option<BindingPath> {
    let rewritten = rewrite_loop_var(raw, loop_alias);
    match BindingPath::parse(&rewritten) {
        Ok(bp) => Some(bp),
        Err(e) => {
            ctx.error(offset, "template.binding", e);
            None
        }
    }
}

fn parse_condition_expr(
    raw: &str,
    loop_alias: Option<&LoopAlias>,
    offset: usize,
    ctx: &mut CompileCtx<'_>,
) -> Option<Condition> {
    let mut p = CondParser {
        src: raw,
        bytes: raw.as_bytes(),
        pos: 0,
        offset,
        loop_alias,
    };
    match p.parse_or(ctx) {
        Some(cond) => {
            p.skip_ws();
            if p.pos < p.bytes.len() {
                ctx.error(
                    offset + p.pos,
                    "template.condition",
                    format!(
                        "unexpected trailing tokens `{}` in condition",
                        &raw[p.pos..]
                    ),
                );
                return None;
            }
            if cond.depth() > MAX_CONDITION_DEPTH {
                ctx.error(
                    offset,
                    "template.condition",
                    format!("condition nesting exceeds depth {MAX_CONDITION_DEPTH}"),
                );
                return None;
            }
            Some(cond)
        }
        None => None,
    }
}

struct CondParser<'a> {
    src: &'a str,
    bytes: &'a [u8],
    pos: usize,
    offset: usize,
    loop_alias: Option<&'a LoopAlias>,
}

impl<'a> CondParser<'a> {
    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    fn parse_or(&mut self, ctx: &mut CompileCtx<'_>) -> Option<Condition> {
        let mut items = vec![self.parse_and(ctx)?];
        loop {
            self.skip_ws();
            if self.src[self.pos..].starts_with("||") {
                self.pos += 2;
                items.push(self.parse_and(ctx)?);
            } else {
                break;
            }
        }
        Some(if items.len() == 1 {
            items.into_iter().next().unwrap()
        } else {
            Condition::Any(items)
        })
    }

    fn parse_and(&mut self, ctx: &mut CompileCtx<'_>) -> Option<Condition> {
        let mut items = vec![self.parse_unary(ctx)?];
        loop {
            self.skip_ws();
            if self.src[self.pos..].starts_with("&&") {
                self.pos += 2;
                items.push(self.parse_unary(ctx)?);
            } else {
                break;
            }
        }
        Some(if items.len() == 1 {
            items.into_iter().next().unwrap()
        } else {
            Condition::All(items)
        })
    }

    fn parse_unary(&mut self, ctx: &mut CompileCtx<'_>) -> Option<Condition> {
        self.skip_ws();
        if self.bytes.get(self.pos) == Some(&b'!') {
            self.pos += 1;
            let inner = self.parse_unary(ctx)?;
            return Some(Condition::Not(Box::new(inner)));
        }
        self.parse_primary(ctx)
    }

    fn parse_primary(&mut self, ctx: &mut CompileCtx<'_>) -> Option<Condition> {
        self.skip_ws();
        if self.bytes.get(self.pos) == Some(&b'(') {
            self.pos += 1;
            let inner = self.parse_or(ctx)?;
            self.skip_ws();
            if self.bytes.get(self.pos) != Some(&b')') {
                ctx.error(
                    self.offset + self.pos,
                    "template.condition",
                    "expected `)` in condition expression",
                );
                return None;
            }
            self.pos += 1;
            return Some(inner);
        }

        let start = self.pos;
        while self.pos < self.bytes.len()
            && !self.bytes[self.pos].is_ascii_whitespace()
            && !matches!(self.bytes[self.pos], b'&' | b'|' | b'=' | b'!' | b')')
        {
            self.pos += 1;
        }
        if self.pos == start {
            ctx.error(
                self.offset + start,
                "template.condition",
                "expected binding path in condition expression",
            );
            return None;
        }
        let lhs_raw = &self.src[start..self.pos];
        let lhs = resolve_binding_path(lhs_raw, self.loop_alias, self.offset + start, ctx)?;

        self.skip_ws();
        let op_is_eq = if self.src[self.pos..].starts_with("===") {
            self.pos += 3;
            Some(true)
        } else if self.src[self.pos..].starts_with("==") {
            self.pos += 2;
            Some(true)
        } else if self.src[self.pos..].starts_with("!==") {
            self.pos += 3;
            Some(false)
        } else if self.src[self.pos..].starts_with("!=") {
            self.pos += 2;
            Some(false)
        } else {
            None
        };

        if let Some(is_eq) = op_is_eq {
            self.skip_ws();
            let lit = self.parse_literal(ctx)?;
            return Some(if is_eq {
                Condition::Eq(lhs, lit)
            } else {
                Condition::Ne(lhs, lit)
            });
        }
        Some(Condition::Truthy(lhs))
    }

    fn parse_literal(&mut self, ctx: &mut CompileCtx<'_>) -> Option<ConditionLiteral> {
        self.skip_ws();
        let start = self.pos;
        if start >= self.bytes.len() {
            ctx.error(
                self.offset + start,
                "template.condition",
                "expected comparison literal",
            );
            return None;
        }
        if self.bytes[start] == b'"' || self.bytes[start] == b'\'' {
            let q = self.bytes[start];
            self.pos += 1;
            let val_start = self.pos;
            while self.pos < self.bytes.len() && self.bytes[self.pos] != q {
                self.pos += 1;
            }
            if self.pos >= self.bytes.len() {
                ctx.error(
                    self.offset + start,
                    "template.condition",
                    "unclosed string literal in condition",
                );
                return None;
            }
            let s = self.src[val_start..self.pos].to_owned();
            self.pos += 1;
            return Some(ConditionLiteral::String(s));
        }
        while self.pos < self.bytes.len()
            && !self.bytes[self.pos].is_ascii_whitespace()
            && !matches!(self.bytes[self.pos], b'&' | b'|' | b')')
        {
            self.pos += 1;
        }
        let tok = &self.src[start..self.pos];
        if tok == "true" {
            Some(ConditionLiteral::Bool(true))
        } else if tok == "false" {
            Some(ConditionLiteral::Bool(false))
        } else if let Ok(n) = tok.parse::<f64>()
            && n.is_finite()
        {
            Some(ConditionLiteral::Number(n))
        } else {
            Some(ConditionLiteral::String(tok.to_owned()))
        }
    }
}

/// A node's plain attributes read as the keys of `T`, each value as TOML
/// (`offset="[4, 0]"`, `opacity="0.5"`) or, failing that, as a string
/// (`image="star.png"`). Layout, identity and bound attributes are not its keys.
fn attrs_spec<T: serde::de::DeserializeOwned>(attrs: &[RawAttr]) -> Result<T, String> {
    let mut table = toml::Table::new();
    for a in attrs {
        if matches!(
            a.name.as_str(),
            "id" | "class" | "style" | "width" | "height" | "active"
        ) || a.name.starts_with(':')
            || a.name.starts_with('@')
            || a.name.starts_with("v-")
        {
            continue;
        }
        let raw = a.value.as_deref().unwrap_or("true");
        let value = format!("v = {raw}")
            .parse::<toml::Table>()
            .ok()
            .and_then(|mut t| t.remove("v"))
            .unwrap_or_else(|| toml::Value::String(raw.to_owned()));
        table.insert(a.name.replace('-', "_"), value);
    }
    toml::Value::Table(table)
        .try_into::<T>()
        .map_err(|e| e.message().to_owned())
}

/// The dialogue box's and the message log's parts, by tag: `<DialogueFrame>`
/// or `<dialogue-frame>`.
#[derive(Clone, Copy, PartialEq, Eq)]
enum PartTag {
    DialogueFrame,
    DialogueSurface,
    DialogueContent,
    DialogueText,
    DialogueReply,
    DialogueNameplate,
    DialoguePortrait,
    DialogueDecor,
    DialogueShaders,
    DialogueTail,
    DialogueContinue,
    DialogueSweep,
    LogFrame,
    LogPanel,
    LogDecor,
    LogTitle,
    LogList,
    LogRow,
    LogRowField,
    LogRowSection,
    LogSearch,
}

fn part_tag(tag_lower: &str) -> Option<PartTag> {
    let name: String = tag_lower.chars().filter(|c| *c != '-').collect();
    Some(match name.as_str() {
        "dialogueframe" => PartTag::DialogueFrame,
        "dialoguesurface" => PartTag::DialogueSurface,
        "dialoguecontent" => PartTag::DialogueContent,
        "dialoguetext" => PartTag::DialogueText,
        "dialoguereply" => PartTag::DialogueReply,
        "dialoguenameplate" => PartTag::DialogueNameplate,
        "dialogueportrait" => PartTag::DialoguePortrait,
        "dialoguedecor" => PartTag::DialogueDecor,
        "dialogueshaders" => PartTag::DialogueShaders,
        "dialoguetail" => PartTag::DialogueTail,
        "dialoguecontinue" => PartTag::DialogueContinue,
        "dialoguesweep" => PartTag::DialogueSweep,
        "logframe" => PartTag::LogFrame,
        "logpanel" => PartTag::LogPanel,
        "logdecor" => PartTag::LogDecor,
        "logtitle" => PartTag::LogTitle,
        "loglist" => PartTag::LogList,
        "logrow" => PartTag::LogRow,
        "logrowfield" => PartTag::LogRowField,
        "logrowsection" => PartTag::LogRowSection,
        "logsearch" => PartTag::LogSearch,
        _ => return None,
    })
}

/// A part's keyword attribute (`layer="below"`), `fallback` when it is
/// absent; an unknown keyword is an error naming the ones the part takes.
fn part_keyword<T: serde::de::DeserializeOwned>(
    attrs: &[RawAttr],
    name: &str,
    fallback: Option<T>,
    choices: &str,
    offset: usize,
    ctx: &mut CompileCtx<'_>,
) -> Option<T> {
    use serde::de::IntoDeserializer;
    let Some(attr) = find_attr(attrs, name) else {
        if fallback.is_none() {
            ctx.error(
                offset,
                "template.part",
                format!("`{name}` is required: {choices}"),
            );
        }
        return fallback;
    };
    let raw = attr.value.as_deref().unwrap_or("").trim();
    let de: serde::de::value::StrDeserializer<'_, serde::de::value::Error> =
        raw.into_deserializer();
    match T::deserialize(de) {
        Ok(value) => Some(value),
        Err(_) => {
            ctx.error(
                attr.value_offset,
                "template.part",
                format!("unknown `{name}` `{raw}`: {choices}"),
            );
            fallback
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn compile_part(
    part: PartTag,
    id: Option<String>,
    when: Option<Condition>,
    layout: NodeLayout,
    attrs: &[RawAttr],
    children: &[RawNode],
    offset: usize,
    loop_alias: Option<&LoopAlias>,
    node_path: &[NodeStep],
    ctx: &mut CompileCtx<'_>,
) -> TemplateNode {
    const LAYERS: &str = "`below` or `above`";
    let kids =
        |ctx: &mut CompileCtx<'_>| compile_sibling_list(children, loop_alias, node_path, true, ctx);
    let layer = |ctx: &mut CompileCtx<'_>| {
        part_keyword(attrs, "layer", Some(DecorLayer::Above), LAYERS, offset, ctx)
            .unwrap_or_default()
    };
    match part {
        PartTag::DialogueFrame => TemplateNode::DialogueFrame {
            id,
            when,
            layout,
            children: kids(ctx),
        },
        PartTag::DialogueSurface => TemplateNode::DialogueSurface {
            id,
            when,
            layout,
            children: kids(ctx),
        },
        PartTag::DialogueContent => TemplateNode::DialogueContent {
            id,
            when,
            layout,
            children: kids(ctx),
        },
        PartTag::DialogueText => TemplateNode::DialogueText { id, when, layout },
        PartTag::DialogueReply => TemplateNode::DialogueReply { id, when, layout },
        PartTag::DialogueNameplate => TemplateNode::DialogueNameplate {
            id,
            when,
            layout,
            placement: part_keyword(
                attrs,
                "placement",
                Some(NameplatePlacement::Anchored),
                "`anchored`, `column_start` or `column_end`",
                offset,
                ctx,
            )
            .unwrap_or_default(),
        },
        PartTag::DialoguePortrait => TemplateNode::DialoguePortrait { id, when, layout },
        PartTag::DialogueDecor => TemplateNode::DialogueDecor {
            id,
            when,
            layout,
            layer: layer(ctx),
        },
        PartTag::DialogueShaders => TemplateNode::DialogueShaders {
            id,
            when,
            layout,
            layer: layer(ctx),
        },
        PartTag::DialogueTail => TemplateNode::DialogueTail {
            id,
            when,
            layout,
            layer: layer(ctx),
        },
        PartTag::DialogueContinue => TemplateNode::DialogueContinue { id, when, layout },
        PartTag::DialogueSweep => TemplateNode::DialogueSweep { id, when, layout },
        PartTag::LogFrame => TemplateNode::LogFrame {
            id,
            when,
            layout,
            feed: part_keyword(
                attrs,
                "feed",
                Some(LogFeed::History),
                "`history` or `danmaku`",
                offset,
                ctx,
            )
            .unwrap_or_default(),
            children: kids(ctx),
        },
        PartTag::LogPanel => TemplateNode::LogPanel {
            id,
            when,
            layout,
            children: kids(ctx),
        },
        PartTag::LogDecor => TemplateNode::LogDecor {
            id,
            when,
            layout,
            layer: layer(ctx),
        },
        PartTag::LogTitle => TemplateNode::LogTitle { id, when, layout },
        PartTag::LogList => {
            // Each `<LogRow kind="…">` child replaces that kind of row; the
            // kinds left out keep the standard rows.
            let mut rows = LogRows::default();
            for (child, node) in children
                .iter()
                .filter(|c| matches!(c, RawNode::Element { .. }))
                .zip(kids(ctx))
            {
                let RawNode::Element {
                    tag, attrs, offset, ..
                } = child
                else {
                    continue;
                };
                if part_tag(&tag.to_ascii_lowercase()) != Some(PartTag::LogRow) {
                    ctx.error(
                        *offset,
                        "template.part",
                        "a `<LogList>` holds only `<LogRow kind=\"…\">` rows",
                    );
                    continue;
                }
                let kind = find_attr(attrs, "kind")
                    .and_then(|a| a.value.as_deref())
                    .unwrap_or("");
                match kind {
                    "stacked" => rows.stacked = node,
                    "inline" => rows.inline = node,
                    "card" => rows.card = node,
                    "notice" => rows.notice = node,
                    other => ctx.error(
                        *offset,
                        "template.part",
                        format!(
                            "unknown row `kind` `{other}`: `stacked`, `inline`, `card` or `notice`"
                        ),
                    ),
                }
            }
            TemplateNode::LogList {
                id,
                when,
                layout,
                rows: Box::new(rows),
            }
        }
        PartTag::LogRow => TemplateNode::LogRow {
            id,
            when,
            layout,
            children: kids(ctx),
        },
        PartTag::LogRowField => {
            match part_keyword::<LogField>(
                attrs,
                "field",
                None,
                "`avatar`, `name`, `role`, `time`, `reply`, `text`, `icon` or `badge`",
                offset,
                ctx,
            ) {
                Some(field) => TemplateNode::LogRowField {
                    id,
                    when,
                    layout,
                    field,
                },
                None => dummy_column(when),
            }
        }
        PartTag::LogRowSection => {
            match part_keyword::<LogSection>(
                attrs,
                "section",
                None,
                "a row section such as `bubble`, `entry`, `header`, `quoted` or `marks`",
                offset,
                ctx,
            ) {
                Some(section) => TemplateNode::LogRowSection {
                    id,
                    when,
                    layout,
                    section,
                    children: kids(ctx),
                },
                None => dummy_column(when),
            }
        }
        PartTag::LogSearch => TemplateNode::LogSearch { id, when, layout },
    }
}

fn dummy_column(when: Option<Condition>) -> TemplateNode {
    TemplateNode::Column {
        id: None,
        when,
        layout: NodeLayout::default(),
        gap: 0.0,
        align: AxisAlign::Start,
        justify: JustifyContent::Start,
        children: Vec::new(),
    }
}
