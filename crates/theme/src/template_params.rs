//! Template fields bound to the template's own params.
//!
//! `[params.<id>]` declares what a user may change in a template; besides
//! `{param.<id>}` in text and `param.<id>` in conditions, almost any field of
//! `root` or `responsive` may hold `{ param = "<id>" }` — a text size, a gap,
//! a colour, an alignment, a scroll speed. Loading replaces each placeholder
//! with the param's default and remembers where it stood, so the template
//! validates as a plain one; [`TemplateParamBinding::apply`] later writes a
//! user's values into the same places. The same syntax as skin params.
//!
//! Fields that pick data or code stay fixed: bindings, conditions, image
//! sources, list items' `bind`, plugin components, shaders and ids.

use std::collections::BTreeMap;

use nanatype_model::ParamValue;
use toml::{Table, Value};

use crate::TemplateSpec;
use crate::params::{ParamSpec, ParamType};

#[derive(Debug, Clone, PartialEq, Eq)]
enum Seg {
    Key(String),
    Index(usize),
}

#[derive(Debug, Clone, PartialEq)]
struct Site {
    path: Vec<Seg>,
    param: String,
    /// Numbers are written as whole numbers (the param only takes them).
    integer: bool,
}

/// Where a template's placeholders stand, and the template with every one
/// filled by its default.
#[derive(Debug, Clone)]
pub struct TemplateParamBinding {
    raw: Table,
    sites: Vec<Site>,
}

/// Two bindings are the same when the same fields follow the same params;
/// `raw` is only the template it came from, written out.
impl PartialEq for TemplateParamBinding {
    fn eq(&self, other: &Self) -> bool {
        self.sites == other.sites
    }
}

/// Keys whose value picks data, code or identity rather than looks.
const FIXED_KEYS: &[&str] = &[
    "kind",
    "id",
    "when",
    "bind",
    "value",
    "max_bind",
    "source",
    "fallback",
    "plugin",
    "component",
    "props",
    "effect",
    "dynamic_textures",
    "active",
];

/// Only these top-level tables hold fields a param may set.
const BOUND_ROOTS: &[&str] = &["root", "responsive"];

fn path_string(path: &[Seg]) -> String {
    path.iter()
        .map(|s| match s {
            Seg::Key(k) => k.clone(),
            Seg::Index(i) => i.to_string(),
        })
        .collect::<Vec<_>>()
        .join(".")
}

fn whole_numbers(spec: &ParamSpec) -> bool {
    [spec.min, spec.max, Some(spec.step.unwrap_or(1.0))]
        .iter()
        .flatten()
        .all(|v| v.fract() == 0.0)
}

/// `value` as a TOML leaf for a field of param `spec`, or `None` when the
/// value is of the wrong kind.
fn leaf(spec: &ParamSpec, value: &ParamValue, integer: bool) -> Option<Value> {
    Some(match (spec.kind, value) {
        (ParamType::Number, ParamValue::Number(n)) => {
            let mut n = *n;
            if let Some(lo) = spec.min {
                n = n.max(lo);
            }
            if let Some(hi) = spec.max {
                n = n.min(hi);
            }
            if !n.is_finite() {
                return None;
            }
            if integer {
                Value::Integer(n.round() as i64)
            } else {
                Value::Float(n)
            }
        }
        (ParamType::Bool, ParamValue::Bool(b)) => Value::Boolean(*b),
        (ParamType::Text | ParamType::Enum | ParamType::Color, ParamValue::Text(t)) => {
            Value::String(t.clone())
        }
        _ => return None,
    })
}

fn read_params(table: &Table) -> Result<BTreeMap<String, ParamSpec>, String> {
    match table.get("params") {
        None => Ok(BTreeMap::new()),
        Some(v) => v
            .clone()
            .try_into()
            .map_err(|e: toml::de::Error| format!("params: {}", e.to_string().trim())),
    }
}

fn walk(
    value: &mut Value,
    path: &mut Vec<Seg>,
    params: &BTreeMap<String, ParamSpec>,
    sites: &mut Vec<Site>,
) -> Result<(), String> {
    match value {
        Value::Table(t) if t.contains_key("param") => {
            let field = path_string(path);
            let id = match (t.len(), t.get("param")) {
                (1, Some(Value::String(id))) => id.clone(),
                (1, _) => return Err(format!("{field}: `param` must name a param id")),
                _ => {
                    return Err(format!(
                        "{field}: a `{{ param = … }}` placeholder must be the whole value"
                    ));
                }
            };
            let fixed = path
                .iter()
                .any(|s| matches!(s, Seg::Key(k) if FIXED_KEYS.contains(&k.as_str())));
            if fixed {
                return Err(format!(
                    "{field}: params set how a template looks, not bindings, conditions, \
                     sources, plugins, shaders or ids"
                ));
            }
            let Some(spec) = params.get(&id) else {
                return Err(format!("{field}: `{id}` is not a declared param of this template"));
            };
            let integer = spec.kind == ParamType::Number && whole_numbers(spec);
            let default = spec
                .default
                .as_ref()
                .and_then(|d| leaf(spec, d, integer))
                .ok_or_else(|| format!("{field}: `{id}` has no usable default"))?;
            *value = default;
            sites.push(Site {
                path: path.clone(),
                param: id,
                integer,
            });
            Ok(())
        }
        Value::Table(t) => {
            for (key, v) in t.iter_mut() {
                if path.is_empty() && !BOUND_ROOTS.contains(&key.as_str()) {
                    continue;
                }
                path.push(Seg::Key(key.clone()));
                walk(v, path, params, sites)?;
                path.pop();
            }
            Ok(())
        }
        Value::Array(a) => {
            for (i, v) in a.iter_mut().enumerate() {
                path.push(Seg::Index(i));
                walk(v, path, params, sites)?;
                path.pop();
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

/// Replace the placeholders in one template's table with defaults. `None`
/// when it has none.
pub(crate) fn prepare(table: &mut Table) -> Result<Option<TemplateParamBinding>, String> {
    let params = read_params(table)?;
    let mut sites = Vec::new();
    let mut root = Value::Table(std::mem::take(table));
    let walked = walk(&mut root, &mut Vec::new(), &params, &mut sites);
    if let Value::Table(t) = root {
        *table = t;
    }
    walked?;
    Ok((!sites.is_empty()).then(|| TemplateParamBinding {
        raw: table.clone(),
        sites,
    }))
}

/// Parse one template from its table, placeholders and all.
pub(crate) fn parse(mut table: Table) -> Result<TemplateSpec, String> {
    let binding = prepare(&mut table)?;
    let mut spec: TemplateSpec = Value::Table(table)
        .try_into()
        .map_err(|e: toml::de::Error| e.to_string().trim().to_owned())?;
    spec.param_binding = binding.map(std::sync::Arc::new);
    Ok(spec)
}

fn lookup_mut<'a>(table: &'a mut Table, path: &[Seg]) -> Option<&'a mut Value> {
    let (Seg::Key(first), rest) = path.split_first()? else {
        return None;
    };
    let mut value = table.get_mut(first)?;
    for seg in rest {
        value = match (seg, value) {
            (Seg::Key(k), Value::Table(t)) => t.get_mut(k)?,
            (Seg::Index(i), Value::Array(a)) => a.get_mut(*i)?,
            _ => return None,
        };
    }
    Some(value)
}

impl TemplateParamBinding {
    /// Write each bound field back as its `{ param = "<id>" }` placeholder.
    pub(crate) fn restore(&self, table: &mut Table) {
        for site in &self.sites {
            let mut placeholder = Table::new();
            placeholder.insert("param".into(), Value::String(site.param.clone()));
            let placeholder = Value::Table(placeholder);
            if let Some(slot) = lookup_mut(table, &site.path) {
                *slot = placeholder;
            } else if let Some((Seg::Key(last), parent)) = site.path.split_last()
                && let Some(Value::Table(t)) = lookup_mut(table, parent)
            {
                t.insert(last.clone(), placeholder);
            }
        }
    }

    /// The param ids some field depends on.
    pub fn params(&self) -> impl Iterator<Item = &str> {
        self.sites.iter().map(|s| s.param.as_str())
    }

    /// The template with `values` written into its bound fields. A value
    /// missing or of the wrong kind keeps the default; `None` when the
    /// result no longer parses or validates (the caller keeps the defaults).
    pub fn apply(
        &self,
        spec: &TemplateSpec,
        values: &BTreeMap<String, ParamValue>,
    ) -> Option<TemplateSpec> {
        let mut raw = self.raw.clone();
        let mut changed = false;
        for site in &self.sites {
            let (Some(p), Some(v)) = (spec.params.get(&site.param), values.get(&site.param))
            else {
                continue;
            };
            let Some(leaf) = leaf(p, v, site.integer) else {
                continue;
            };
            if let Some(slot) = lookup_mut(&mut raw, &site.path)
                && *slot != leaf
            {
                *slot = leaf;
                changed = true;
            }
        }
        if !changed {
            return Some(spec.clone());
        }
        let mut out: TemplateSpec = Value::Table(raw).try_into().ok()?;
        let mut diags = Vec::new();
        crate::validate_template("param", &out, &BTreeMap::new(), &mut diags);
        if diags.iter().any(|d| d.severity == crate::Severity::Error) {
            return None;
        }
        out.param_binding = spec.param_binding.clone();
        Some(out)
    }

    /// Problems a param's full range would cause: each number param tried
    /// at its min and max, each enum at every option.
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

#[cfg(test)]
mod tests {
    use super::*;

    const SRC: &str = r#"
[params.size]
type = "number"
default = 24.0
min = 12.0
max = 48.0

[params.gap]
type = "number"
default = 4
min = 0
max = 20

[params.align]
type = "enum"
default = "center"
options = [{ id = "start" }, { id = "center" }, { id = "end" }]

[root]
kind = "column"
gap = { param = "gap" }

[[root.children]]
kind = "text"
text = "hi"
size = { param = "size" }
align = { param = "align" }
"#;

    fn text_node(spec: &TemplateSpec) -> (Option<f32>, String) {
        let crate::TemplateNode::Column { children, gap, .. } = &spec.root else {
            panic!("column");
        };
        let crate::TemplateNode::Text { size, align, .. } = &children[0] else {
            panic!("text");
        };
        (*size, format!("{align:?}:{gap}"))
    }

    #[test]
    fn placeholders_take_defaults_then_user_values() {
        let spec = parse(toml::from_str(SRC).unwrap()).unwrap();
        assert_eq!(text_node(&spec), (Some(24.0), "Some(Center):4".into()));
        let b = spec.param_binding.clone().unwrap();
        let values = BTreeMap::from([
            ("size".to_owned(), ParamValue::Number(99.0)),
            ("gap".to_owned(), ParamValue::Number(7.4)),
            ("align".to_owned(), ParamValue::Text("end".into())),
        ]);
        let out = b.apply(&spec, &values).unwrap();
        assert_eq!(text_node(&out), (Some(48.0), "Some(End):7".into()), "clamped and rounded");
        assert!(b.check_range(&spec, "t").is_empty());
    }

    #[test]
    fn placeholders_refuse_unknown_params_and_fixed_fields() {
        let unknown = SRC.replace(r#"size = { param = "size" }"#, r#"size = { param = "nope" }"#);
        assert!(parse(toml::from_str(&unknown).unwrap()).unwrap_err().contains("nope"));
        let fixed = SRC.replace(r#"text = "hi""#, "text = \"hi\"\nwhen = { param = \"align\" }");
        assert!(parse(toml::from_str(&fixed).unwrap()).unwrap_err().contains("bindings"));
    }
}
