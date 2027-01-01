//! Vue 3 `<template>` compiler targeting [`TemplateSpec`] / [`TemplateNode`].

use std::collections::BTreeMap;
use std::sync::Arc;

use nanatype_model::ParamValue;
use nanatype_style::PartRole;

use crate::bindings::TextPart;
use crate::design_system::{SurfaceRole, TextRole, ThemeColor};
use crate::skin_kit::{KitComponent, KitDensity};
use crate::style::TextAlign;
use crate::template::{
    AxisAlign, BindingPath, Condition, ConditionLiteral, ImageFit, ImageSource, JustifyContent,
    KitPropValue, ListDirection, LogFeedKind, MAX_CONDITION_DEPTH, NodeLayout, RevealBindingMode,
    SizeSpec, TemplateNode, TemplateNodeKind, TemplatePartBinding, TemplatePartExport,
    TemplatePartKind, TemplatePartPresence, TemplateSpec, TextTemplate, ValueFormatter,
    roles_for_kind, shared_part_is_repeatable, shared_template_part, validate_template_part_name,
};
use crate::template_params::{
    NodeStep, ParamField, ParamSite, TypedParamBinding, is_whole_number_param,
};
use nanatype_pkg::SkinDiagnostic;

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct PartBranch {
    group: u32,
    branch: u32,
}

#[derive(Debug, Clone)]
struct PendingTemplatePart {
    name: String,
    path: Vec<NodeStep>,
    kind: TemplatePartKind,
    role: PartRole,
    conditional: bool,
    repeatable: bool,
    branches: Vec<PartBranch>,
    offset: usize,
}

#[derive(Debug, Clone)]
struct StaticPartAttribute {
    name: String,
    offset: usize,
}

struct CompileCtx<'a> {
    full_source: &'a str,
    map: &'a SourceMap,
    script: &'a ScriptAnalysis,
    styles: &'a StyleSheet,
    sites: Vec<ParamSite>,
    diags: Vec<SkinDiagnostic>,
    part_occurrences: Vec<PendingTemplatePart>,
    part_repeat_depth: usize,
    part_conditional_depth: usize,
    part_branches: Vec<PartBranch>,
    next_part_branch_group: u32,
}

impl<'a> CompileCtx<'a> {
    fn error(&mut self, offset: usize, field: impl Into<String>, msg: impl Into<String>) {
        self.diags
            .push(self.map.error(self.full_source, offset, field, msg));
    }

    fn allocate_part_branch_group(&mut self) -> u32 {
        let group = self.next_part_branch_group;
        self.next_part_branch_group += 1;
        group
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
        part_occurrences: Vec::new(),
        part_repeat_depth: 0,
        part_conditional_depth: 0,
        part_branches: Vec::new(),
        next_part_branch_group: 0,
    };

    for attr in &block.attrs {
        if attr.name == "part" || is_bound_part_attribute(&attr.name) {
            ctx.error(
                attr.offset,
                "template.part",
                "`part` must be declared on a concrete node inside `<template>`, not on the SFC block itself",
            );
        }
    }

    let raw_nodes = parse_html_nodes(&block.content, block.content_offset, &mut ctx);
    if !ctx.diags.is_empty() {
        return Err(ctx.diags);
    }

    let root_path = vec![NodeStep::Root];
    let parts_before_root = ctx.part_occurrences.len();
    let diags_before = ctx.diags.len();
    let compiled_roots = compile_sibling_list(&raw_nodes, None, &root_path, false, &mut ctx);

    let root = match compiled_roots.len() {
        0 => {
            ctx.error(block.tag_offset, "template", "`<template>` cannot be empty");
            TemplateNode {
                id: None,
                when: None,
                layout: NodeLayout::default(),
                kind: TemplateNodeKind::Column {
                    gap: 0.0,
                    align: AxisAlign::Start,
                    justify: JustifyContent::Start,
                    children: Vec::new(),
                },
            }
        }
        1 => compiled_roots.into_iter().next().unwrap(),
        _ => {
            // Multiple root nodes: re-compile under a Column root so NodeStep paths stay exact,
            // discarding the first pass's ParamSites and diagnostics to avoid duplicates.
            ctx.sites.clear();
            ctx.part_occurrences.truncate(parts_before_root);
            ctx.diags.truncate(diags_before);
            let children = compile_sibling_list(&raw_nodes, None, &root_path, true, &mut ctx);
            TemplateNode {
                id: None,
                when: None,
                layout: NodeLayout {
                    width: Some(SizeSpec::Fill),
                    height: Some(SizeSpec::Fill),
                    ..NodeLayout::default()
                },
                kind: TemplateNodeKind::Column {
                    gap: 0.0,
                    align: AxisAlign::Start,
                    justify: JustifyContent::Start,
                    children,
                },
            }
        }
    };

    let parts = finalize_template_parts(&mut ctx);
    if ctx
        .diags
        .iter()
        .any(|d| d.severity == nanatype_pkg::Severity::Error)
    {
        return Err(ctx.diags);
    }

    let mut spec = TemplateSpec {
        id: String::new(),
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
        parts,
        used_components: Vec::new(),
        used_namespaces: Vec::new(),
        used_state_keys: Vec::new(),
        typed_param_binding: (!ctx.sites.is_empty())
            .then(|| Arc::new(TypedParamBinding { sites: ctx.sites })),
        script: crate::vue_sfc::ScriptArtifact::default(),
        sfc_hash: None,
    };
    spec.refresh_static_usage();

    let mut val_diags = Vec::new();
    crate::validate_template_without_skin_params("sfc", &spec, &mut val_diags);
    if val_diags
        .iter()
        .any(|d| d.severity == nanatype_pkg::Severity::Error)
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
        let (tag, raw_attrs, next, self_closing) =
            super::sfc::scan_open_tag(self.src, self.pos, self.base)?;
        let attrs = raw_attrs
            .into_iter()
            .map(|(name, value, offset, value_offset)| RawAttr {
                name,
                value,
                offset,
                value_offset,
            })
            .collect();
        Some((tag, attrs, next, self_closing))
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
    let mut current_if_group: Option<(u32, u32)> = None;

    for raw in nodes {
        let mut child_path = parent_path.to_vec();
        if indexed_children {
            child_path.push(NodeStep::Child(out.len()));
        }

        match raw {
            RawNode::Text { text, offset } => {
                active_if_branches.clear();
                current_if_group = None;
                let tmpl = parse_mustache_text(text.trim(), loop_alias, *offset, ctx);
                out.push(TemplateNode {
                    id: None,
                    when: None,
                    layout: NodeLayout::default(),
                    kind: TemplateNodeKind::Text {
                        text: tmpl,
                        role: TextRole::Body,
                        color: None,
                        size: None,
                        align: None,
                        max_lines: None,
                        ellipsis: false,
                        light: false,
                    },
                });
            }
            RawNode::Element {
                tag,
                attrs,
                children,
                offset,
            } => {
                reject_dynamic_part_bindings(attrs, ctx);
                if tag == "template" {
                    reject_part_on_fragment(attrs, *offset, ctx);
                }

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
                    let group = ctx.allocate_part_branch_group();
                    current_if_group = Some((group, 0));
                    if let Some(c) = &cond {
                        active_if_branches.push(c.clone());
                    }
                    cond
                } else if let Some(attr) = v_else_if {
                    if active_if_branches.is_empty() {
                        current_if_group = None;
                        ctx.error(
                            attr.offset,
                            "template.directive",
                            "`v-else-if` has no preceding `v-if` sibling",
                        );
                        None
                    } else {
                        let group = match current_if_group {
                            Some((group, _)) => group,
                            None => ctx.allocate_part_branch_group(),
                        };
                        let branch = current_if_group.map_or(0, |(_, branch)| branch + 1);
                        current_if_group = Some((group, branch));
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
                        current_if_group = None;
                        ctx.error(
                            attr.offset,
                            "template.directive",
                            "`v-else` has no preceding `v-if` or `v-else-if` sibling",
                        );
                        None
                    } else {
                        let group = match current_if_group {
                            Some((group, _)) => group,
                            None => ctx.allocate_part_branch_group(),
                        };
                        let branch = current_if_group.map_or(0, |(_, branch)| branch + 1);
                        current_if_group = Some((group, branch));
                        let negated_prev = negate_branches(&active_if_branches);
                        active_if_branches.clear();
                        Some(negated_prev)
                    }
                } else {
                    active_if_branches.clear();
                    current_if_group = None;
                    None
                };

                let part_branch =
                    current_if_group.map(|(group, branch)| PartBranch { group, branch });
                let conditional = when.is_some();
                if let Some(branch) = part_branch {
                    ctx.part_branches.push(branch);
                }
                if conditional {
                    ctx.part_conditional_depth += 1;
                }

                // `<template v-if="...">` / `<template v-for="...">` transparent fragment
                if tag == "template" && find_attr(attrs, "v-for").is_none() {
                    if find_slot_name(attrs).is_some() {
                        ctx.error(
                            *offset,
                            "template.slot",
                            "`<template #slot>` is only allowed as a direct child of a `<Nana*>` Skin Kit component",
                        );
                        if conditional {
                            ctx.part_conditional_depth -= 1;
                        }
                        if part_branch.is_some() {
                            ctx.part_branches.pop();
                        }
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
                        out.push(TemplateNode {
                            id: None,
                            when,
                            layout: NodeLayout::default(),
                            kind: TemplateNodeKind::Column {
                                gap: 0.0,
                                align: AxisAlign::Start,
                                justify: JustifyContent::Start,
                                children: expanded,
                            },
                        });
                    }
                    if conditional {
                        ctx.part_conditional_depth -= 1;
                    }
                    if part_branch.is_some() {
                        ctx.part_branches.pop();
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
                if conditional {
                    ctx.part_conditional_depth -= 1;
                }
                if part_branch.is_some() {
                    ctx.part_branches.pop();
                }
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

        if find_attr(attrs, "empty").is_some() {
            ctx.error(
                offset,
                "template.list.empty",
                "`list.empty` is removed in Schema 5; use a conditional sibling node (`v-if`) instead",
            );
        }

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

        ctx.part_repeat_depth += 1;
        let item_node = if tag == "template" {
            let expanded =
                compile_sibling_list(children, Some(&alias), &item_path, children.len() > 1, ctx);
            if expanded.len() == 1 {
                expanded.into_iter().next().unwrap()
            } else {
                TemplateNode {
                    id: None,
                    when: None,
                    layout: NodeLayout::default(),
                    kind: TemplateNodeKind::Column {
                        gap: 0.0,
                        align: AxisAlign::Start,
                        justify: JustifyContent::Start,
                        children: expanded,
                    },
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
        ctx.part_repeat_depth -= 1;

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

        return TemplateNode {
            id: None,
            when,
            layout: list_layout,
            kind: TemplateNodeKind::List {
                bind: list_path.unwrap_or_else(|| BindingPath::parse("chat.messages").unwrap()),
                key_expr,
                gap,
                direction,
                reverse,
                max_items,
                item: Box::new(item_node),
            },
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
    let declared_part = parse_part_attribute(attrs, ctx);

    // 1. Check 12 Skin Kit v1 components
    if let Some(component) = KitComponent::from_tag(tag) {
        record_template_part(
            declared_part,
            Some(TemplatePartKind::ComponentRoot),
            node_path,
            ctx,
        );
        return compile_kit_component(
            component, id, when, layout, attrs, children, loop_alias, node_path, ctx,
        );
    }

    // Reject event bindings on non-KitComponent elements fail-closed
    for a in attrs {
        if a.name.starts_with('@') || a.name.starts_with("v-on:") {
            ctx.error(
                a.offset,
                "template.action",
                format!(
                    "event binding `{}` is only supported on Skin Kit components",
                    a.name
                ),
            );
        }
    }

    // 2. Layout & primitive tags
    let tag_lower = tag.to_ascii_lowercase();
    let effective_tag = if tag_lower == "div" {
        let classes: Vec<&str> = class_attr
            .map(|c| c.split_whitespace().collect())
            .unwrap_or_default();
        if classes.contains(&"row") {
            "row"
        } else if classes.contains(&"marquee") {
            "marquee"
        } else {
            "col"
        }
    } else {
        tag_lower.as_str()
    };

    let part_kind = match effective_tag {
        "row" | "col" | "column" | "marquee" | "spacer" => Some(TemplatePartKind::Layout),
        "box" => Some(TemplatePartKind::Surface),
        "text" | "span" | "p" | "richtext" | "rich-text" | "richtextreveal"
        | "rich-text-reveal" | "rich_text_reveal" => Some(TemplatePartKind::Text),
        "image" | "img" => Some(TemplatePartKind::Media),
        "displaytrack" | "display-track" | "display_track" | "logfeed" | "log-feed"
        | "log_feed" => Some(TemplatePartKind::HostRoot),
        _ => None,
    };
    record_template_part(declared_part, part_kind, node_path, ctx);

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
            TemplateNode {
                id,
                when,
                layout,
                kind: TemplateNodeKind::Row {
                    gap,
                    align,
                    justify,
                    wrap,
                    children: compiled_children,
                },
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
            TemplateNode {
                id,
                when,
                layout,
                kind: TemplateNodeKind::Column {
                    gap,
                    align,
                    justify,
                    children: compiled_children,
                },
            }
        }
        "box" => {
            if find_attr(attrs, "child").is_some() {
                ctx.error(
                    offset,
                    "template.box.child",
                    "`box.child` is removed in Schema 5; nest child elements directly inside `<Box>` instead",
                );
            }
            if find_attr(attrs, "tail").is_some() {
                ctx.error(
                    offset,
                    "template.box.tail",
                    "`box.tail` is removed in Schema 5",
                );
            }
            let surface = find_attr(attrs, "surface")
                .and_then(|a| a.value.as_deref())
                .and_then(|s| SurfaceRole::parse(s).ok())
                .unwrap_or(SurfaceRole::Primary);
            let compiled_children =
                compile_sibling_list(children, loop_alias, node_path, true, ctx);
            TemplateNode {
                id,
                when,
                layout,
                kind: TemplateNodeKind::Box {
                    surface,
                    children: compiled_children,
                },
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
            TemplateNode {
                id,
                when,
                layout,
                kind: TemplateNodeKind::Marquee {
                    speed,
                    gap,
                    reverse,
                    children: compiled_children,
                },
            }
        }
        "spacer" => {
            if layout.flex_grow.is_none() {
                layout.flex_grow = Some(1.0);
            }
            TemplateNode {
                id,
                when,
                layout,
                kind: TemplateNodeKind::Box {
                    surface: SurfaceRole::Transparent,
                    children: Vec::new(),
                },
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
                .and_then(TextAlign::parse);
            let max_lines = parse_f32_attr(attrs, "max-lines")
                .or_else(|| parse_f32_attr(attrs, "max_lines"))
                .and_then(|n| (0.0..=255.0).contains(&n).then_some(n as u8));
            let ellipsis = has_bool_attr(attrs, "ellipsis");
            let light = has_bool_attr(attrs, "light");
            TemplateNode {
                id,
                when,
                layout,
                kind: TemplateNodeKind::Text {
                    text,
                    role,
                    color,
                    size,
                    align,
                    max_lines,
                    ellipsis,
                    light,
                },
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
            TemplateNode {
                id,
                when,
                layout,
                kind: TemplateNodeKind::RichText {
                    bind,
                    role,
                    reveal_mode,
                    vertical_capable: true,
                    max_lines,
                },
            }
        }
        "richtextreveal" | "rich-text-reveal" | "rich_text_reveal" => {
            let bind = find_bound_or_static_attr(attrs, "bind")
                .and_then(|a| {
                    resolve_binding_path(
                        a.value.as_deref().unwrap_or(""),
                        loop_alias,
                        a.value_offset,
                        ctx,
                    )
                })
                .unwrap_or_else(|| BindingPath::parse("dialogue.document").unwrap());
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
            let follow_overflow =
                has_bool_attr(attrs, "follow-overflow") || has_bool_attr(attrs, "follow_overflow");
            TemplateNode {
                id,
                when,
                layout,
                kind: TemplateNodeKind::RichTextReveal {
                    bind,
                    role,
                    reveal_mode,
                    follow_overflow,
                },
            }
        }
        "displaytrack" | "display-track" | "display_track" => {
            let compiled_children =
                compile_sibling_list(children, loop_alias, node_path, true, ctx);
            TemplateNode {
                id,
                when,
                layout,
                kind: TemplateNodeKind::DisplayTrack {
                    single_line: has_bool_attr(attrs, "single-line")
                        || has_bool_attr(attrs, "single_line"),
                    children: compiled_children,
                },
            }
        }
        "logfeed" | "log-feed" | "log_feed" => {
            let feed = match find_attr(attrs, "feed").and_then(|a| a.value.as_deref()) {
                Some(raw) => {
                    match LogFeedKind::parse(raw) {
                        Some(kind) => kind,
                        None => {
                            ctx.error(
                            offset,
                            "template.log_feed.feed",
                            format!("unsupported LogFeed feed `{raw}`; expected `history` or `danmaku`"),
                        );
                            LogFeedKind::History
                        }
                    }
                }
                None => LogFeedKind::History,
            };
            let searchable = has_bool_attr(attrs, "searchable");
            let compiled_children =
                compile_sibling_list(children, loop_alias, node_path, true, ctx);
            TemplateNode {
                id,
                when,
                layout,
                kind: TemplateNodeKind::LogFeed {
                    feed,
                    searchable,
                    children: compiled_children,
                },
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
                .and_then(ImageFit::parse)
                .unwrap_or(ImageFit::Cover);
            let radius = parse_f32_attr(attrs, "radius")
                .or(style.border_radius)
                .unwrap_or(0.0);
            let fallback = find_attr(attrs, "fallback").and_then(|a| a.value.clone());
            if find_attr(attrs, "blur").is_some()
                || find_attr(attrs, ":blur").is_some()
                || find_attr(attrs, "v-bind:blur").is_some()
            {
                ctx.error(
                    offset,
                    "template.image.blur",
                    "`<Image blur>` is not supported",
                );
            }
            let tint = find_attr(attrs, "tint")
                .and_then(|a| a.value.as_deref())
                .and_then(ThemeColor::parse);
            TemplateNode {
                id,
                when,
                layout,
                kind: TemplateNodeKind::Image {
                    source,
                    fit,
                    radius,
                    fallback,
                    tint,
                },
            }
        }
        other => {
            ctx.error(
                offset,
                "template.tag",
                format!(
                    "unsupported tag `<{tag}>` (`{other}`); use a `<Nana*>` Skin Kit component or layout primitive (`Row`, `Col`, `Box`, `Text`, `RichText`, `Image`, `Spacer`, `Marquee`, `div`)"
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
            if ev != "click" {
                ctx.error(
                    a.offset,
                    "template.action",
                    format!("unsupported event `@{ev}`; only `@click` is supported"),
                );
            } else if handler.is_empty() {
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
            let normalized_bound = normalize_prop_key(bound_name);
            if matches!(
                normalized_bound.as_str(),
                "key"
                    | "part"
                    | "variant"
                    | "density"
                    | "width"
                    | "height"
                    | "min_width"
                    | "max_width"
                    | "min_height"
                    | "max_height"
                    | "flex_grow"
                    | "flex_shrink"
                    | "opacity"
                    | "rotate"
                    | "clip"
            ) {
                continue;
            }
            let raw = a.value.as_deref().unwrap_or("").trim();
            let val =
                parse_kit_bound_prop(bound_name, raw, a.value_offset, loop_alias, node_path, ctx);
            props.insert(normalized_bound, val);
            continue;
        }
        let normalized_attr = normalize_prop_key(&a.name);
        if matches!(
            a.name.as_str(),
            "id" | "class"
                | "part"
                | "variant"
                | "density"
                | "v-if"
                | "v-else-if"
                | "v-else"
                | "v-for"
        ) || matches!(
            normalized_attr.as_str(),
            "width"
                | "height"
                | "min_width"
                | "max_width"
                | "min_height"
                | "max_height"
                | "flex_grow"
                | "flex_shrink"
                | "opacity"
                | "rotate"
                | "clip"
        ) {
            continue;
        }
        let prop_key = normalized_attr;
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
            if tag == "template" || tag == "slot" {
                reject_dynamic_part_bindings(child_attrs, ctx);
                reject_part_on_fragment(child_attrs, *child_offset, ctx);
            }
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

    TemplateNode {
        id,
        when,
        layout,
        kind: TemplateNodeKind::KitComponent {
            component,
            variant,
            density,
            props,
            slots,
            actions,
        },
    }
}

fn compile_slot_children(
    nodes: &[RawNode],
    loop_alias: Option<&LoopAlias>,
    parent_path: &[NodeStep],
    slot_name: &str,
    start_idx: usize,
    ctx: &mut CompileCtx<'_>,
) -> Vec<TemplateNode> {
    // Compile siblings with KitSlot path tracking
    // Use parent_path with placeholder; compile_sibling_list uses Child(i), whereas for KitSlot
    // we want NodeStep::KitSlot { slot, index }. We can record sites against KitSlot cleanly by
    // passing a path that swaps Child -> KitSlot or handling each node with its exact slot index.
    let before_len = ctx.sites.len();
    let before_parts = ctx.part_occurrences.len();
    let base_depth = parent_path.len();
    let compiled = compile_sibling_list(nodes, loop_alias, parent_path, true, ctx);
    for site in &mut ctx.sites[before_len..] {
        if let Some(NodeStep::Child(idx)) = site.path.get(base_depth).cloned() {
            site.path[base_depth] = NodeStep::KitSlot {
                slot: slot_name.to_owned(),
                index: start_idx + idx,
            };
        }
    }
    for part in &mut ctx.part_occurrences[before_parts..] {
        if let Some(NodeStep::Child(idx)) = part.path.get(base_depth).cloned() {
            part.path[base_depth] = NodeStep::KitSlot {
                slot: slot_name.to_owned(),
                index: start_idx + idx,
            };
        }
    }
    compiled
}

fn is_bound_part_attribute(name: &str) -> bool {
    let rest = name
        .strip_prefix(':')
        .or_else(|| name.strip_prefix("v-bind:"));
    rest.and_then(|rest| rest.split('.').next())
        .is_some_and(|name| name == "part" || name == "[part]")
}

fn reject_dynamic_part_bindings(attrs: &[RawAttr], ctx: &mut CompileCtx<'_>) {
    for attr in attrs {
        if is_bound_part_attribute(&attr.name) {
            ctx.error(
                attr.offset,
                "template.part",
                "`part` must be a static literal string; dynamic bindings are not supported",
            );
        }
    }
}

fn reject_part_on_fragment(attrs: &[RawAttr], offset: usize, ctx: &mut CompileCtx<'_>) {
    if find_attr(attrs, "part").is_some() {
        ctx.error(
            offset,
            "template.part",
            "`part` must be declared on a concrete template node, not a `<template>` or `<slot>` fragment",
        );
    }
}

fn parse_part_attribute(
    attrs: &[RawAttr],
    ctx: &mut CompileCtx<'_>,
) -> Option<StaticPartAttribute> {
    let mut declared: Option<StaticPartAttribute> = None;
    for attr in attrs {
        if attr.name != "part" {
            continue;
        }
        if declared.is_some() {
            ctx.error(
                attr.offset,
                "template.part",
                "an element may declare only one `part` attribute",
            );
            continue;
        }
        let Some(value) = attr.value.as_deref() else {
            ctx.error(
                attr.offset,
                "template.part",
                "`part` requires a static lowercase kebab-case name",
            );
            continue;
        };
        if let Err(error) = validate_template_part_name(value) {
            ctx.error(attr.offset, "template.part", error.to_string());
            continue;
        }
        declared = Some(StaticPartAttribute {
            name: value.to_owned(),
            offset: attr.offset,
        });
    }
    declared
}

fn record_template_part(
    declared: Option<StaticPartAttribute>,
    kind: Option<TemplatePartKind>,
    node_path: &[NodeStep],
    ctx: &mut CompileCtx<'_>,
) {
    let Some(declared) = declared else {
        return;
    };
    let Some(kind) = kind else {
        return;
    };
    let role = match roles_for_kind(&declared.name, kind) {
        Ok(role) => role,
        Err(error) => {
            ctx.error(declared.offset, "template.part", error.to_string());
            return;
        }
    };
    ctx.part_occurrences.push(PendingTemplatePart {
        name: declared.name,
        path: node_path.to_vec(),
        kind,
        role,
        conditional: ctx.part_conditional_depth > 0,
        repeatable: ctx.part_repeat_depth > 0,
        branches: ctx.part_branches.clone(),
        offset: declared.offset,
    });
}

struct CollectedTemplatePart {
    export: TemplatePartExport,
    role: PartRole,
    branches: Vec<PartBranch>,
}

fn mutually_exclusive(left: &[PartBranch], right: &[PartBranch]) -> bool {
    left.iter().any(|left| {
        right
            .iter()
            .any(|right| left.group == right.group && left.branch != right.branch)
    })
}

fn finalize_template_parts(ctx: &mut CompileCtx<'_>) -> Vec<TemplatePartExport> {
    let mut collected: Vec<CollectedTemplatePart> = Vec::new();
    for occurrence in std::mem::take(&mut ctx.part_occurrences) {
        let repeatable = occurrence.repeatable || shared_part_is_repeatable(&occurrence.name);
        let mut added = false;
        for existing in &mut collected {
            if existing.export.name != occurrence.name {
                continue;
            }
            added = true;
            if existing.role != occurrence.role {
                ctx.error(
                    occurrence.offset,
                    "template.part",
                    format!(
                        "template part `{}` resolves to incompatible roles {:?} and {:?}",
                        occurrence.name, existing.role, occurrence.role
                    ),
                );
                break;
            }
            if shared_template_part(&occurrence.name).is_none()
                && existing
                    .export
                    .bindings
                    .iter()
                    .any(|binding| binding.kind != occurrence.kind)
            {
                ctx.error(
                    occurrence.offset,
                    "template.part",
                    format!(
                        "template part `{}` binds incompatible node kinds across branches",
                        occurrence.name
                    ),
                );
                break;
            }
            let exclusive = mutually_exclusive(&existing.branches, &occurrence.branches);
            if !exclusive && !repeatable && !existing.export.repeatable {
                ctx.error(
                    occurrence.offset,
                    "template.part",
                    format!(
                        "template part `{}` is declared more than once in the same rendered branch",
                        occurrence.name
                    ),
                );
                break;
            }
            if !existing
                .export
                .bindings
                .iter()
                .any(|binding| binding.path == occurrence.path && binding.kind == occurrence.kind)
            {
                existing.export.bindings.push(TemplatePartBinding {
                    path: occurrence.path.clone(),
                    kind: occurrence.kind,
                });
            }
            existing.export.repeatable |= repeatable;
            if existing.export.repeatable {
                existing.export.presence = TemplatePartPresence::Optional;
            } else if occurrence.conditional || exclusive {
                existing.export.presence = TemplatePartPresence::Conditional;
            }
            existing
                .branches
                .extend(occurrence.branches.iter().copied());
            break;
        }
        if added {
            continue;
        }
        if collected.len() >= crate::template::MAX_TEMPLATE_PARTS {
            ctx.error(
                occurrence.offset,
                "template.part",
                format!(
                    "template exports more than {} parts",
                    crate::template::MAX_TEMPLATE_PARTS
                ),
            );
            continue;
        }
        let presence = if repeatable {
            TemplatePartPresence::Optional
        } else if occurrence.conditional {
            TemplatePartPresence::Conditional
        } else {
            TemplatePartPresence::Required
        };
        collected.push(CollectedTemplatePart {
            export: TemplatePartExport {
                name: occurrence.name,
                presence,
                repeatable,
                bindings: vec![TemplatePartBinding {
                    path: occurrence.path,
                    kind: occurrence.kind,
                }],
            },
            role: occurrence.role,
            branches: occurrence.branches,
        });
    }
    collected.into_iter().map(|part| part.export).collect()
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
    let trimmed = raw.trim();
    let mut out = String::with_capacity(trimmed.len() + 4);
    let mut prev_lower_or_digit = false;
    for ch in trimmed.chars() {
        if ch == '-' || ch == '_' {
            if !out.ends_with('_') && !out.is_empty() {
                out.push('_');
            }
            prev_lower_or_digit = false;
        } else if ch.is_ascii_uppercase() {
            if prev_lower_or_digit && !out.ends_with('_') {
                out.push('_');
            }
            out.push(ch.to_ascii_lowercase());
            prev_lower_or_digit = false;
        } else {
            out.push(ch);
            prev_lower_or_digit = ch.is_ascii_lowercase() || ch.is_ascii_digit();
        }
    }
    out
}

fn attr_name_matches(attr: &str, expected: &str) -> bool {
    attr == expected || normalize_prop_key(attr) == normalize_prop_key(expected)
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
                    ParamValue::Text(s) => SizeSpec::parse(&s),
                    ParamValue::Bool(_) => None,
                };
            }
        } else if let Ok(n) = raw.parse::<f32>() {
            return Some(SizeSpec::Px(n));
        } else if let Some(s) = SizeSpec::parse(strip_quotes(raw)) {
            return Some(s);
        }
    }
    find_attr(attrs, name)
        .and_then(|a| a.value.as_deref())
        .and_then(SizeSpec::parse)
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
            && let Some(al) = AxisAlign::parse(&t)
        {
            return al;
        }
    }
    find_attr(attrs, "align")
        .and_then(|a| a.value.as_deref())
        .and_then(AxisAlign::parse)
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
            && let Some(j) = JustifyContent::parse(&t)
        {
            return j;
        }
    }
    find_attr(attrs, "justify")
        .and_then(|a| a.value.as_deref())
        .and_then(JustifyContent::parse)
        .or(style.justify_content)
        .unwrap_or(JustifyContent::Start)
}

fn find_attr<'a>(attrs: &'a [RawAttr], name: &str) -> Option<&'a RawAttr> {
    attrs.iter().find(|a| attr_name_matches(&a.name, name))
}

fn find_bound_attr<'a>(attrs: &'a [RawAttr], name: &str) -> Option<&'a RawAttr> {
    attrs.iter().find(|a| {
        a.name
            .strip_prefix(':')
            .or_else(|| a.name.strip_prefix("v-bind:"))
            .is_some_and(|raw| attr_name_matches(raw, name))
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
            Ok(bp) => TextTemplate::from_binding(bp),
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

/// Convert Vue mustache `{{ expr }}` and `{{ expr | fmt }}` directly into [`TextTemplate`]
/// parts without round-trip string re-parsing.
fn parse_mustache_text(
    raw: &str,
    loop_alias: Option<&LoopAlias>,
    base_offset: usize,
    ctx: &mut CompileCtx<'_>,
) -> TextTemplate {
    let mut display = String::with_capacity(raw.len());
    let mut parts = Vec::new();
    let mut lit = String::new();
    let mut rest = raw;
    let mut consumed = 0usize;

    let flush_lit = |lit: &mut String, parts: &mut Vec<TextPart>| {
        if !lit.is_empty() {
            parts.push(TextPart::Literal(std::mem::take(lit)));
        }
    };

    while let Some(rel) = rest.find("{{") {
        let prefix = &rest[..rel];
        push_escaped_braces(&mut display, prefix);
        lit.push_str(prefix);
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
        match BindingPath::parse(&rewritten) {
            Err(e) => ctx.error(expr_offset, "template.mustache", e),
            Ok(path) => {
                if let Some(fmt) = fmt_raw {
                    match ValueFormatter::parse(fmt) {
                        Err(e) => ctx.error(expr_offset, "template.mustache", e),
                        Ok(formatter) => {
                            flush_lit(&mut lit, &mut parts);
                            display.push('{');
                            display.push_str(&rewritten);
                            display.push('|');
                            display.push_str(fmt);
                            display.push('}');
                            parts.push(TextPart::Binding { path, formatter });
                        }
                    }
                } else {
                    flush_lit(&mut lit, &mut parts);
                    display.push('{');
                    display.push_str(&rewritten);
                    display.push('}');
                    parts.push(TextPart::Binding {
                        path,
                        formatter: ValueFormatter::None,
                    });
                }
            }
        }
        consumed += close_rel + 2;
        rest = &after_open[close_rel + 2..];
    }
    push_escaped_braces(&mut display, rest);
    lit.push_str(rest);
    flush_lit(&mut lit, &mut parts);
    TextTemplate::from_parts(display, parts)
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

fn dummy_column(when: Option<Condition>) -> TemplateNode {
    TemplateNode {
        id: None,
        when,
        layout: NodeLayout::default(),
        kind: TemplateNodeKind::Column {
            gap: 0.0,
            align: AxisAlign::Start,
            justify: JustifyContent::Start,
            children: Vec::new(),
        },
    }
}

#[cfg(test)]
mod tests {
    use crate::vue_sfc::compile_sfc;
    use crate::{TemplateNodeKind, validate_template};
    use nanatype_model::ParamValue;
    use std::collections::BTreeMap;

    #[test]
    fn slot_children_param_sites_offset_by_start_idx_across_fragments() {
        let sfc = r#"<script setup>
defineMeta({ name: "SlotOffset", default_size: [300, 120] });
defineParams({
  second_size: { type: "number", default: 14, min: 10, max: 32 },
});
</script>
<template>
  <NanaCard>
    <template #default>
      <Text>First</Text>
    </template>
    <template #default>
      <Text :size="param.second_size">Second</Text>
    </template>
  </NanaCard>
</template>
"#;
        let compiled = compile_sfc("slot_offset.vue", sfc).expect("slot template compiles");
        let binding = compiled
            .spec
            .typed_param_binding
            .as_ref()
            .expect("param binding recorded");
        assert_eq!(binding.sites.len(), 1);
        assert_eq!(
            binding.sites[0].path,
            vec![
                super::NodeStep::Root,
                super::NodeStep::KitSlot {
                    slot: "default".into(),
                    index: 1,
                }
            ]
        );

        let patched = binding
            .apply(
                &compiled.spec,
                &BTreeMap::from([("second_size".into(), ParamValue::Number(24.0))]),
            )
            .expect("patched spec is valid");
        let TemplateNodeKind::KitComponent { slots, .. } = &patched.root.kind else {
            panic!("expected KitComponent root");
        };
        let default_slot = &slots["default"];
        assert_eq!(default_slot.len(), 2);
        assert!(matches!(
            default_slot[0].kind,
            TemplateNodeKind::Text { size: None, .. }
        ));
        assert!(matches!(
            default_slot[1].kind,
            TemplateNodeKind::Text {
                size: Some(s),
                ..
            } if (s - 24.0).abs() < f32::EPSILON
        ));
    }

    #[test]
    fn multi_root_template_does_not_duplicate_diagnostics() {
        let sfc = r#"<script setup>
defineMeta({ name: "MultiRootErr", default_size: [300, 120] });
</script>
<template>
  <UnknownFirst />
  <UnknownSecond />
</template>
"#;
        let diags = compile_sfc("multi_root.vue", sfc).unwrap_err();
        let tag_errs: Vec<_> = diags.iter().filter(|d| d.field == "template.tag").collect();
        assert_eq!(
            tag_errs.len(),
            2,
            "expected one diagnostic per invalid root node, got {tag_errs:?}"
        );

        // Multi-root valid template also retains exact Root -> Child(i) ParamSite paths.
        let valid_sfc = r#"<script setup>
defineMeta({ name: "MultiRootOk", default_size: [300, 120] });
defineParams({
  tail_size: { type: "number", default: 16, min: 10, max: 40 },
});
</script>
<template>
  <Text>First</Text>
  <Text :size="param.tail_size">Second</Text>
</template>
"#;
        let compiled = compile_sfc("multi_ok.vue", valid_sfc).expect("multi-root compiles");
        let mut val_diags = Vec::new();
        validate_template("multi_ok", &compiled.spec, &BTreeMap::new(), &mut val_diags);
        assert!(val_diags.is_empty(), "{val_diags:?}");
        let binding = compiled
            .spec
            .typed_param_binding
            .as_ref()
            .expect("typed binding");
        assert_eq!(binding.sites.len(), 1);
        assert_eq!(
            binding.sites[0].path,
            vec![super::NodeStep::Root, super::NodeStep::Child(1)]
        );
    }

    #[test]
    fn camel_case_layout_and_kit_props_compile_identically_to_kebab_case() {
        let camel_sfc = r#"<script setup>
defineMeta({ name: "Camel", default_size: [400, 160] });
</script>
<template>
  <NanaFrame minWidth="120" maxWidth="400" minHeight="80" maxHeight="200" flexGrow="1" flexShrink="0">
    <Col maxItems="5">
      <Text maxLines="2">Hello</Text>
      <RichText :bind="dialogue.document" revealMode="lyrics_word_sync" maxLines="2" />
      <NanaProgress :value="media.progress" :maxBind="media.duration_ms" progressVariant="accent" />
      <NanaAvatar :avatarUrl="dialogue.portrait" :avatarName="dialogue.speaker.name" />
      <DisplayTrack singleLine>
        <RichTextReveal :bind="dialogue.document" revealMode="instant" followOverflow />
      </DisplayTrack>
    </Col>
  </NanaFrame>
</template>
"#;
        let kebab_sfc = r#"<script setup>
defineMeta({ name: "Camel", default_size: [400, 160] });
</script>
<template>
  <NanaFrame min-width="120" max-width="400" min-height="80" max-height="200" flex-grow="1" flex-shrink="0">
    <Col max-items="5">
      <Text max-lines="2">Hello</Text>
      <RichText :bind="dialogue.document" reveal-mode="lyrics_word_sync" max-lines="2" />
      <NanaProgress :value="media.progress" :max-bind="media.duration_ms" progress-variant="accent" />
      <NanaAvatar :avatar-url="dialogue.portrait" :avatar-name="dialogue.speaker.name" />
      <DisplayTrack single-line>
        <RichTextReveal :bind="dialogue.document" reveal-mode="instant" follow-overflow />
      </DisplayTrack>
    </Col>
  </NanaFrame>
</template>
"#;
        let camel = compile_sfc("camel.vue", camel_sfc).expect("camelCase SFC compiles");
        let kebab = compile_sfc("kebab.vue", kebab_sfc).expect("kebab-case SFC compiles");
        assert_eq!(camel.spec.root, kebab.spec.root);
    }
}
