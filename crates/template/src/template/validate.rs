//! Static validation of compiled scene templates, bindings, layouts, and bounds.

use std::collections::{BTreeMap, HashSet};

use crate::bindings::{
    BindingKind, BindingNamespace, BindingPath, TextPart, TextTemplate, host_binding_kind,
};
use crate::params::{ParamSpec, ParamType, validate_schema};
use crate::skin_kit::KitComponent;
use crate::style::in_range;
use nanatype_pkg::{SkinDiagnostic, clean_resource_path, valid_id};

use super::ir::{
    ImageSource, KitPropValue, NodeLayout, SizeSpec, TemplateNode, TemplateNodeKind, TemplateSpec,
};
use super::{MAX_CONDITION_DEPTH, MAX_TEMPLATE_DEPTH, MAX_TEMPLATE_NODES};

/// Validate a template identifier, accepting either unslashed IDs (e.g.
/// `nanatype.now_playing`, `custom_card`) or package-namespaced IDs
/// (`<pkg_id>/<stem>`).
pub fn valid_template_id(id: &str) -> bool {
    if let Some((pkg, stem)) = id.split_once('/') {
        !stem.contains('/') && valid_id(pkg) && valid_id(stem)
    } else {
        valid_id(id)
    }
}

pub fn validate_template(
    id: &str,
    spec: &TemplateSpec,
    skin_params: &BTreeMap<String, ParamSpec>,
    out: &mut Vec<SkinDiagnostic>,
) {
    validate_template_inner(id, spec, Some(skin_params), out);
}

/// Validate a standalone `.vue` template before skin params are merged.
///
/// Template-local `param.*` bindings are checked against `spec.params`, while
/// undeclared `param.*` references are deferred until skin validation checks
/// them against `&skin.params`.
pub fn validate_template_without_skin_params(
    id: &str,
    spec: &TemplateSpec,
    out: &mut Vec<SkinDiagnostic>,
) {
    validate_template_inner(id, spec, None, out);
}

fn validate_template_inner(
    id: &str,
    spec: &TemplateSpec,
    skin_params: Option<&BTreeMap<String, ParamSpec>>,
    out: &mut Vec<SkinDiagnostic>,
) {
    let prefix = format!("templates.{id}");
    // A bound field must stay valid across its param's whole range.
    if let Some(binding) = &spec.typed_param_binding {
        for problem in binding.check_range(spec, id) {
            out.push(SkinDiagnostic::error(prefix.clone(), problem));
        }
    }
    if !valid_template_id(id) {
        out.push(SkinDiagnostic::error(
            format!("{prefix}.id"),
            "template id must be valid `<id>` or `<pkg_id>/<stem>`",
        ));
    }
    if let Some(over) = &spec.overrides
        && !valid_template_id(over)
    {
        out.push(SkinDiagnostic::error(
            format!("{prefix}.overrides"),
            "overrides target must be a valid template id",
        ));
    }
    if !in_range(spec.default_size[0], 160.0, 4096.0)
        || !in_range(spec.default_size[1], 48.0, 4096.0)
    {
        out.push(SkinDiagnostic::error(
            format!("{prefix}.default_size"),
            "default_size must be 160–4096 × 48–4096",
        ));
    }
    if !in_range(spec.overscan, 0.0, 256.0) {
        out.push(SkinDiagnostic::error(
            format!("{prefix}.overscan"),
            "overscan must be 0–256",
        ));
    }

    // Validate template-level params schema
    if !spec.params.is_empty() || !spec.param_groups.is_empty() || !spec.presets.is_empty() {
        let param_schema = crate::params::Schema {
            params: spec.params.clone(),
            groups: spec.param_groups.clone(),
            presets: spec.presets.clone(),
            checks: Vec::new(),
        };
        validate_schema(&param_schema, out);
    }

    let ctx = ValidationCtx {
        template_params: &spec.params,
        skin_params,
    };
    validate_tree(&format!("{prefix}.root"), &spec.root, &ctx, out);
}

struct ValidationCtx<'a> {
    template_params: &'a BTreeMap<String, ParamSpec>,
    skin_params: Option<&'a BTreeMap<String, ParamSpec>>,
}

impl ValidationCtx<'_> {
    fn resolve_binding_kind(
        &self,
        path: &BindingPath,
        inside_list: bool,
    ) -> Result<BindingKind, String> {
        match path.namespace() {
            BindingNamespace::Param => {
                let id = path
                    .param_id()
                    .ok_or_else(|| format!("invalid param binding `{path}`"))?;
                if let Some(spec) = self.template_params.get(id) {
                    return Ok(param_binding_kind(spec.kind));
                }
                match self.skin_params {
                    Some(skin_params) => {
                        let spec = skin_params
                            .get(id)
                            .ok_or_else(|| format!("undeclared param `{id}` in `{path}`"))?;
                        Ok(param_binding_kind(spec.kind))
                    }
                    None => Ok(BindingKind::Any),
                }
            }
            BindingNamespace::Item => {
                if !inside_list {
                    return Err(format!("`{path}` is only valid inside a list item subtree"));
                }
                Ok(BindingKind::Any)
            }
            BindingNamespace::Plugin => {
                let Some((pkg, key)) = path.plugin_parts() else {
                    return Err(format!("invalid plugin binding `{path}`"));
                };
                if pkg.is_empty() || key.is_empty() || !valid_id(pkg) {
                    return Err(format!("invalid plugin package id `{pkg}` in `{path}`"));
                }
                Ok(BindingKind::Any)
            }
            BindingNamespace::State => Ok(BindingKind::Any),
            _ => host_binding_kind(path.as_str())
                .ok_or_else(|| format!("unknown host binding path `{path}`")),
        }
    }
}

fn param_binding_kind(kind: ParamType) -> BindingKind {
    match kind {
        ParamType::Number => BindingKind::Number,
        ParamType::Color => BindingKind::Color,
        ParamType::Bool => BindingKind::Bool,
        ParamType::Enum | ParamType::Text => BindingKind::String,
    }
}

fn validate_tree(
    prefix: &str,
    root: &TemplateNode,
    ctx: &ValidationCtx<'_>,
    out: &mut Vec<SkinDiagnostic>,
) {
    let mut seen_ids = HashSet::new();
    let mut node_count = 0usize;
    validate_node(
        prefix,
        root,
        1,
        false,
        &mut node_count,
        &mut seen_ids,
        ctx,
        out,
    );
}

#[allow(clippy::too_many_arguments)]
fn validate_node<'a>(
    prefix: &str,
    node: &'a TemplateNode,
    depth: usize,
    inside_list: bool,
    node_count: &mut usize,
    seen_ids: &mut HashSet<&'a str>,
    ctx: &ValidationCtx<'_>,
    out: &mut Vec<SkinDiagnostic>,
) {
    *node_count += 1;
    if *node_count > MAX_TEMPLATE_NODES {
        if *node_count == MAX_TEMPLATE_NODES + 1 {
            out.push(SkinDiagnostic::error(
                prefix,
                format!("template exceeds {MAX_TEMPLATE_NODES} nodes"),
            ));
        }
        return;
    }
    if depth > MAX_TEMPLATE_DEPTH {
        out.push(SkinDiagnostic::error(
            prefix,
            format!("template nesting exceeds depth {MAX_TEMPLATE_DEPTH}"),
        ));
        return;
    }
    if let Some(id) = node.id() {
        if id.trim().is_empty() || id.len() > 64 {
            out.push(SkinDiagnostic::error(
                format!("{prefix}.id"),
                "node id must be 1–64 characters",
            ));
        } else if !seen_ids.insert(id) {
            out.push(SkinDiagnostic::error(
                format!("{prefix}.id"),
                format!("duplicate node id `{id}`"),
            ));
        }
    }
    if let Some(cond) = node.when() {
        if cond.depth() > MAX_CONDITION_DEPTH {
            out.push(SkinDiagnostic::error(
                format!("{prefix}.when"),
                format!("condition nesting exceeds depth {MAX_CONDITION_DEPTH}"),
            ));
        }
        let mut paths = Vec::new();
        cond.collect_paths(&mut paths);
        for p in paths {
            if let Err(err) = ctx.resolve_binding_kind(p, inside_list) {
                out.push(SkinDiagnostic::error(format!("{prefix}.when"), err));
            }
        }
    }
    validate_layout(&format!("{prefix}.layout"), node.layout(), out);

    match &node.kind {
        TemplateNodeKind::Box { children, .. } => {
            for (i, c) in children.iter().enumerate() {
                validate_node(
                    &format!("{prefix}.children.{i}"),
                    c,
                    depth + 1,
                    inside_list,
                    node_count,
                    seen_ids,
                    ctx,
                    out,
                );
            }
        }
        TemplateNodeKind::Row { gap, children, .. }
        | TemplateNodeKind::Column { gap, children, .. } => {
            if !in_range(*gap, 0.0, 512.0) {
                out.push(SkinDiagnostic::error(
                    format!("{prefix}.gap"),
                    "gap must be 0–512",
                ));
            }
            for (i, c) in children.iter().enumerate() {
                validate_node(
                    &format!("{prefix}.children.{i}"),
                    c,
                    depth + 1,
                    inside_list,
                    node_count,
                    seen_ids,
                    ctx,
                    out,
                );
            }
        }
        TemplateNodeKind::Marquee {
            speed,
            gap,
            children,
            ..
        } => {
            if !in_range(*speed, 0.0, 2000.0) {
                out.push(SkinDiagnostic::error(
                    format!("{prefix}.speed"),
                    "speed must be 0–2000 pixels a second",
                ));
            }
            if !in_range(*gap, 0.0, 2048.0) {
                out.push(SkinDiagnostic::error(
                    format!("{prefix}.gap"),
                    "gap must be 0–2048",
                ));
            }
            for (i, c) in children.iter().enumerate() {
                validate_node(
                    &format!("{prefix}.children.{i}"),
                    c,
                    depth + 1,
                    inside_list,
                    node_count,
                    seen_ids,
                    ctx,
                    out,
                );
            }
        }
        TemplateNodeKind::Text { text, size, .. } => {
            validate_text_template(&format!("{prefix}.text"), text, inside_list, ctx, out);
            if let Some(sz) = size
                && !in_range(*sz, 4.0, 400.0)
            {
                out.push(SkinDiagnostic::error(
                    format!("{prefix}.size"),
                    "font size must be 4–400",
                ));
            }
        }
        TemplateNodeKind::RichText { bind, .. } => {
            match ctx.resolve_binding_kind(bind, inside_list) {
                Ok(kind) if kind.matches(BindingKind::RichDocument) => {}
                Ok(kind) => out.push(SkinDiagnostic::error(
                    format!("{prefix}.bind"),
                    format!("binding `{bind}` has kind {kind:?}, expected rich document or string"),
                )),
                Err(err) => out.push(SkinDiagnostic::error(format!("{prefix}.bind"), err)),
            }
        }
        TemplateNodeKind::Image {
            source,
            radius,
            fallback,
            ..
        } => {
            match source {
                ImageSource::Asset(path) => {
                    if let Err(err) = clean_resource_path(path) {
                        out.push(SkinDiagnostic::error(
                            format!("{prefix}.source"),
                            err.to_string(),
                        ));
                    }
                }
                ImageSource::Bind(bind) => match ctx.resolve_binding_kind(bind, inside_list) {
                    Ok(kind) if kind.matches(BindingKind::Image) => {}
                    Ok(kind) => out.push(SkinDiagnostic::error(
                        format!("{prefix}.source"),
                        format!("binding `{bind}` has kind {kind:?}, expected image"),
                    )),
                    Err(err) => out.push(SkinDiagnostic::error(format!("{prefix}.source"), err)),
                },
            }
            if !in_range(*radius, 0.0, 2000.0) {
                out.push(SkinDiagnostic::error(
                    format!("{prefix}.radius"),
                    "radius must be 0–2000",
                ));
            }
            if let Some(fb) = fallback
                && let Err(err) = clean_resource_path(fb)
            {
                out.push(SkinDiagnostic::error(
                    format!("{prefix}.fallback"),
                    err.to_string(),
                ));
            }
        }
        TemplateNodeKind::List {
            bind,
            key_expr,
            gap,
            item,
            ..
        } => {
            match ctx.resolve_binding_kind(bind, inside_list) {
                Ok(kind) if kind.matches(BindingKind::List) => {}
                Ok(kind) => out.push(SkinDiagnostic::error(
                    format!("{prefix}.bind"),
                    format!("binding `{bind}` has kind {kind:?}, expected list"),
                )),
                Err(err) => out.push(SkinDiagnostic::error(format!("{prefix}.bind"), err)),
            }
            if let Some(key) = key_expr {
                let trimmed = key.trim();
                if trimmed.is_empty() {
                    out.push(SkinDiagnostic::error(
                        format!("{prefix}.key_expr"),
                        "list `:key` expression cannot be empty",
                    ));
                } else if trimmed.starts_with("item.")
                    && let Err(err) = BindingPath::parse(trimmed)
                {
                    out.push(SkinDiagnostic::error(format!("{prefix}.key_expr"), err));
                }
            }
            if !in_range(*gap, 0.0, 512.0) {
                out.push(SkinDiagnostic::error(
                    format!("{prefix}.gap"),
                    "gap must be 0–512",
                ));
            }
            validate_node(
                &format!("{prefix}.item"),
                item,
                depth + 1,
                true,
                node_count,
                seen_ids,
                ctx,
                out,
            );
        }
        TemplateNodeKind::KitComponent {
            component,
            variant,
            props,
            slots,
            actions,
            ..
        } => {
            if let Some(v) = variant
                && (v.trim().is_empty() || v.len() > 32)
            {
                out.push(SkinDiagnostic::error(
                    format!("{prefix}.variant"),
                    "kit component variant must be 1–32 characters",
                ));
            }
            for (k, val) in props {
                match val {
                    KitPropValue::Bind(p) => match ctx.resolve_binding_kind(p, inside_list) {
                        Ok(kind) => {
                            if *component == KitComponent::NanaProgress
                                && k == "value"
                                && !kind.matches(BindingKind::Progress)
                            {
                                out.push(SkinDiagnostic::error(
                                        format!("{prefix}.props.{k}"),
                                        format!(
                                            "binding `{p}` has kind {kind:?}, expected progress or number"
                                        ),
                                    ));
                            }
                        }
                        Err(err) => {
                            out.push(SkinDiagnostic::error(format!("{prefix}.props.{k}"), err))
                        }
                    },
                    KitPropValue::Text(tmpl) => {
                        validate_text_template(
                            &format!("{prefix}.props.{k}"),
                            tmpl,
                            inside_list,
                            ctx,
                            out,
                        );
                    }
                    KitPropValue::Number(_) | KitPropValue::Bool(_) => {}
                }
            }
            for (ev, handler) in actions {
                if ev != "click" {
                    out.push(SkinDiagnostic::error(
                        format!("{prefix}.actions"),
                        format!("unsupported action event `{ev}`; only `click` is supported"),
                    ));
                } else if handler.trim().is_empty() {
                    out.push(SkinDiagnostic::error(
                        format!("{prefix}.actions"),
                        "action event and handler name must be non-empty",
                    ));
                }
            }
            for (slot_name, children) in slots {
                if slot_name.trim().is_empty() {
                    out.push(SkinDiagnostic::error(
                        format!("{prefix}.slots"),
                        "slot name cannot be empty",
                    ));
                }
                for (i, c) in children.iter().enumerate() {
                    validate_node(
                        &format!("{prefix}.slots.{slot_name}.{i}"),
                        c,
                        depth + 1,
                        inside_list,
                        node_count,
                        seen_ids,
                        ctx,
                        out,
                    );
                }
            }
        }
        TemplateNodeKind::LegacyHostStage {
            variant,
            props,
            slots,
            ..
        } => {
            if let Some(v) = variant
                && (v.trim().is_empty() || v.len() > 32)
            {
                out.push(SkinDiagnostic::error(
                    format!("{prefix}.variant"),
                    "host stage variant must be 1–32 characters",
                ));
            }
            for (k, val) in props {
                match val {
                    KitPropValue::Bind(p) => {
                        if let Err(err) = ctx.resolve_binding_kind(p, inside_list) {
                            out.push(SkinDiagnostic::error(format!("{prefix}.props.{k}"), err));
                        }
                    }
                    KitPropValue::Text(tmpl) => {
                        validate_text_template(
                            &format!("{prefix}.props.{k}"),
                            tmpl,
                            inside_list,
                            ctx,
                            out,
                        );
                    }
                    KitPropValue::Number(_) | KitPropValue::Bool(_) => {}
                }
            }
            for (slot_name, children) in slots {
                for (i, c) in children.iter().enumerate() {
                    validate_node(
                        &format!("{prefix}.slots.{slot_name}.{i}"),
                        c,
                        depth + 1,
                        inside_list,
                        node_count,
                        seen_ids,
                        ctx,
                        out,
                    );
                }
            }
        }
    }
}

fn validate_text_template(
    field: &str,
    tmpl: &TextTemplate,
    inside_list: bool,
    ctx: &ValidationCtx<'_>,
    out: &mut Vec<SkinDiagnostic>,
) {
    match tmpl.try_parts() {
        Ok(parts) => {
            for part in parts {
                if let TextPart::Binding { path, .. } = part
                    && let Err(err) = ctx.resolve_binding_kind(path, inside_list)
                {
                    out.push(SkinDiagnostic::error(field, err));
                }
            }
        }
        Err(err) => out.push(SkinDiagnostic::error(field, err.to_owned())),
    }
}

fn validate_layout(field: &str, l: &NodeLayout, out: &mut Vec<SkinDiagnostic>) {
    for (name, s) in [("width", l.width), ("height", l.height)] {
        if let Some(spec) = s {
            let ok = match spec {
                SizeSpec::Auto | SizeSpec::Fill => true,
                SizeSpec::Px(v) => in_range(v, 0.0, 8192.0),
                SizeSpec::Percent(v) => in_range(v, 0.0, 400.0),
            };
            if !ok {
                out.push(SkinDiagnostic::error(
                    format!("{field}.{name}"),
                    "size must be 0–8192 px or 0–400%",
                ));
            }
        }
    }
    for (name, v) in [
        ("min_width", l.min_width),
        ("max_width", l.max_width),
        ("min_height", l.min_height),
        ("max_height", l.max_height),
    ] {
        if v.is_some_and(|x| !in_range(x, 0.0, 8192.0)) {
            out.push(SkinDiagnostic::error(
                format!("{field}.{name}"),
                "must be 0–8192",
            ));
        }
    }
    if l.padding.is_some_and(|p| !p.all_in_range(0.0, 1024.0)) {
        out.push(SkinDiagnostic::error(
            format!("{field}.padding"),
            "must be 0–1024",
        ));
    }
    if l.margin.is_some_and(|m| !m.all_in_range(-1024.0, 1024.0)) {
        out.push(SkinDiagnostic::error(
            format!("{field}.margin"),
            "must be -1024–1024",
        ));
    }
    if l.inset.is_some_and(|i| !i.all_in_range(-4096.0, 4096.0)) {
        out.push(SkinDiagnostic::error(
            format!("{field}.inset"),
            "must be -4096–4096",
        ));
    }
    if !in_range(l.opacity, 0.0, 1.0) {
        out.push(SkinDiagnostic::error(
            format!("{field}.opacity"),
            "must be 0–1",
        ));
    }
    if !in_range(l.rotate, -360.0, 360.0) {
        out.push(SkinDiagnostic::error(
            format!("{field}.rotate"),
            "must be -360–360",
        ));
    }
}
