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

use nanatype_model::{ParamValue, Rgba8, valid_param_id};
use nanatype_pkg::{Localized, SkinDiagnostic, localized};
use serde::{Deserialize, Serialize};
use toml::{Table, Value};
use unicode_segmentation::UnicodeSegmentation;

use crate::style::ThemeColor;

pub const MAX_PARAMS: usize = 64;
pub const MAX_PRESETS: usize = 32;
pub const MAX_GROUPS: usize = 16;
pub const MAX_OPTIONS: usize = 16;
pub const MAX_CHECKS: usize = 16;
/// Upper bound for `max_len` and the default when a text param omits it.
pub const MAX_TEXT_GRAPHEMES: u32 = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ParamType {
    #[default]
    Number,
    Color,
    Bool,
    Enum,
    Text,
}

impl ParamType {
    pub fn name(self) -> &'static str {
        match self {
            Self::Number => "number",
            Self::Color => "color",
            Self::Bool => "bool",
            Self::Enum => "enum",
            Self::Text => "text",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct EnumOption {
    pub id: String,
    #[serde(skip_serializing_if = "Localized::is_empty")]
    pub name: Localized,
}

/// One `[params.<id>]` entry.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ParamSpec {
    #[serde(rename = "type")]
    pub kind: ParamType,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default: Option<ParamValue>,
    #[serde(skip_serializing_if = "Localized::is_empty")]
    pub name: Localized,
    #[serde(skip_serializing_if = "Localized::is_empty")]
    pub description: Localized,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub order: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    /// Colours: allow translucency. Off, a colour must be opaque.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub alpha: Option<bool>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<EnumOption>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_len: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allow_empty: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ParamGroup {
    #[serde(skip_serializing_if = "Localized::is_empty")]
    pub name: Localized,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub order: Option<i32>,
}

/// A named set of values; params it leaves out take their defaults.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PresetSpec {
    #[serde(skip_serializing_if = "Localized::is_empty")]
    pub name: Localized,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub order: Option<i32>,
    pub values: BTreeMap<String, ParamValue>,
}

/// A contrast check the settings page and loader raise as a warning, never
/// a refusal.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ParamCheck {
    /// A colour param id or a colour role (`text`, `box`, …).
    pub foreground: String,
    pub background: String,
    pub min: f32,
}

/// One group of [`Skin::ordered_params`]: its id (`None` for ungrouped
/// params) and its params in order.
pub type ParamGroupListing<'a> = (Option<&'a str>, Vec<(&'a str, &'a ParamSpec)>);

/// A param's value after checking it against its spec.
#[derive(Debug, Clone, PartialEq)]
pub enum Resolved {
    Number(f32),
    Bool(bool),
    Color(Rgba8),
    Enum { id: String, index: u32 },
    Text(String),
}

impl Resolved {
    /// The settings form of this value.
    pub fn to_value(&self) -> ParamValue {
        match self {
            Self::Number(v) => ParamValue::Number(f64::from(*v)),
            Self::Bool(v) => ParamValue::Bool(*v),
            Self::Color(c) => ParamValue::Text(c.to_hex()),
            Self::Enum { id, .. } => ParamValue::Text(id.clone()),
            Self::Text(t) => ParamValue::Text(t.clone()),
        }
    }

    /// The scalar a shader slot component receives: numbers as is, bools as
    /// 0/1, enums as the option index. Colours and text have none.
    pub fn scalar(&self) -> Option<f32> {
        match self {
            Self::Number(v) => Some(*v),
            Self::Bool(v) => Some(f32::from(u8::from(*v))),
            Self::Enum { index, .. } => Some(*index as f32),
            Self::Color(_) | Self::Text(_) => None,
        }
    }

    /// TOML representation used when substituting a parameter default into a manifest tree.
    pub fn to_toml_value(&self, integer: bool) -> Value {
        match self {
            Self::Number(v) if integer => Value::Integer(v.round() as i64),
            Self::Number(v) => Value::Float(f64::from(*v)),
            Self::Bool(v) => Value::Boolean(*v),
            Self::Color(c) => Value::String(c.to_hex()),
            Self::Enum { id, .. } => Value::String(id.clone()),
            Self::Text(t) => Value::String(t.clone()),
        }
    }
}

/// Why a value does not fit its param. The settings page localizes these.
#[derive(Debug, Clone, PartialEq)]
pub enum ParamError {
    WrongType(ParamType),
    NotANumber,
    OutOfRange { min: f64, max: f64 },
    BadColor,
    NeedsOpaque,
    UnknownOption,
    TooLong { max: u32, len: usize },
    Empty,
    ControlCharacter,
}

impl std::fmt::Display for ParamError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::WrongType(t) => write!(f, "expected a {} value", t.name()),
            Self::NotANumber => f.write_str("not a finite number"),
            Self::OutOfRange { min, max } => write!(f, "must be {min}–{max}"),
            Self::BadColor => f.write_str("not a #rrggbb(aa) colour"),
            Self::NeedsOpaque => f.write_str("must be opaque"),
            Self::UnknownOption => f.write_str("not one of the options"),
            Self::TooLong { max, len } => write!(f, "{len} characters, at most {max}"),
            Self::Empty => f.write_str("must not be empty"),
            Self::ControlCharacter => {
                f.write_str("must not contain line breaks or control characters")
            }
        }
    }
}

/// Grapheme clusters, the unit `max_len` counts.
pub fn text_len(text: &str) -> usize {
    text.graphemes(true).count()
}

impl ParamSpec {
    pub fn label(&self, id: &str, locale: &str) -> String {
        localized(&self.name, locale, id)
    }

    pub fn range(&self) -> (f64, f64) {
        (self.min.unwrap_or(0.0), self.max.unwrap_or(1.0))
    }

    pub fn max_len(&self) -> u32 {
        self.max_len.unwrap_or(MAX_TEXT_GRAPHEMES)
    }

    /// Check `value` against this spec.
    pub fn coerce(&self, value: &ParamValue) -> Result<Resolved, ParamError> {
        self.coerce_inner(value, false)
    }

    /// Check `value` against this spec, clamping out-of-range numbers to `[min, max]`.
    pub fn coerce_clamped(&self, value: &ParamValue) -> Result<Resolved, ParamError> {
        self.coerce_inner(value, true)
    }

    fn coerce_inner(&self, value: &ParamValue, clamp: bool) -> Result<Resolved, ParamError> {
        match self.kind {
            ParamType::Number if clamp => {
                let mut v = value.as_f64().ok_or(ParamError::WrongType(self.kind))?;
                if let Some(lo) = self.min {
                    v = v.max(lo);
                }
                if let Some(hi) = self.max {
                    v = v.min(hi);
                }
                if !v.is_finite() {
                    return Err(ParamError::NotANumber);
                }
                Ok(Resolved::Number(v as f32))
            }
            ParamType::Number => {
                let v = value.as_f64().ok_or(ParamError::WrongType(self.kind))?;
                if !v.is_finite() {
                    return Err(ParamError::NotANumber);
                }
                let (min, max) = self.range();
                let slack = (max - min).abs() * 1e-6;
                if v < min - slack || v > max + slack {
                    return Err(ParamError::OutOfRange { min, max });
                }
                Ok(Resolved::Number(v.clamp(min, max) as f32))
            }
            ParamType::Bool => value
                .as_bool()
                .map(Resolved::Bool)
                .ok_or(ParamError::WrongType(self.kind)),
            ParamType::Color => {
                let text = value.as_str().ok_or(ParamError::WrongType(self.kind))?;
                let color: Rgba8 = text.parse().map_err(|_| ParamError::BadColor)?;
                if color.a != 255 && self.alpha != Some(true) {
                    return Err(ParamError::NeedsOpaque);
                }
                Ok(Resolved::Color(color))
            }
            ParamType::Enum => {
                let id = value.as_str().ok_or(ParamError::WrongType(self.kind))?;
                let index = self
                    .options
                    .iter()
                    .position(|o| o.id == id)
                    .ok_or(ParamError::UnknownOption)?;
                Ok(Resolved::Enum {
                    id: id.to_owned(),
                    index: index as u32,
                })
            }
            ParamType::Text => {
                let text = value.as_str().ok_or(ParamError::WrongType(self.kind))?;
                if text.chars().any(char::is_control) {
                    return Err(ParamError::ControlCharacter);
                }
                let len = text_len(text);
                if len == 0 && self.allow_empty != Some(true) {
                    return Err(ParamError::Empty);
                }
                if len > self.max_len() as usize {
                    return Err(ParamError::TooLong {
                        max: self.max_len(),
                        len,
                    });
                }
                Ok(Resolved::Text(text.to_owned()))
            }
        }
    }

    /// Read what a user typed into this param's field.
    pub fn parse_input(&self, input: &str) -> Result<ParamValue, ParamError> {
        let value = match self.kind {
            ParamType::Number => ParamValue::Number(
                input
                    .trim()
                    .parse::<f64>()
                    .map_err(|_| ParamError::NotANumber)?,
            ),
            ParamType::Bool => ParamValue::Bool(matches!(input.trim(), "true" | "1")),
            ParamType::Color => {
                let color: Rgba8 = input.trim().parse().map_err(|_| ParamError::BadColor)?;
                ParamValue::Text(color.to_hex())
            }
            ParamType::Enum | ParamType::Text => ParamValue::Text(input.to_owned()),
        };
        self.coerce(&value).map(|r| r.to_value())
    }

    pub fn default_resolved(&self) -> Option<Resolved> {
        self.coerce(self.default.as_ref()?).ok()
    }
}

#[derive(Debug, Default)]
pub struct Schema {
    pub params: BTreeMap<String, ParamSpec>,
    pub groups: BTreeMap<String, ParamGroup>,
    pub presets: BTreeMap<String, PresetSpec>,
    pub checks: Vec<ParamCheck>,
}

pub fn read_schema(merged: &Table, out: &mut Vec<SkinDiagnostic>) -> Option<Schema> {
    fn part<T: serde::de::DeserializeOwned + Default>(
        merged: &Table,
        key: &str,
        out: &mut Vec<SkinDiagnostic>,
    ) -> Option<T> {
        match merged.get(key) {
            None => Some(T::default()),
            Some(v) => match v.clone().try_into() {
                Ok(t) => Some(t),
                Err(e) => {
                    out.push(SkinDiagnostic::error(key, e.to_string().trim().to_owned()));
                    None
                }
            },
        }
    }
    Some(Schema {
        params: part(merged, "params", out)?,
        groups: part(merged, "param_groups", out)?,
        presets: part(merged, "presets", out)?,
        checks: part(merged, "param_checks", out)?,
    })
}

pub fn validate_schema(s: &Schema, out: &mut Vec<SkinDiagnostic>) {
    let mut err = |field: String, message: String| out.push(SkinDiagnostic::error(field, message));
    if s.params.len() > MAX_PARAMS {
        err("params".into(), format!("at most {MAX_PARAMS} params"));
    }
    if s.groups.len() > MAX_GROUPS {
        err(
            "param_groups".into(),
            format!("at most {MAX_GROUPS} groups"),
        );
    }
    if s.presets.len() > MAX_PRESETS {
        err("presets".into(), format!("at most {MAX_PRESETS} presets"));
    }
    if s.checks.len() > MAX_CHECKS {
        err(
            "param_checks".into(),
            format!("at most {MAX_CHECKS} checks"),
        );
    }
    let bad_id = "id must be 1–32 characters of a-z, 0-9 or `_`";
    for id in s.groups.keys().filter(|id| !valid_param_id(id)) {
        err(format!("param_groups.{id}"), bad_id.into());
    }
    for id in s.presets.keys().filter(|id| !valid_param_id(id)) {
        err(format!("presets.{id}"), bad_id.into());
    }
    for (id, p) in &s.params {
        let field = format!("params.{id}");
        if !valid_param_id(id) {
            err(field.clone(), bad_id.into());
        }
        if let Some(group) = &p.group
            && !s.groups.contains_key(group)
        {
            err(
                format!("{field}.group"),
                format!("group `{group}` is not declared"),
            );
        }
        match p.kind {
            ParamType::Number => {
                let (Some(min), Some(max)) = (p.min, p.max) else {
                    err(field.clone(), "a number param needs `min` and `max`".into());
                    continue;
                };
                if !min.is_finite() || !max.is_finite() || min >= max {
                    err(field.clone(), "`min` must be finite and below `max`".into());
                    continue;
                }
                if let Some(step) = p.step
                    && (!step.is_finite() || step <= 0.0 || step > max - min)
                {
                    err(
                        format!("{field}.step"),
                        "must be above 0 and at most max − min".into(),
                    );
                }
            }
            ParamType::Enum => {
                if p.options.is_empty() || p.options.len() > MAX_OPTIONS {
                    err(
                        format!("{field}.options"),
                        format!("1–{MAX_OPTIONS} options"),
                    );
                }
                for (i, o) in p.options.iter().enumerate() {
                    if !valid_param_id(&o.id) {
                        err(format!("{field}.options.{i}"), bad_id.into());
                    }
                    if p.options[..i].iter().any(|e| e.id == o.id) {
                        err(
                            format!("{field}.options.{i}"),
                            format!("duplicate option `{}`", o.id),
                        );
                    }
                }
            }
            ParamType::Text => {
                if let Some(n) = p.max_len
                    && !(1..=MAX_TEXT_GRAPHEMES).contains(&n)
                {
                    err(
                        format!("{field}.max_len"),
                        format!("must be 1–{MAX_TEXT_GRAPHEMES}"),
                    );
                }
            }
            ParamType::Color | ParamType::Bool => {}
        }
        match &p.default {
            None => err(format!("{field}.default"), "required".into()),
            Some(v) => match p.coerce(v) {
                Err(e) => err(format!("{field}.default"), e.to_string()),
                Ok(Resolved::Number(d)) => {
                    if let (Some(step), Some(min)) = (p.step, p.min) {
                        let k = (f64::from(d) - min) / step;
                        if (k - k.round()).abs() > 1e-4 {
                            err(
                                format!("{field}.default"),
                                "is not on the `step` grid".into(),
                            );
                        }
                    }
                }
                Ok(_) => {}
            },
        }
    }
    for (id, preset) in &s.presets {
        for (key, value) in &preset.values {
            let field = format!("presets.{id}.values.{key}");
            match s.params.get(key) {
                None => err(field, format!("`{key}` is not a declared param")),
                Some(p) => {
                    if let Err(e) = p.coerce(value) {
                        err(field, e.to_string());
                    }
                }
            }
        }
    }
    for (i, c) in s.checks.iter().enumerate() {
        for (side, name) in [("foreground", &c.foreground), ("background", &c.background)] {
            let colour_param = s
                .params
                .get(name)
                .is_some_and(|p| p.kind == ParamType::Color);
            if !colour_param && ThemeColor::parse(name).and_then(|c| c.as_token()).is_none() {
                err(
                    format!("param_checks.{i}.{side}"),
                    format!("`{name}` is neither a colour param nor a colour role"),
                );
            }
        }
        if !(1.0..=21.0).contains(&c.min) {
            err(
                format!("param_checks.{i}.min"),
                "contrast must be 1–21".into(),
            );
        }
    }
}

/// the settings page needs to list, reset and check its values.
#[derive(Clone, Copy)]
pub struct ParamSet<'a> {
    pub params: &'a BTreeMap<String, ParamSpec>,
    pub groups: &'a BTreeMap<String, ParamGroup>,
    pub presets: &'a BTreeMap<String, PresetSpec>,
}

impl<'a> ParamSet<'a> {
    pub fn is_empty(&self) -> bool {
        self.params.is_empty()
    }

    /// Each declared param at its default.
    pub fn defaults(&self) -> BTreeMap<String, Resolved> {
        self.params
            .iter()
            .filter_map(|(id, p)| Some((id.clone(), p.default_resolved()?)))
            .collect()
    }

    /// Presets in display order.
    pub fn ordered_presets(&self) -> Vec<(&'a str, &'a PresetSpec)> {
        let mut v: Vec<_> = self.presets.iter().map(|(k, p)| (k.as_str(), p)).collect();
        v.sort_by_key(|(id, p)| (p.order.unwrap_or(i32::MAX), *id));
        v
    }

    /// Groups in display order, each with its params in order. Params without
    /// a group come last under `None`.
    pub fn ordered_params(&self) -> Vec<ParamGroupListing<'a>> {
        let mut groups: Vec<_> = self.groups.iter().collect();
        groups.sort_by_key(|(id, g)| (g.order.unwrap_or(i32::MAX), id.as_str()));
        let mut out = Vec::new();
        let params = self.params;
        let sorted = |group: Option<&str>| {
            let mut v: Vec<_> = params
                .iter()
                .filter(|(_, p)| p.group.as_deref() == group)
                .map(|(k, p)| (k.as_str(), p))
                .collect();
            v.sort_by_key(|(id, p)| (p.order.unwrap_or(i32::MAX), *id));
            v
        };
        for (id, _) in groups {
            let params = sorted(Some(id));
            if !params.is_empty() {
                out.push((Some(id.as_str()), params));
            }
        }
        let rest = sorted(None);
        if !rest.is_empty() {
            out.push((None, rest));
        }
        out
    }

    /// A preset's full value set: its own values over the defaults.
    pub fn preset_values(&self, id: &str) -> Option<BTreeMap<String, Resolved>> {
        let preset = self.presets.get(id)?;
        let mut values = self.defaults();
        for (key, value) in &preset.values {
            if let (Some(spec), Some(slot)) = (self.params.get(key), values.get_mut(key))
                && let Ok(v) = spec.coerce(value)
            {
                *slot = v;
            }
        }
        Some(values)
    }

    /// Stored values over the defaults; unknown ids and values that no longer
    /// fit fall back to the default with a warning.
    pub fn coerce(
        &self,
        values: &BTreeMap<String, ParamValue>,
        out: &mut Vec<SkinDiagnostic>,
    ) -> BTreeMap<String, Resolved> {
        let mut resolved = self.defaults();
        for (id, value) in values {
            let field = format!("params.{id}");
            match (self.params.get(id), resolved.get_mut(id)) {
                (Some(spec), Some(slot)) => match spec.coerce(value) {
                    Ok(v) => *slot = v,
                    Err(e) => out.push(SkinDiagnostic::warning(
                        field,
                        format!("saved value is invalid ({e}); using the default"),
                    )),
                },
                _ => out.push(SkinDiagnostic::warning(
                    field,
                    "saved value is for a param this skin no longer has",
                )),
            }
        }
        resolved
    }

    /// Keep only the entries of `values` that fit and differ from the default.
    pub fn retain_valid(&self, values: &mut BTreeMap<String, ParamValue>) {
        let defaults = self.defaults();
        values.retain(|id, value| {
            self.params
                .get(id)
                .and_then(|spec| spec.coerce(value).ok())
                .is_some_and(|v| defaults.get(id) != Some(&v))
        });
    }
}

/// Coerce raw parameter values against a schema's parameter specifications.
pub fn coerce_values_for_schema(
    params: &BTreeMap<String, ParamSpec>,
    groups: &BTreeMap<String, ParamGroup>,
    presets: &BTreeMap<String, PresetSpec>,
    values: &BTreeMap<String, ParamValue>,
    out: &mut Vec<SkinDiagnostic>,
) -> BTreeMap<String, Resolved> {
    ParamSet {
        params,
        groups,
        presets,
    }
    .coerce(values, out)
}
