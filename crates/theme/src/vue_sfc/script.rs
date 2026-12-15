//! `<script setup>` static macro extractor and runtime JS policy analyzer.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;

use crate::load::SkinDiagnostic;
use crate::manifest::Localized;
use crate::params::{ParamGroup, ParamSpec, PresetSpec};

use super::sfc::{SfcBlock, SourceMap};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ScriptPolicy {
    /// Pure declarative `capabilities = ["template"]`: zero runtime JS allowed.
    #[default]
    DeclarativeOnly,
    /// Script-enabled `capabilities = ["template", "script"]` (or `["script"]`).
    AllowRuntime,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScriptApi {
    Reactive,
    Computed,
    OnEvent,
    OnTick,
    DefineCommand,
    UseData,
    DrawCanvas,
    ExportBinding,
}

impl ScriptApi {
    fn from_ident(ident: &str) -> Option<Self> {
        match ident {
            "reactive" => Some(Self::Reactive),
            "computed" => Some(Self::Computed),
            "onEvent" => Some(Self::OnEvent),
            "onTick" => Some(Self::OnTick),
            "defineCommand" => Some(Self::DefineCommand),
            "useData" => Some(Self::UseData),
            "drawCanvas" => Some(Self::DrawCanvas),
            "exportBinding" => Some(Self::ExportBinding),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScriptArtifact {
    /// Only static literal macros (`defineMeta`, `defineParams`, `definePresets`) exist.
    /// Eligible for pure `capabilities = ["template"]` with zero Wasm.
    None,
    /// Runtime statements or reactive/lifecycle APIs exist.
    Module {
        source: String,
        used_apis: Vec<ScriptApi>,
        declared_state_keys: Vec<String>,
        declared_commands: Vec<String>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct ScriptAnalysis {
    pub name: Localized,
    pub description: Localized,
    pub overrides: Option<String>,
    pub default_size: Option<[f32; 2]>,
    pub overscan: Option<f32>,
    pub supports_vertical: Option<bool>,
    pub fit: Option<crate::TemplateFit>,
    pub params: BTreeMap<String, ParamSpec>,
    pub param_groups: BTreeMap<String, ParamGroup>,
    pub presets: BTreeMap<String, PresetSpec>,
    pub artifact: ScriptArtifact,
}

impl Default for ScriptAnalysis {
    fn default() -> Self {
        Self {
            name: Localized::new(),
            description: Localized::new(),
            overrides: None,
            default_size: None,
            overscan: None,
            supports_vertical: None,
            fit: None,
            params: BTreeMap::new(),
            param_groups: BTreeMap::new(),
            presets: BTreeMap::new(),
            artifact: ScriptArtifact::None,
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct MacroSpan {
    start: usize,
    end: usize,
}

/// Analyze `<script setup>`: extract static literal macros (`defineMeta`, `defineParams`,
/// `definePresets`, `defineParamGroups`) and enforce [`ScriptPolicy`].
pub fn analyze_script(
    full_source: &str,
    map: &SourceMap,
    block: Option<&SfcBlock>,
    policy: ScriptPolicy,
) -> Result<ScriptAnalysis, Vec<SkinDiagnostic>> {
    let mut analysis = ScriptAnalysis::default();
    let Some(block) = block else {
        return Ok(analysis);
    };

    let code = block.content.as_str();
    let base = block.content_offset;
    let mut diags = Vec::new();
    let mut macro_spans = Vec::new();

    // 1. Find and parse static compile-time macros: defineMeta, defineParams, definePresets, defineParamGroups
    let mut pos = 0usize;
    let bytes = code.as_bytes();
    while pos < bytes.len() {
        pos = skip_js_ws_and_comments(code, pos, base, full_source, map, &mut diags);
        if pos >= bytes.len() {
            break;
        }
        // Skip strings so macro names inside strings are ignored.
        if bytes[pos] == b'"' || bytes[pos] == b'\'' || bytes[pos] == b'`' {
            pos = skip_js_string(code, pos).unwrap_or(bytes.len());
            continue;
        }
        if is_ident_start(bytes[pos]) {
            let ident_start = pos;
            pos += 1;
            while pos < bytes.len() && is_ident_continue(bytes[pos]) {
                pos += 1;
            }
            let ident = &code[ident_start..pos];
            if matches!(
                ident,
                "defineMeta" | "defineParams" | "definePresets" | "defineParamGroups"
            ) {
                let after_ident =
                    skip_js_ws_and_comments(code, pos, base, full_source, map, &mut diags);
                if bytes.get(after_ident) == Some(&b'(') {
                    let arg_start = after_ident + 1;
                    let mut p = JsLiteralParser::new(code, arg_start, base, full_source, map);
                    match p.parse_value() {
                        Ok(val) => {
                            let after_val = skip_js_ws_and_comments(
                                code,
                                p.pos,
                                base,
                                full_source,
                                map,
                                &mut diags,
                            );
                            if bytes.get(after_val) != Some(&b')') {
                                diags.push(map.error(
                                    full_source,
                                    base + after_val,
                                    format!("script.{ident}"),
                                    format!("expected `)` closing `{ident}(...)`"),
                                ));
                            } else {
                                let mut stmt_end = after_val + 1;
                                let after_semi = skip_js_ws_and_comments(
                                    code,
                                    stmt_end,
                                    base,
                                    full_source,
                                    map,
                                    &mut diags,
                                );
                                if bytes.get(after_semi) == Some(&b';') {
                                    stmt_end = after_semi + 1;
                                }
                                macro_spans.push(MacroSpan {
                                    start: ident_start,
                                    end: stmt_end,
                                });
                                apply_macro_value(
                                    ident,
                                    val,
                                    base + ident_start,
                                    full_source,
                                    map,
                                    &mut analysis,
                                    &mut diags,
                                );
                                pos = stmt_end;
                                continue;
                            }
                        }
                        Err(e) => {
                            diags.push(e);
                        }
                    }
                    // Advance past balanced parens if possible
                    if let Some(close_rel) = find_balanced_paren(code, after_ident) {
                        pos = after_ident + close_rel + 1;
                        macro_spans.push(MacroSpan {
                            start: ident_start,
                            end: pos,
                        });
                    }
                    continue;
                }
            }
            continue;
        }
        pos += 1;
    }

    if !diags.is_empty() {
        return Err(diags);
    }

    // 2. Scan everything outside static macro spans for runtime statements & APIs
    let stripped = strip_macro_spans(code, &macro_spans);
    let mut first_runtime_offset: Option<usize> = None;
    let mut used_apis = BTreeSet::new();
    let mut declared_state_keys = BTreeSet::new();
    let mut declared_commands = BTreeSet::new();

    scan_runtime(
        code,
        base,
        &macro_spans,
        full_source,
        map,
        &mut first_runtime_offset,
        &mut used_apis,
        &mut declared_state_keys,
        &mut declared_commands,
        &mut diags,
    );

    if !diags.is_empty() {
        return Err(diags);
    }

    if let Some(rt_offset) = first_runtime_offset {
        if policy == ScriptPolicy::DeclarativeOnly {
            return Err(vec![map.error(
                full_source,
                rt_offset,
                "script.runtime",
                "runtime script statements are not allowed in declarative-only template mode (`capabilities = [\"template\"]`); remove runtime logic or enable the `script` capability",
            )]);
        }
        analysis.artifact = ScriptArtifact::Module {
            source: stripped,
            used_apis: used_apis.into_iter().collect(),
            declared_state_keys: declared_state_keys.into_iter().collect(),
            declared_commands: declared_commands.into_iter().collect(),
        };
    } else {
        analysis.artifact = ScriptArtifact::None;
    }

    Ok(analysis)
}

fn strip_macro_spans(code: &str, spans: &[MacroSpan]) -> String {
    if spans.is_empty() {
        return code.trim().to_owned();
    }
    let mut out = String::with_capacity(code.len());
    let mut cursor = 0usize;
    for s in spans {
        if s.start > cursor {
            out.push_str(&code[cursor..s.start]);
        }
        cursor = cursor.max(s.end);
    }
    if cursor < code.len() {
        out.push_str(&code[cursor..]);
    }
    out.trim().to_owned()
}

fn in_macro_span(pos: usize, spans: &[MacroSpan]) -> Option<usize> {
    for s in spans {
        if pos >= s.start && pos < s.end {
            return Some(s.end);
        }
    }
    None
}

#[allow(clippy::too_many_arguments)]
fn scan_runtime(
    code: &str,
    base: usize,
    spans: &[MacroSpan],
    full_source: &str,
    map: &SourceMap,
    first_runtime_offset: &mut Option<usize>,
    used_apis: &mut BTreeSet<ScriptApi>,
    declared_state_keys: &mut BTreeSet<String>,
    declared_commands: &mut BTreeSet<String>,
    diags: &mut Vec<SkinDiagnostic>,
) {
    let bytes = code.as_bytes();
    let mut pos = 0usize;
    let mut last_const_ident: Option<String> = None;

    while pos < bytes.len() {
        if let Some(end) = in_macro_span(pos, spans) {
            pos = end;
            last_const_ident = None;
            continue;
        }
        pos = skip_js_ws_and_comments(code, pos, base, full_source, map, diags);
        if pos >= bytes.len() {
            break;
        }
        if let Some(end) = in_macro_span(pos, spans) {
            pos = end;
            last_const_ident = None;
            continue;
        }
        if bytes[pos] == b';' {
            pos += 1;
            last_const_ident = None;
            continue;
        }

        if first_runtime_offset.is_none() {
            *first_runtime_offset = Some(base + pos);
        }

        if bytes[pos] == b'"' || bytes[pos] == b'\'' || bytes[pos] == b'`' {
            pos = skip_js_string(code, pos).unwrap_or(bytes.len());
            continue;
        }

        if is_ident_start(bytes[pos]) {
            let start = pos;
            pos += 1;
            while pos < bytes.len() && is_ident_continue(bytes[pos]) {
                pos += 1;
            }
            let ident = &code[start..pos];

            if matches!(ident, "const" | "let" | "var") {
                let next_ws = skip_js_ws_only(code, pos);
                if next_ws < bytes.len() && is_ident_start(bytes[next_ws]) {
                    let mut k = next_ws + 1;
                    while k < bytes.len() && is_ident_continue(bytes[k]) {
                        k += 1;
                    }
                    last_const_ident = Some(code[next_ws..k].to_owned());
                }
                continue;
            }

            if let Some(api) = ScriptApi::from_ident(ident) {
                let after = skip_js_ws_only(code, pos);
                if bytes.get(after) == Some(&b'(') {
                    used_apis.insert(api);
                    match api {
                        ScriptApi::Reactive => {
                            let arg = skip_js_ws_only(code, after + 1);
                            if bytes.get(arg) == Some(&b'{')
                                && let Ok(JsonValue::Object(obj)) =
                                    JsLiteralParser::new(code, arg, base, full_source, map)
                                        .parse_value()
                            {
                                for k in obj.keys() {
                                    declared_state_keys.insert(k.clone());
                                }
                            } else if let Some(var_name) = &last_const_ident {
                                declared_state_keys.insert(var_name.clone());
                            }
                        }
                        ScriptApi::Computed => {
                            if let Some(var_name) = &last_const_ident {
                                declared_state_keys.insert(var_name.clone());
                            }
                        }
                        ScriptApi::ExportBinding => {
                            let arg = skip_js_ws_only(code, after + 1);
                            if let Ok(JsonValue::String(k)) =
                                JsLiteralParser::new(code, arg, base, full_source, map)
                                    .parse_value()
                            {
                                declared_state_keys.insert(k);
                            }
                        }
                        ScriptApi::DefineCommand => {
                            let arg = skip_js_ws_only(code, after + 1);
                            if let Ok(JsonValue::String(cmd)) =
                                JsLiteralParser::new(code, arg, base, full_source, map)
                                    .parse_value()
                            {
                                declared_commands.insert(cmd);
                            }
                        }
                        _ => {}
                    }
                }
            }
            continue;
        }
        pos += 1;
    }
}

fn apply_macro_value(
    macro_name: &str,
    val: JsonValue,
    offset: usize,
    full_source: &str,
    map: &SourceMap,
    analysis: &mut ScriptAnalysis,
    diags: &mut Vec<SkinDiagnostic>,
) {
    match macro_name {
        "defineMeta" => {
            let Some(obj) = val.as_object() else {
                diags.push(map.error(
                    full_source,
                    offset,
                    "script.defineMeta",
                    "`defineMeta` argument must be an object literal",
                ));
                return;
            };
            for (k, v) in obj {
                match k.as_str() {
                    "name" => match parse_localized_json(v) {
                        Some(loc) => analysis.name = loc,
                        None => diags.push(map.error(
                            full_source,
                            offset,
                            "script.defineMeta.name",
                            "`name` must be a string or locale map",
                        )),
                    },
                    "description" => match parse_localized_json(v) {
                        Some(loc) => analysis.description = loc,
                        None => diags.push(map.error(
                            full_source,
                            offset,
                            "script.defineMeta.description",
                            "`description` must be a string or locale map",
                        )),
                    },
                    "overrides" => match v.as_str() {
                        Some(s) => analysis.overrides = Some(s.to_owned()),
                        None => diags.push(map.error(
                            full_source,
                            offset,
                            "script.defineMeta.overrides",
                            "`overrides` must be a string",
                        )),
                    },
                    "default_size" | "defaultSize" => {
                        let parsed = v.as_array().and_then(|arr| {
                            if arr.len() == 2 {
                                Some([arr[0].as_f64()? as f32, arr[1].as_f64()? as f32])
                            } else {
                                None
                            }
                        });
                        match parsed {
                            Some(sz) => analysis.default_size = Some(sz),
                            None => diags.push(map.error(
                                full_source,
                                offset,
                                "script.defineMeta.default_size",
                                "`default_size` must be `[width, height]` numbers",
                            )),
                        }
                    }
                    "overscan" => match v.as_f64() {
                        Some(n) if n.is_finite() => analysis.overscan = Some(n as f32),
                        _ => diags.push(map.error(
                            full_source,
                            offset,
                            "script.defineMeta.overscan",
                            "`overscan` must be a finite number",
                        )),
                    },
                    "supports_vertical" | "supportsVertical" => match v.as_bool() {
                        Some(b) => analysis.supports_vertical = Some(b),
                        None => diags.push(map.error(
                            full_source,
                            offset,
                            "script.defineMeta.supports_vertical",
                            "`supports_vertical` must be a boolean",
                        )),
                    },
                    "fit" => match v.as_str().and_then(crate::TemplateFit::parse) {
                        Some(f) => analysis.fit = Some(f),
                        None => diags.push(map.error(
                            full_source,
                            offset,
                            "script.defineMeta.fit",
                            "`fit` must be \"reflow\" or \"scale\"",
                        )),
                    },
                    other => diags.push(map.error(
                        full_source,
                        offset,
                        format!("script.defineMeta.{other}"),
                        format!("unknown `defineMeta` field `{other}`"),
                    )),
                }
            }
        }
        "defineParams" => {
            let mut normalized = val;
            normalize_params_json(&mut normalized);
            match serde_json::from_value::<BTreeMap<String, ParamSpec>>(normalized) {
                Ok(params) => analysis.params.extend(params),
                Err(e) => diags.push(map.error(
                    full_source,
                    offset,
                    "script.defineParams",
                    format!("invalid `defineParams` schema: {e}"),
                )),
            }
        }
        "definePresets" => {
            let mut normalized = val;
            normalize_presets_json(&mut normalized);
            match serde_json::from_value::<BTreeMap<String, PresetSpec>>(normalized) {
                Ok(presets) => analysis.presets.extend(presets),
                Err(e) => diags.push(map.error(
                    full_source,
                    offset,
                    "script.definePresets",
                    format!("invalid `definePresets` schema: {e}"),
                )),
            }
        }
        "defineParamGroups" => {
            let mut normalized = val;
            normalize_groups_json(&mut normalized);
            match serde_json::from_value::<BTreeMap<String, ParamGroup>>(normalized) {
                Ok(groups) => analysis.param_groups.extend(groups),
                Err(e) => diags.push(map.error(
                    full_source,
                    offset,
                    "script.defineParamGroups",
                    format!("invalid `defineParamGroups` schema: {e}"),
                )),
            }
        }
        _ => {}
    }
}

fn parse_localized_json(v: &JsonValue) -> Option<Localized> {
    if let Some(s) = v.as_str() {
        let mut m = Localized::new();
        m.insert("en-US".into(), s.to_owned());
        Some(m)
    } else if let Some(obj) = v.as_object() {
        let mut m = Localized::new();
        for (k, val) in obj {
            m.insert(k.clone(), val.as_str()?.to_owned());
        }
        Some(m)
    } else {
        None
    }
}

fn normalize_localized_field(obj: &mut serde_json::Map<String, JsonValue>, key: &str) {
    if let Some(JsonValue::String(s)) = obj.get(key) {
        let mut loc = serde_json::Map::new();
        loc.insert("en-US".into(), JsonValue::String(s.clone()));
        obj.insert(key.into(), JsonValue::Object(loc));
    }
}

fn normalize_params_json(val: &mut JsonValue) {
    if let Some(map) = val.as_object_mut() {
        for param_val in map.values_mut() {
            if let Some(p) = param_val.as_object_mut() {
                normalize_localized_field(p, "name");
                normalize_localized_field(p, "description");
                if let Some(JsonValue::Array(opts)) = p.get_mut("options") {
                    for opt in opts {
                        if let Some(o) = opt.as_object_mut() {
                            normalize_localized_field(o, "name");
                        }
                    }
                }
            }
        }
    }
}

fn normalize_presets_json(val: &mut JsonValue) {
    if let Some(map) = val.as_object_mut() {
        for preset in map.values_mut() {
            if let Some(p) = preset.as_object_mut() {
                normalize_localized_field(p, "name");
            }
        }
    }
}

fn normalize_groups_json(val: &mut JsonValue) {
    if let Some(map) = val.as_object_mut() {
        for group in map.values_mut() {
            if let Some(g) = group.as_object_mut() {
                normalize_localized_field(g, "name");
            }
        }
    }
}

struct JsLiteralParser<'a> {
    src: &'a str,
    bytes: &'a [u8],
    pos: usize,
    base: usize,
    full_source: &'a str,
    map: &'a SourceMap,
}

impl<'a> JsLiteralParser<'a> {
    fn new(
        src: &'a str,
        pos: usize,
        base: usize,
        full_source: &'a str,
        map: &'a SourceMap,
    ) -> Self {
        Self {
            src,
            bytes: src.as_bytes(),
            pos,
            base,
            full_source,
            map,
        }
    }

    fn err(&self, offset: usize, msg: impl Into<String>) -> SkinDiagnostic {
        self.map
            .error(self.full_source, self.base + offset, "script.macro", msg)
    }

    fn skip_ws(&mut self) -> Result<(), SkinDiagnostic> {
        loop {
            while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_whitespace() {
                self.pos += 1;
            }
            if self.src[self.pos..].starts_with("//") {
                while self.pos < self.bytes.len() && self.bytes[self.pos] != b'\n' {
                    self.pos += 1;
                }
                continue;
            }
            if self.src[self.pos..].starts_with("/*") {
                let start = self.pos;
                let Some(rel) = self.src[self.pos + 2..].find("*/") else {
                    return Err(self.err(start, "unclosed block comment in macro literal"));
                };
                self.pos = self.pos + 2 + rel + 2;
                continue;
            }
            break;
        }
        Ok(())
    }

    fn parse_value(&mut self) -> Result<JsonValue, SkinDiagnostic> {
        self.skip_ws()?;
        let start = self.pos;
        if start >= self.bytes.len() {
            return Err(self.err(start, "unexpected end of macro literal"));
        }
        match self.bytes[start] {
            b'{' => self.parse_object(),
            b'[' => self.parse_array(),
            b'"' | b'\'' | b'`' => self.parse_string().map(JsonValue::String),
            b'-' | b'0'..=b'9' => self.parse_number(),
            _ if is_ident_start(self.bytes[start]) => {
                let ident = self.read_ident();
                match ident.as_str() {
                    "true" => Ok(JsonValue::Bool(true)),
                    "false" => Ok(JsonValue::Bool(false)),
                    "null" => Ok(JsonValue::Null),
                    _ => Err(self.err(
                        start,
                        format!(
                            "non-literal identifier `{ident}` is not allowed inside static macro (`defineMeta`/`defineParams`/`definePresets`)"
                        ),
                    )),
                }
            }
            other => Err(self.err(
                start,
                format!(
                    "unexpected character `{}` in static macro literal",
                    other as char
                ),
            )),
        }
    }

    fn parse_object(&mut self) -> Result<JsonValue, SkinDiagnostic> {
        self.pos += 1; // '{'
        let mut map = serde_json::Map::new();
        loop {
            self.skip_ws()?;
            if self.pos >= self.bytes.len() {
                return Err(self.err(self.pos, "unclosed `{` in macro literal"));
            }
            if self.bytes[self.pos] == b'}' {
                self.pos += 1;
                return Ok(JsonValue::Object(map));
            }
            let key_pos = self.pos;
            let key = match self.bytes[self.pos] {
                b'"' | b'\'' | b'`' => self.parse_string()?,
                b if is_ident_start(b) => self.read_ident(),
                _ => {
                    return Err(self.err(key_pos, "expected property key in object literal"));
                }
            };
            self.skip_ws()?;
            if self.bytes.get(self.pos) != Some(&b':') {
                return Err(self.err(
                    self.pos,
                    format!("expected `:` after object key `{key}` (computed/shorthand runtime properties are not allowed)"),
                ));
            }
            self.pos += 1;
            let val = self.parse_value()?;
            map.insert(key, val);
            self.skip_ws()?;
            match self.bytes.get(self.pos) {
                Some(b',') => self.pos += 1,
                Some(b'}') => {}
                _ => return Err(self.err(self.pos, "expected `,` or `}` in object literal")),
            }
        }
    }

    fn parse_array(&mut self) -> Result<JsonValue, SkinDiagnostic> {
        self.pos += 1; // '['
        let mut items = Vec::new();
        loop {
            self.skip_ws()?;
            if self.pos >= self.bytes.len() {
                return Err(self.err(self.pos, "unclosed `[` in macro literal"));
            }
            if self.bytes[self.pos] == b']' {
                self.pos += 1;
                return Ok(JsonValue::Array(items));
            }
            items.push(self.parse_value()?);
            self.skip_ws()?;
            match self.bytes.get(self.pos) {
                Some(b',') => self.pos += 1,
                Some(b']') => {}
                _ => return Err(self.err(self.pos, "expected `,` or `]` in array literal")),
            }
        }
    }

    fn parse_string(&mut self) -> Result<String, SkinDiagnostic> {
        let start = self.pos;
        let quote = self.bytes[self.pos];
        self.pos += 1;
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if quote == b'`' && b == b'$' && self.bytes.get(self.pos + 1) == Some(&b'{') {
                return Err(self.err(
                    self.pos,
                    "template interpolation `${...}` is not allowed in static macro literal",
                ));
            }
            if b == b'\\' {
                self.pos += 1;
                if self.pos >= self.bytes.len() {
                    return Err(self.err(start, "unclosed string escape"));
                }
                let esc = self.bytes[self.pos];
                self.pos += 1;
                match esc {
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'\\' => out.push('\\'),
                    b'"' => out.push('"'),
                    b'\'' => out.push('\''),
                    b'`' => out.push('`'),
                    b'0' => out.push('\0'),
                    b'u' => {
                        let hex = self
                            .src
                            .get(self.pos..self.pos + 4)
                            .ok_or_else(|| self.err(self.pos, "invalid \\u escape"))?;
                        let code = u32::from_str_radix(hex, 16)
                            .map_err(|_| self.err(self.pos, "invalid \\u hex escape"))?;
                        let ch = char::from_u32(code)
                            .ok_or_else(|| self.err(self.pos, "invalid unicode codepoint"))?;
                        out.push(ch);
                        self.pos += 4;
                    }
                    other => out.push(other as char),
                }
                continue;
            }
            if b == quote {
                self.pos += 1;
                return Ok(out);
            }
            let ch = self.src[self.pos..].chars().next().unwrap();
            out.push(ch);
            self.pos += ch.len_utf8();
        }
        Err(self.err(start, "unclosed string literal"))
    }

    fn parse_number(&mut self) -> Result<JsonValue, SkinDiagnostic> {
        let start = self.pos;
        if self.bytes[self.pos] == b'-' {
            self.pos += 1;
        }
        while self.pos < self.bytes.len()
            && (self.bytes[self.pos].is_ascii_digit()
                || matches!(self.bytes[self.pos], b'.' | b'e' | b'E' | b'+' | b'-'))
        {
            if (self.bytes[self.pos] == b'+' || self.bytes[self.pos] == b'-')
                && !matches!(self.bytes[self.pos - 1], b'e' | b'E')
            {
                break;
            }
            self.pos += 1;
        }
        let slice = &self.src[start..self.pos];
        if !slice.contains(['.', 'e', 'E'])
            && let Ok(i) = slice.parse::<i64>()
        {
            return Ok(JsonValue::Number(i.into()));
        }
        let f: f64 = slice
            .parse()
            .map_err(|_| self.err(start, format!("invalid number `{slice}`")))?;
        let num = serde_json::Number::from_f64(f)
            .ok_or_else(|| self.err(start, format!("non-finite number `{slice}`")))?;
        Ok(JsonValue::Number(num))
    }

    fn read_ident(&mut self) -> String {
        let start = self.pos;
        while self.pos < self.bytes.len() && is_ident_continue(self.bytes[self.pos]) {
            self.pos += 1;
        }
        self.src[start..self.pos].to_owned()
    }
}

fn is_ident_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_' || b == b'$'
}

fn is_ident_continue(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'$'
}

fn skip_js_ws_only(code: &str, mut pos: usize) -> usize {
    let bytes = code.as_bytes();
    while pos < bytes.len() && bytes[pos].is_ascii_whitespace() {
        pos += 1;
    }
    pos
}

fn skip_js_ws_and_comments(
    code: &str,
    mut pos: usize,
    base: usize,
    full_source: &str,
    map: &SourceMap,
    diags: &mut Vec<SkinDiagnostic>,
) -> usize {
    let bytes = code.as_bytes();
    loop {
        while pos < bytes.len() && bytes[pos].is_ascii_whitespace() {
            pos += 1;
        }
        if code[pos..].starts_with("//") {
            while pos < bytes.len() && bytes[pos] != b'\n' {
                pos += 1;
            }
            continue;
        }
        if code[pos..].starts_with("/*") {
            match code[pos + 2..].find("*/") {
                Some(rel) => pos = pos + 2 + rel + 2,
                None => {
                    diags.push(map.error(
                        full_source,
                        base + pos,
                        "script",
                        "unclosed block comment",
                    ));
                    return bytes.len();
                }
            }
            continue;
        }
        break;
    }
    pos
}

fn skip_js_string(code: &str, start: usize) -> Option<usize> {
    let bytes = code.as_bytes();
    let q = bytes[start];
    let mut i = start + 1;
    while i < bytes.len() {
        if bytes[i] == b'\\' {
            i += 2;
            continue;
        }
        if bytes[i] == q {
            return Some(i + 1);
        }
        i += 1;
    }
    None
}

fn find_balanced_paren(code: &str, open_paren: usize) -> Option<usize> {
    let bytes = code.as_bytes();
    if bytes.get(open_paren) != Some(&b'(') {
        return None;
    }
    let mut depth = 0usize;
    let mut i = open_paren;
    while i < bytes.len() {
        if code[i..].starts_with("//") {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if code[i..].starts_with("/*") {
            let rel = code[i + 2..].find("*/")?;
            i = i + 2 + rel + 2;
            continue;
        }
        if bytes[i] == b'"' || bytes[i] == b'\'' || bytes[i] == b'`' {
            i = skip_js_string(code, i)?;
            continue;
        }
        if bytes[i] == b'(' {
            depth += 1;
        } else if bytes[i] == b')' {
            depth -= 1;
            if depth == 0 {
                return Some(i - open_paren);
            }
        }
        i += 1;
    }
    None
}
