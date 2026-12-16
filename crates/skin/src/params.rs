//! Skin-declared user parameters.
//!
//! A skin lists `[params.<id>]` with a type, a default and limits. Any other
//! field may then hold `{ param = "<id>" }`, and a shader may bind params to
//! uniform slots (`shaders.<id>.bindings`). Loading compiles every placeholder
//! into a [`ParamSite`] and substitutes the default, so the skin validates as a
//! plain manifest; [`resolve`] later writes a user's values into the same sites.
//! Params never name files: placeholders under fonts, sounds, images or shader
//! sources are refused, so a user's value cannot change what the skin loads.

use std::collections::BTreeMap;
use std::sync::Arc;

use nanatype_model::{ParamValue, Rgba8};
pub use nanatype_template::params::{
    ParamCheck, ParamGroupListing, ParamSet, ParamType, PresetSpec, Resolved, Schema, read_schema,
    validate_schema,
};
use toml::{Table, Value};

use crate::load::{SkinDiagnostic, validate_values};
use crate::manifest::{ColorRef, ColorRole, Skin};

mod patch;
use patch::PatchField;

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
    path: Vec<Seg>,
    pub param: String,
    /// The field is an integer in the manifest, so numbers are rounded.
    integer: bool,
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

/// The value at `path` in `table`, if every step exists.
fn lookup<'a>(table: &'a Table, path: &[Seg]) -> Option<&'a Value> {
    let (first, rest) = path.split_first()?;
    let Seg::Key(k) = first else { return None };
    let mut value = table.get(k)?;
    for seg in rest {
        value = match (seg, value) {
            (Seg::Key(k), Value::Table(t)) => t.get(k)?,
            (Seg::Index(i), Value::Array(a)) => a.get(*i)?,
            _ => return None,
        };
    }
    Some(value)
}

/// Write `leaf` at `path`, creating missing tables on the way.
fn assign(table: &mut Table, path: &[Seg], leaf: Value) -> bool {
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

fn kind_matches(kind: ParamType, existing: &Value) -> bool {
    match kind {
        ParamType::Number => matches!(existing, Value::Integer(_) | Value::Float(_)),
        ParamType::Bool => matches!(existing, Value::Boolean(_)),
        ParamType::Color | ParamType::Enum | ParamType::Text => {
            matches!(existing, Value::String(_))
        }
    }
}

/// Replace every placeholder in `value` with the param's default, recording
/// where each one stood.
fn walk(
    value: &mut Value,
    path: &mut Vec<Seg>,
    schema: &Schema,
    defaults: &Table,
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
            let existing = lookup(defaults, path);
            if let Some(existing) = existing
                && !kind_matches(spec.kind, existing)
            {
                out.push(SkinDiagnostic::error(
                    field,
                    format!("a {} param cannot fill this field", spec.kind.name()),
                ));
                return;
            }
            // Whole-number params stay integers where the field's type is
            // unknown (arrays, absent options): floats parse into neither
            // integer fields nor, here, anything else that a whole number
            // would not.
            let whole = spec.kind == ParamType::Number
                && [spec.min, spec.max, Some(spec.step.unwrap_or(1.0))]
                    .iter()
                    .flatten()
                    .all(|v| v.fract() == 0.0);
            let integer = match existing {
                Some(v) => matches!(v, Value::Integer(_)),
                None => whole,
            };
            if integer && spec.kind == ParamType::Number && !whole {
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
                walk(v, path, schema, defaults, sites, out);
                path.pop();
            }
        }
        Value::Array(a) => {
            for (i, v) in a.iter_mut().enumerate() {
                path.push(Seg::Index(i));
                walk(v, path, schema, defaults, sites, out);
                path.pop();
            }
        }
        _ => {}
    }
}

/// Validate the param schema in `merged` and replace its placeholders with
/// defaults. Run between responsive expansion and deserialization.
pub(crate) fn compile(
    merged: &mut Table,
    defaults: &Table,
    out: &mut Vec<SkinDiagnostic>,
) -> Arc<[ParamSite]> {
    let Some(schema) = read_schema(merged, out) else {
        return Arc::from([]);
    };
    validate_schema(&schema, out);
    let mut sites = Vec::new();
    let mut root = Value::Table(std::mem::take(merged));
    walk(
        &mut root,
        &mut Vec::new(),
        &schema,
        defaults,
        &mut sites,
        out,
    );
    if let Value::Table(t) = root {
        *merged = t;
    }
    sites.into()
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

    /// `name` as a colour: a colour param's current value or a colour role.
    fn check_color(&self, name: &str, values: &BTreeMap<String, Resolved>) -> Option<Rgba8> {
        match values.get(name) {
            Some(Resolved::Color(c)) => Some(*c),
            Some(_) => None,
            None => ColorRole::parse(name).map(|r| self.color(ColorRef::Role(r))),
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

/// `skin` with `values` written directly into its typed param sites without
/// round-tripping through `toml::Value`.
fn apply(skin: &Skin, values: &BTreeMap<String, Resolved>) -> Result<Skin, String> {
    let mut out = skin.clone();
    for site in skin.param_sites.iter() {
        let Some(value) = values.get(&site.param) else {
            continue;
        };
        if out.patch(&site.path, value, site.integer).is_err() {
            return Err(format!(
                "{}: the field no longer exists",
                path_string(&site.path)
            ));
        }
    }
    out.param_values = Arc::new(values.clone());
    crate::lower::finalize_skin(&mut out);
    Ok(out)
}

/// `skin` with a user's `values`. Values that do not fit fall back to the
/// default; a combination the skin cannot take leaves `skin` as it was. The
/// shader programs are shared, never recompiled.
pub fn resolve(
    skin: &Skin,
    values: &BTreeMap<String, ParamValue>,
    app_version: &str,
) -> (Skin, Vec<SkinDiagnostic>) {
    let mut diagnostics = Vec::new();
    if skin.params.is_empty() {
        return (skin.clone(), diagnostics);
    }
    let resolved = coerce_values(skin, values, &mut diagnostics);
    if *skin.param_values == resolved {
        return (skin.clone(), diagnostics);
    }
    match apply(skin, &resolved) {
        Ok(out) => {
            let mut errors = Vec::new();
            validate_values(&out, app_version, &mut errors);
            errors.retain(|d| d.severity == crate::Severity::Error);
            if errors.is_empty() {
                return (out, diagnostics);
            }
            diagnostics.extend(errors.into_iter().map(|d| {
                SkinDiagnostic::warning(d.field, format!("{}; params ignored", d.message))
            }));
        }
        Err(e) => diagnostics.push(SkinDiagnostic::warning("params", e)),
    }
    (skin.clone(), diagnostics)
}

/// Load-time checks on a deserialized skin: defaults recorded, unused params
/// reported, and every value a param can take validated where it lands.
pub(crate) fn finish(
    skin: &mut Skin,
    sites: Arc<[ParamSite]>,
    app_version: &str,
    out: &mut Vec<SkinDiagnostic>,
) {
    skin.param_sites = sites;
    skin.param_values = Arc::new(skin.param_defaults());
    if skin.params.is_empty() {
        return;
    }
    let bound: Vec<&str> = skin.bound_params().collect();
    for id in skin.params.keys() {
        if !bound.contains(&id.as_str()) && !skin.param_sites.iter().any(|s| &s.param == id) {
            out.push(SkinDiagnostic::warning(
                format!("params.{id}"),
                "is not used by any field or shader binding",
            ));
        }
    }
    let defaults = skin.param_defaults();
    for (check, ratio) in skin.failed_checks(&defaults) {
        out.push(SkinDiagnostic::warning(
            "param_checks",
            format!(
                "{} on {} is {ratio:.1}:1 at the defaults, below {}",
                check.foreground, check.background, check.min
            ),
        ));
    }
    // Every extreme a param can take, one param at a time, then each preset.
    let mut cases: Vec<(String, BTreeMap<String, Resolved>)> = Vec::new();
    for (id, spec) in &skin.params {
        if !skin.param_sites.iter().any(|s| &s.param == id) {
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
            ParamType::Color => Vec::new(), // Every colour fits a colour field.
        };
        for value in candidates {
            if let Ok(r) = spec.coerce(&value) {
                let mut values = defaults.clone();
                values.insert(id.clone(), r);
                cases.push((format!("params.{id} = {}", display(&value)), values));
            }
        }
    }
    for id in skin.presets.keys() {
        if let Some(values) = skin.preset_values(id) {
            for (check, ratio) in skin.failed_checks(&values) {
                out.push(SkinDiagnostic::warning(
                    format!("presets.{id}"),
                    format!(
                        "{} on {} is {ratio:.1}:1, below {}",
                        check.foreground, check.background, check.min
                    ),
                ));
            }
            if !skin.param_sites.is_empty() {
                cases.push((format!("preset `{id}`"), values));
            }
        }
    }
    let files: Vec<String> = skin
        .referenced_files()
        .iter()
        .map(|(_, p, _)| (*p).to_owned())
        .collect();
    for (case, values) in cases {
        let variant = match apply(skin, &values) {
            Ok(v) => v,
            Err(e) => {
                out.push(SkinDiagnostic::error("params", format!("with {case}: {e}")));
                continue;
            }
        };
        let mut errors = Vec::new();
        validate_values(&variant, app_version, &mut errors);
        for d in errors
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

/// Put the placeholders back into a serialized skin, for export.
pub(crate) fn restore_placeholders(table: &mut Table, sites: &[ParamSite]) {
    for site in sites {
        let mut placeholder = Table::new();
        placeholder.insert("param".into(), Value::String(site.param.clone()));
        assign(table, &site.path, Value::Table(placeholder));
    }
}

#[cfg(test)]
mod tests;
