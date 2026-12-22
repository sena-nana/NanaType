//! Skin-declared user parameters.
//!
//! A skin lists `[params.<id>]` with a type, a default and limits. Any other
//! field may then hold `{ param = "<id>" }`, and a shader may bind params to
//! uniform slots (`shaders.<id>.bindings`). Loading compiles every placeholder
//! into a [`ParamSite`] while keeping the raw merged TOML table; Stage-2
//! [`crate::lower_skin`] substitutes values directly onto the raw table so
//! `surfaces.*.inherits` and design system token inheritance cascade cleanly
//! with zero runtime struct reflection.

use std::collections::BTreeMap;
use std::sync::Arc;

use nanatype_model::{ParamValue, Rgba8};
pub use nanatype_template::params::{
    ParamCheck, ParamGroupListing, ParamSet, ParamType, PresetSpec, Resolved, Schema, read_schema,
    validate_schema,
};
use toml::{Table, Value};

use crate::load::{SkinDiagnostic, validate_values};
use crate::lower::{SkinLoweringOptions, lower_skin, lower_table};
use crate::manifest::{Skin, ThemeColor};
use crate::prepared::PreparedSkin;

/// Top-level tables that declare params rather than consume them.
const SCHEMA_ROOTS: [&str; 4] = ["params", "param_groups", "presets", "param_checks"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Seg {
    Key(String),
    Index(usize),
}

/// A field holding `{ param = "<id>" }`, as a path from the manifest root.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParamSite {
    pub(crate) path: Vec<Seg>,
    pub param: String,
    /// The field is an integer in the manifest, so numbers are rounded.
    pub(crate) integer: bool,
}

fn path_string(path: &[Seg]) -> String {
    let mut out = String::new();
    for seg in path {
        if !out.is_empty() {
            out.push('.');
        }
        match seg {
            Seg::Key(k) => out.push_str(k),
            Seg::Index(i) => out.push_str(&i.to_string()),
        }
    }
    out
}

/// True when `{ param = … }` may not stand at `path`.
fn forbidden(path: &[Seg]) -> bool {
    let key = |i: usize| match path.get(i) {
        Some(Seg::Key(k)) => Some(k.as_str()),
        _ => None,
    };
    if matches!(key(0), Some("fonts" | "sounds" | "pipelines" | "materials")) {
        return true;
    }
    if key(0) == Some("shaders") {
        let allowed = (key(2) == Some("intensity") && path.len() == 3)
            || (key(2) == Some("params") && path.len() == 4);
        return !allowed;
    }
    if key(0) == Some("dialogue") && key(1) == Some("responsive") && key(2) == Some("rules") {
        return true;
    }
    path.iter().any(|seg| {
        matches!(seg, Seg::Key(k) if matches!(k.as_str(), "image" | "file" | "source" | "textures" | "families" | "font_family"))
    })
}

/// Write `leaf` at `path`, creating missing tables on the way.
pub(crate) fn assign(table: &mut Table, path: &[Seg], leaf: Value) -> bool {
    let Some((Seg::Key(first), rest)) = path.split_first() else {
        return false;
    };
    if rest.is_empty() {
        table.insert(first.clone(), leaf);
        return true;
    }
    let next = table.entry(first.clone()).or_insert_with(|| match rest[0] {
        Seg::Key(_) => Value::Table(Table::new()),
        Seg::Index(_) => Value::Array(Vec::new()),
    });
    assign_value(next, rest, leaf)
}

fn assign_value(value: &mut Value, path: &[Seg], leaf: Value) -> bool {
    match (path.split_first(), value) {
        (None, slot) => {
            *slot = leaf;
            true
        }
        (Some((Seg::Key(_), _)), Value::Table(t)) => assign(t, path, leaf),
        (Some((Seg::Index(i), rest)), Value::Array(a)) => match a.get_mut(*i) {
            Some(item) => assign_value(item, rest, leaf),
            None => false,
        },
        _ => false,
    }
}

/// Known integer manifest fields so non-whole numeric params are rejected at compile time.
fn is_integer_field(path: &[Seg]) -> bool {
    let last = match path.last() {
        Some(Seg::Key(k)) => k.as_str(),
        _ => return false,
    };
    matches!(
        last,
        "weight"
            | "initial_weight"
            | "name_weight"
            | "frames"
            | "ms"
            | "base_ms"
            | "space_ms"
            | "interval_ms"
            | "entrance_ms"
            | "exit_hold_ms"
            | "exit_ms"
            | "transition_ms"
            | "overflow_auto_ms"
            | "version"
            | "schema"
    )
}

/// Discover every `{ param = "<id>" }` placeholder in `value`, recording its
/// [`ParamSite`] and substituting the default into `substituted` for validation.
fn walk(
    value: &mut Value,
    path: &mut Vec<Seg>,
    schema: &Schema,
    sites: &mut Vec<ParamSite>,
    out: &mut Vec<SkinDiagnostic>,
) {
    match value {
        Value::Table(t) if t.contains_key("param") => {
            let field = path_string(path);
            let id = match (t.len(), t.get("param")) {
                (1, Some(Value::String(id))) => id.clone(),
                (1, _) => {
                    out.push(SkinDiagnostic::error(field, "`param` must name a param id"));
                    return;
                }
                _ => {
                    out.push(SkinDiagnostic::error(
                        field,
                        "a `{ param = … }` placeholder must be the whole value, with no other keys",
                    ));
                    return;
                }
            };
            let Some(spec) = schema.params.get(&id) else {
                out.push(SkinDiagnostic::error(
                    field,
                    format!("`{id}` is not a declared param"),
                ));
                return;
            };
            if forbidden(path) {
                out.push(SkinDiagnostic::error(
                    field,
                    "params cannot set files, fonts, sounds, materials, pipelines or shader sources",
                ));
                return;
            }
            let whole = spec.kind == ParamType::Number
                && [spec.min, spec.max, Some(spec.step.unwrap_or(1.0))]
                    .iter()
                    .flatten()
                    .all(|v| v.fract() == 0.0);
            let integer = is_integer_field(path) || (spec.kind == ParamType::Number && whole);
            if is_integer_field(path) && spec.kind == ParamType::Number && !whole {
                out.push(SkinDiagnostic::error(
                    field,
                    format!(
                        "this field is a whole number, so `{id}` needs whole min, max and step"
                    ),
                ));
                return;
            }
            let Some(default) = spec.default_resolved() else {
                return; // Reported by validate_schema.
            };
            *value = default.to_toml_value(integer);
            sites.push(ParamSite {
                path: path.clone(),
                param: id,
                integer,
            });
        }
        Value::Table(t) => {
            for (key, v) in t.iter_mut() {
                if path.is_empty() && (key == "meta" || SCHEMA_ROOTS.contains(&key.as_str())) {
                    continue;
                }
                path.push(Seg::Key(key.clone()));
                walk(v, path, schema, sites, out);
                path.pop();
            }
        }
        Value::Array(a) => {
            for (i, v) in a.iter_mut().enumerate() {
                path.push(Seg::Index(i));
                walk(v, path, schema, sites, out);
                path.pop();
            }
        }
        _ => {}
    }
}

/// Validate the param schema in `merged` and collect every [`ParamSite`],
/// returning a copy with default values substituted for Stage 1 parsing.
pub(crate) fn compile(
    merged: &Table,
    out: &mut Vec<SkinDiagnostic>,
) -> (Table, Arc<[ParamSite]>, BTreeMap<String, Resolved>) {
    let Some(schema) = read_schema(merged, out) else {
        return (merged.clone(), Arc::from([]), BTreeMap::new());
    };
    validate_schema(&schema, out);
    let mut sites = Vec::new();
    let mut root = Value::Table(merged.clone());
    walk(&mut root, &mut Vec::new(), &schema, &mut sites, out);
    let substituted = match root {
        Value::Table(t) => t,
        _ => merged.clone(),
    };
    let defaults = schema
        .params
        .iter()
        .filter_map(|(k, s)| Some((k.clone(), s.default_resolved()?)))
        .collect();
    (substituted, sites.into(), defaults)
}

/// Substitute `values` directly into `table` at every compiled [`ParamSite`].
pub(crate) fn substitute_into_table(
    table: &mut Table,
    sites: &[ParamSite],
    values: &BTreeMap<String, Resolved>,
) -> Result<(), String> {
    for site in sites {
        let Some(value) = values.get(&site.param) else {
            continue;
        };
        if !assign(table, &site.path, value.to_toml_value(site.integer)) {
            return Err(format!(
                "{}: the field no longer exists",
                path_string(&site.path)
            ));
        }
    }
    Ok(())
}

impl Skin {
    /// The params this skin declares.
    pub fn param_set(&self) -> ParamSet<'_> {
        ParamSet {
            params: &self.params,
            groups: &self.param_groups,
            presets: &self.presets,
        }
    }

    /// Each declared param at its default.
    pub fn param_defaults(&self) -> BTreeMap<String, Resolved> {
        self.param_set().defaults()
    }

    /// Params bound by any shader slot.
    fn bound_params(&self) -> impl Iterator<Item = &str> {
        self.shaders.values().flat_map(|s| s.bound_params())
    }

    /// `name` as a colour: a colour param's current value or a semantic colour role.
    fn check_color(&self, name: &str, values: &BTreeMap<String, Resolved>) -> Option<Rgba8> {
        match values.get(name) {
            Some(Resolved::Color(c)) => Some(*c),
            Some(_) => None,
            None => ThemeColor::parse(name)
                .filter(|c| c.as_token().is_some())
                .map(|c| self.color(c)),
        }
    }

    /// Contrast checks that fail for `values`, with the measured ratio.
    pub fn failed_checks(&self, values: &BTreeMap<String, Resolved>) -> Vec<(&ParamCheck, f32)> {
        self.param_checks
            .iter()
            .filter_map(|c| {
                let fg = self.check_color(&c.foreground, values)?;
                let bg = self.check_color(&c.background, values)?;
                let ratio = fg.contrast(bg);
                (ratio + 1e-3 < c.min).then_some((c, ratio))
            })
            .collect()
    }

    /// Presets in display order.
    pub fn ordered_presets(&self) -> Vec<(&str, &PresetSpec)> {
        self.param_set().ordered_presets()
    }

    /// Groups in display order, each with its params in order. Params without
    /// a group come last under `None`.
    pub fn ordered_params(&self) -> Vec<ParamGroupListing<'_>> {
        self.param_set().ordered_params()
    }

    /// A preset's full value set: its own values over the defaults.
    pub fn preset_values(&self, id: &str) -> Option<BTreeMap<String, Resolved>> {
        self.param_set().preset_values(id)
    }
}

/// Coerce stored values against the skin's schema. Unknown ids and values
/// that no longer fit fall back to the default with a warning.
pub fn coerce_values(
    skin: &Skin,
    values: &BTreeMap<String, ParamValue>,
    out: &mut Vec<SkinDiagnostic>,
) -> BTreeMap<String, Resolved> {
    skin.param_set().coerce(values, out)
}

/// Keep only the entries of `values` that fit `skin`'s schema and differ
/// from the default.
pub fn retain_valid(skin: &Skin, values: &mut BTreeMap<String, ParamValue>) {
    skin.param_set().retain_valid(values)
}

/// `prepared` with a user's `values` applied via pure Stage-2 lowering.
/// Values that do not fit fall back to the default; a combination the skin
/// cannot take leaves `prepared` as it was. Shader programs are shared, never recompiled.
pub fn resolve(
    prepared: &PreparedSkin,
    values: &BTreeMap<String, ParamValue>,
    app_version: &str,
) -> (PreparedSkin, Vec<SkinDiagnostic>) {
    let options = SkinLoweringOptions {
        params: Some(values.clone()),
        ..SkinLoweringOptions::default()
    };
    lower_skin(prepared, &options, app_version)
}

/// Load-time checks on a prepared skin: unused params reported, contrast checks
/// evaluated, and every extreme/preset value validated via Stage-2 lowering.
pub(crate) fn finish(prepared: &PreparedSkin, app_version: &str, out: &mut Vec<SkinDiagnostic>) {
    if prepared.params.is_empty() {
        return;
    }
    let bound: Vec<&str> = prepared.bound_params().collect();
    for id in prepared.params.keys() {
        if !bound.contains(&id.as_str())
            && !prepared.param_sites.iter().any(|s| &s.param == id)
            && !prepared.styles_with_param(id)
        {
            out.push(SkinDiagnostic::warning(
                format!("params.{id}"),
                "is not used by the stylesheet, any field or shader binding",
            ));
        }
    }
    let defaults = prepared.param_defaults();
    for (check, ratio) in prepared.failed_checks(&defaults) {
        out.push(SkinDiagnostic::warning(
            "param_checks",
            format!(
                "{} on {} is {ratio:.1}:1 at the defaults, below {}",
                check.foreground, check.background, check.min
            ),
        ));
    }

    let mut cases: Vec<(String, BTreeMap<String, Resolved>)> = Vec::new();
    for (id, spec) in &prepared.params {
        if !prepared.param_sites.iter().any(|s| &s.param == id) {
            continue;
        }
        let candidates: Vec<ParamValue> = match spec.kind {
            ParamType::Number => {
                let (min, max) = spec.range();
                vec![ParamValue::Number(min), ParamValue::Number(max)]
            }
            ParamType::Bool => vec![ParamValue::Bool(false), ParamValue::Bool(true)],
            ParamType::Enum => spec
                .options
                .iter()
                .map(|o| ParamValue::Text(o.id.clone()))
                .collect(),
            ParamType::Text => {
                let mut v = vec![ParamValue::Text("龘".repeat(spec.max_len() as usize))];
                if spec.allow_empty == Some(true) {
                    v.push(ParamValue::Text(String::new()));
                }
                v
            }
            ParamType::Color => Vec::new(),
        };
        for value in candidates {
            if let Ok(r) = spec.coerce(&value) {
                let mut values = defaults.clone();
                values.insert(id.clone(), r);
                cases.push((format!("params.{id} = {}", display(&value)), values));
            }
        }
    }
    for id in prepared.presets.keys() {
        if let Some(values) = prepared.preset_values(id) {
            for (check, ratio) in prepared.failed_checks(&values) {
                out.push(SkinDiagnostic::warning(
                    format!("presets.{id}"),
                    format!(
                        "{} on {} is {ratio:.1}:1, below {}",
                        check.foreground, check.background, check.min
                    ),
                ));
            }
            if !prepared.param_sites.is_empty() {
                cases.push((format!("preset `{id}`"), values));
            }
        }
    }

    let Some(raw_table) = &prepared.raw_table else {
        return;
    };
    let files: Vec<String> = prepared
        .referenced_files()
        .iter()
        .map(|(_, p, _)| (*p).to_owned())
        .collect();
    let opts = SkinLoweringOptions::default();
    for (case, values) in cases {
        let mut case_diags = Vec::new();
        let lowered = match lower_table(
            raw_table,
            &prepared.param_sites,
            &values,
            &opts,
            &mut case_diags,
        ) {
            Ok(v) => v,
            Err(e) => {
                out.push(SkinDiagnostic::error("params", format!("with {case}: {e}")));
                continue;
            }
        };
        let mut variant = PreparedSkin {
            skin: lowered.skin,
            param_values: Arc::new(values.clone()),
            authored_design_system: lowered.design_system.map(Arc::new),
            raw_table: prepared.raw_table.clone(),
            style: prepared.style.clone(),
            part_registry: prepared.part_registry.clone(),
            shader_plan: prepared.shader_plan.clone(),
            templates: prepared.templates.clone(),
            ..PreparedSkin::default()
        };
        case_diags.extend(variant.rebuild_style());
        validate_values(&variant, app_version, &mut case_diags);
        for d in case_diags
            .into_iter()
            .filter(|d| d.severity == crate::Severity::Error)
        {
            out.push(SkinDiagnostic::error(
                d.field,
                format!("with {case}: {}", d.message),
            ));
        }
        let variant_files: Vec<&str> = variant
            .referenced_files()
            .iter()
            .map(|(_, p, _)| *p)
            .collect();
        if variant_files != files.iter().map(String::as_str).collect::<Vec<_>>() {
            out.push(SkinDiagnostic::error(
                "params",
                format!("with {case}: params must not change the files a skin uses"),
            ));
        }
    }
}

fn display(value: &ParamValue) -> String {
    match value {
        ParamValue::Bool(b) => b.to_string(),
        ParamValue::Number(n) => n.to_string(),
        ParamValue::Text(t) => format!("\"{t}\""),
    }
}

/// Put the placeholders back into a serialized skin table, for export.
pub(crate) fn restore_placeholders(table: &mut Table, sites: &[ParamSite]) {
    for site in sites {
        let mut placeholder = Table::new();
        placeholder.insert("param".into(), Value::String(site.param.clone()));
        assign(table, &site.path, Value::Table(placeholder));
    }
}

#[cfg(test)]
mod tests;
