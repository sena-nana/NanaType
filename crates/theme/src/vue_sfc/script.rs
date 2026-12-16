//! `<script setup>` static macro extractor and runtime JS policy analyzer
//! powered by `oxc_parser`.

use std::collections::{BTreeMap, BTreeSet};

use oxc_allocator::Allocator;
use oxc_ast::ast::{
    Argument, ArrayExpressionElement, ArrowFunctionBody, BindingPattern, CallExpression,
    ChainElement, Declaration, ExportDefaultDeclarationKind, Expression, ForStatementInit,
    ForStatementLeft, ImportDeclarationSpecifier, MemberExpression, ObjectPropertyKind,
    PropertyKey, Statement, UnaryOperator, VariableDeclaration,
};
use oxc_parser::Source;
use oxc_span::{GetSpan, SourceType, Span};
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

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum ScriptArtifact {
    /// Only static literal macros (`defineMeta`, `defineParams`, `definePresets`) exist.
    /// Eligible for pure `capabilities = ["template"]` with zero Wasm.
    #[default]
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

fn is_static_macro(name: &str) -> bool {
    matches!(
        name,
        "defineMeta" | "defineParams" | "definePresets" | "defineParamGroups"
    )
}

fn unwrap_parens<'a>(mut expr: &'a Expression<'a>) -> &'a Expression<'a> {
    while let Expression::ParenthesizedExpression(paren) = expr {
        expr = &paren.expression;
    }
    expr
}

fn macro_call_from_stmt<'a>(
    stmt: &'a Statement<'a>,
) -> Option<(&'a str, &'a CallExpression<'a>, Span)> {
    match stmt {
        Statement::ExpressionStatement(expr_stmt) => {
            if let Expression::CallExpression(call) = unwrap_parens(&expr_stmt.expression)
                && let Expression::Identifier(id) = unwrap_parens(&call.callee)
                && is_static_macro(id.name.as_str())
            {
                return Some((id.name.as_str(), call, expr_stmt.span));
            }
            None
        }
        Statement::VariableDeclaration(var_decl) if var_decl.declarations.len() == 1 => {
            let decl = &var_decl.declarations[0];
            if let Some(init) = &decl.init
                && let Expression::CallExpression(call) = unwrap_parens(init)
                && let Expression::Identifier(id) = unwrap_parens(&call.callee)
                && is_static_macro(id.name.as_str())
            {
                return Some((id.name.as_str(), call, var_decl.span));
            }
            None
        }
        _ => None,
    }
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
    let allocator = Allocator::default();
    let parsed = Source::from_str(code, SourceType::mjs(), &allocator).parse();
    if !parsed.diagnostics.is_empty() {
        let mut errs = Vec::with_capacity(parsed.diagnostics.len());
        for d in &parsed.diagnostics {
            let local_offset = d
                .labels
                .first()
                .map(|l| l.offset() as usize)
                .unwrap_or(0)
                .min(code.len());
            errs.push(map.error(
                full_source,
                base + local_offset,
                "script.syntax",
                d.message.to_string(),
            ));
        }
        return Err(errs);
    }

    let mut diags = Vec::new();
    let mut macro_spans = Vec::new();
    let mut runtime_stmts = Vec::new();

    for stmt in &parsed.program.body {
        if matches!(stmt, Statement::EmptyStatement(_)) {
            continue;
        }
        if let Statement::ImportDeclaration(decl) = stmt {
            if decl.source.value == "@nanatype/vue" {
                let valid_specifiers = decl.specifiers.as_ref().is_none_or(|specs| {
                    specs
                        .iter()
                        .all(|s| matches!(s, ImportDeclarationSpecifier::ImportSpecifier(_)))
                });
                if valid_specifiers {
                    macro_spans.push(MacroSpan {
                        start: decl.span.start as usize,
                        end: decl.span.end as usize,
                    });
                } else {
                    diags.push(map.error(
                        full_source,
                        base + decl.span.start as usize,
                        "script.esm",
                        "default and namespace imports from `@nanatype/vue` are not supported; use named imports",
                    ));
                }
            } else {
                diags.push(map.error(
                    full_source,
                    base + decl.span.start as usize,
                    "script.esm",
                    format!(
                        "ESM `import` from `{}` is not supported in `<script setup>`; only `@nanatype/vue` imports are allowed",
                        decl.source.value.as_str().unwrap_or("")
                    ),
                ));
            }
            continue;
        }
        if matches!(
            stmt,
            Statement::ExportDefaultDeclaration(_)
                | Statement::ExportDeclaration(_)
                | Statement::ExportAllDeclaration(_)
        ) {
            diags.push(map.error(
                full_source,
                base + stmt.span().start as usize,
                "script.esm",
                "ESM `export` statements are not supported in `<script setup>`",
            ));
            continue;
        }
        if let Some((macro_name, call, span)) = macro_call_from_stmt(stmt) {
            macro_spans.push(MacroSpan {
                start: span.start as usize,
                end: span.end as usize,
            });
            extract_macro_call(
                macro_name,
                call,
                base,
                full_source,
                map,
                &mut analysis,
                &mut diags,
            );
        } else {
            runtime_stmts.push(stmt);
        }
    }

    if !diags.is_empty() {
        return Err(diags);
    }

    let mut scanner = RuntimeScanner {
        used_apis: BTreeSet::new(),
        declared_state_keys: BTreeSet::new(),
        declared_commands: BTreeSet::new(),
        macro_errors: Vec::new(),
    };
    for stmt in &runtime_stmts {
        scanner.scan_statement(stmt);
    }
    if !scanner.macro_errors.is_empty() {
        for (offset, msg) in scanner.macro_errors {
            diags.push(map.error(full_source, base + offset, "script.macro", msg));
        }
        return Err(diags);
    }

    if let Some(first_stmt) = runtime_stmts.first() {
        let rt_offset = base + (first_stmt.span().start as usize);
        if policy == ScriptPolicy::DeclarativeOnly {
            return Err(vec![map.error(
                full_source,
                rt_offset,
                "script.runtime",
                "runtime script statements are not allowed in declarative-only template mode (`capabilities = [\"template\"]`); remove runtime logic or enable the `script` capability",
            )]);
        }
        let stripped = strip_macro_spans(code, &macro_spans);
        analysis.artifact = ScriptArtifact::Module {
            source: stripped,
            used_apis: scanner.used_apis.into_iter().collect(),
            declared_state_keys: scanner.declared_state_keys.into_iter().collect(),
            declared_commands: scanner.declared_commands.into_iter().collect(),
        };
    } else {
        analysis.artifact = ScriptArtifact::None;
    }

    Ok(analysis)
}

fn extract_macro_call(
    macro_name: &str,
    call: &CallExpression<'_>,
    base: usize,
    full_source: &str,
    map: &SourceMap,
    analysis: &mut ScriptAnalysis,
    diags: &mut Vec<SkinDiagnostic>,
) {
    let call_offset = base + (call.span.start as usize);
    if call.arguments.len() != 1 {
        diags.push(map.error(
            full_source,
            call_offset,
            "script.macro",
            format!("`{macro_name}` expects a single literal argument"),
        ));
        return;
    }
    let Some(arg_expr) = call.arguments[0].as_expression() else {
        diags.push(map.error(
            full_source,
            call_offset,
            "script.macro",
            format!("`{macro_name}` does not support spread arguments"),
        ));
        return;
    };
    match expr_to_json(arg_expr) {
        Ok(val) => apply_macro_value(
            macro_name,
            val,
            call_offset,
            full_source,
            map,
            analysis,
            diags,
        ),
        Err((err_span, msg)) => {
            diags.push(map.error(
                full_source,
                base + (err_span.start as usize),
                "script.macro",
                msg,
            ));
        }
    }
}

fn expr_to_json<'a>(expr: &'a Expression<'a>) -> Result<JsonValue, (Span, String)> {
    match unwrap_parens(expr) {
        Expression::ObjectExpression(obj) => {
            let mut map = serde_json::Map::new();
            for prop_kind in &obj.properties {
                match prop_kind {
                    ObjectPropertyKind::ObjectProperty(prop) => {
                        let key = match &prop.key {
                            PropertyKey::StaticIdentifier(id) => id.name.as_str().to_owned(),
                            PropertyKey::StaticStringLiteral(s) => s
                                .value
                                .as_str()
                                .ok_or_else(|| {
                                    (
                                        prop.key.span(),
                                        "invalid surrogate in property key".to_owned(),
                                    )
                                })?
                                .to_owned(),
                            PropertyKey::StaticNumericLiteral(n) => n.raw.as_ref().map_or_else(
                                || n.value.to_string(),
                                |r| r.as_str().to_owned(),
                            ),
                            _ => {
                                return Err((
                                    prop.key.span(),
                                    "computed or unsupported property key in static compile-time macro"
                                        .to_owned(),
                                ));
                            }
                        };
                        let val = expr_to_json(&prop.value)?;
                        map.insert(key, val);
                    }
                    ObjectPropertyKind::MethodProperty(m) => {
                        return Err((
                            m.span,
                            "method properties are not allowed in static compile-time macros"
                                .to_owned(),
                        ));
                    }
                    ObjectPropertyKind::SpreadProperty(spread) => {
                        return Err((
                            spread.span,
                            "spread properties are not allowed in static compile-time macros"
                                .to_owned(),
                        ));
                    }
                }
            }
            Ok(JsonValue::Object(map))
        }
        Expression::ArrayExpression(arr) => {
            let mut items = Vec::with_capacity(arr.elements.len());
            for elem in &arr.elements {
                match elem {
                    ArrayExpressionElement::SpreadElement(spread) => {
                        return Err((
                            spread.span,
                            "spread elements are not allowed in static compile-time macros"
                                .to_owned(),
                        ));
                    }
                    ArrayExpressionElement::Elision(elision) => {
                        return Err((
                            elision.span,
                            "sparse array holes are not allowed in static compile-time macros"
                                .to_owned(),
                        ));
                    }
                    _ => {
                        let e = elem.to_expression();
                        items.push(expr_to_json(e)?);
                    }
                }
            }
            Ok(JsonValue::Array(items))
        }
        Expression::StringLiteral(s) => {
            let text = s.value.as_str().ok_or_else(|| {
                (
                    s.span,
                    "invalid surrogate in string literal".to_owned(),
                )
            })?;
            Ok(JsonValue::String(text.to_owned()))
        }
        Expression::TemplateLiteral(tpl) if tpl.expressions.is_empty() => {
            let cooked = tpl
                .quasis
                .first()
                .and_then(|q| q.value.cooked.as_ref())
                .and_then(|s| s.as_str())
                .unwrap_or_default()
                .to_owned();
            Ok(JsonValue::String(cooked))
        }
        Expression::NumericLiteral(n) => number_to_json(n.value, n.span),
        Expression::BooleanLiteral(b) => Ok(JsonValue::Bool(b.value)),
        Expression::NullLiteral(_) => Ok(JsonValue::Null),
        Expression::UnaryExpression(u) => {
            if let Expression::NumericLiteral(n) = unwrap_parens(&u.argument) {
                match u.operator {
                    UnaryOperator::UnaryNegation => number_to_json(-n.value, u.span),
                    UnaryOperator::UnaryPlus => number_to_json(n.value, u.span),
                    _ => Err((
                        u.span,
                        "only static JSON-like literals are allowed in compile-time macros"
                            .to_owned(),
                    )),
                }
            } else {
                Err((
                    u.span,
                    "only static JSON-like literals are allowed in compile-time macros".to_owned(),
                ))
            }
        }
        other => Err((
            other.span(),
            "only static JSON-like literals (no variables, calls, or dynamic expressions) are allowed in compile-time macros".to_owned(),
        )),
    }
}

fn number_to_json(n: f64, span: Span) -> Result<JsonValue, (Span, String)> {
    if !n.is_finite() {
        return Err((
            span,
            "non-finite numbers are not allowed in macros".to_owned(),
        ));
    }
    if n.fract() == 0.0 && n >= (i64::MIN as f64) && n <= (i64::MAX as f64) {
        let i = n as i64;
        if (i as f64) == n {
            return Ok(JsonValue::Number(serde_json::Number::from(i)));
        }
    }
    serde_json::Number::from_f64(n)
        .map(JsonValue::Number)
        .ok_or_else(|| (span, "invalid number in macro".to_owned()))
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

struct RuntimeScanner {
    used_apis: BTreeSet<ScriptApi>,
    declared_state_keys: BTreeSet<String>,
    declared_commands: BTreeSet<String>,
    macro_errors: Vec<(usize, String)>,
}

impl RuntimeScanner {
    fn scan_statements<'a>(&mut self, stmts: &[Statement<'a>]) {
        for stmt in stmts {
            self.scan_statement(stmt);
        }
    }

    fn scan_statement<'a>(&mut self, stmt: &'a Statement<'a>) {
        match stmt {
            Statement::BlockStatement(b) => self.scan_statements(&b.body),
            Statement::ExpressionStatement(e) => self.scan_expression(&e.expression, None),
            Statement::ReturnStatement(r) => {
                if let Some(arg) = &r.argument {
                    self.scan_expression(arg, None);
                }
            }
            Statement::ThrowStatement(t) => self.scan_expression(&t.argument, None),
            Statement::IfStatement(i) => {
                self.scan_expression(&i.test, None);
                self.scan_statement(&i.consequent);
                if let Some(alt) = &i.alternate {
                    self.scan_statement(alt);
                }
            }
            Statement::WhileStatement(w) => {
                self.scan_expression(&w.test, None);
                self.scan_statement(&w.body);
            }
            Statement::DoWhileStatement(d) => {
                self.scan_statement(&d.body);
                self.scan_expression(&d.test, None);
            }
            Statement::ForStatement(f) => {
                if let Some(init) = &f.init {
                    match init {
                        ForStatementInit::VariableDeclaration(v) => self.scan_var_decl(v),
                        _ => {
                            if let Some(e) = init.as_expression() {
                                self.scan_expression(e, None);
                            }
                        }
                    }
                }
                if let Some(test) = &f.test {
                    self.scan_expression(test, None);
                }
                if let Some(update) = &f.update {
                    self.scan_expression(update, None);
                }
                self.scan_statement(&f.body);
            }
            Statement::ForInStatement(f) => {
                if let ForStatementLeft::VariableDeclaration(v) = &f.left {
                    self.scan_var_decl(v);
                }
                self.scan_expression(&f.right, None);
                self.scan_statement(&f.body);
            }
            Statement::ForOfStatement(f) => {
                if let ForStatementLeft::VariableDeclaration(v) = &f.left {
                    self.scan_var_decl(v);
                }
                self.scan_expression(&f.right, None);
                self.scan_statement(&f.body);
            }
            Statement::SwitchStatement(s) => {
                self.scan_expression(&s.discriminant, None);
                for case in &s.cases {
                    if let Some(test) = &case.test {
                        self.scan_expression(test, None);
                    }
                    self.scan_statements(&case.consequent);
                }
            }
            Statement::TryStatement(t) => {
                self.scan_statements(&t.block.body);
                if let Some(handler) = &t.handler {
                    self.scan_statements(&handler.body.body);
                }
                if let Some(fin) = &t.finalizer {
                    self.scan_statements(&fin.body);
                }
            }
            Statement::LabeledStatement(l) => self.scan_statement(&l.body),
            Statement::WithStatement(w) => {
                self.scan_expression(&w.object, None);
                self.scan_statement(&w.body);
            }
            Statement::VariableDeclaration(v) => self.scan_var_decl(v),
            Statement::FunctionDeclaration(f) => {
                if let Some(body) = &f.body {
                    self.scan_statements(&body.statements);
                }
            }
            Statement::ClassDeclaration(_) => {}
            Statement::ExportDefaultDeclaration(e) => match &e.declaration {
                ExportDefaultDeclarationKind::FunctionDeclaration(f) => {
                    if let Some(body) = &f.body {
                        self.scan_statements(&body.statements);
                    }
                }
                _ => {
                    if let Some(expr) = e.declaration.as_expression() {
                        self.scan_expression(expr, None);
                    }
                }
            },
            Statement::ExportDeclaration(e) => {
                self.scan_declaration(&e.declaration);
            }
            Statement::EmptyStatement(_)
            | Statement::BreakStatement(_)
            | Statement::ContinueStatement(_)
            | Statement::DebuggerStatement(_)
            | Statement::ImportDeclaration(_)
            | Statement::ExportAllDeclaration(_) => {}
            _ => {}
        }
    }

    fn scan_declaration<'a>(&mut self, decl: &'a Declaration<'a>) {
        match decl {
            Declaration::VariableDeclaration(v) => self.scan_var_decl(v),
            Declaration::FunctionDeclaration(f) => {
                if let Some(body) = &f.body {
                    self.scan_statements(&body.statements);
                }
            }
            Declaration::ClassDeclaration(_) => {}
            _ => {}
        }
    }

    fn scan_var_decl<'a>(&mut self, v: &'a VariableDeclaration<'a>) {
        for decl in &v.declarations {
            let var_name = match &decl.id {
                BindingPattern::BindingIdentifier(id) => Some(id.name.as_str()),
                _ => None,
            };
            if let Some(init) = &decl.init {
                self.scan_expression(init, var_name);
            }
        }
    }

    fn scan_expression<'a>(&mut self, expr: &'a Expression<'a>, direct_var: Option<&str>) {
        match expr {
            Expression::ParenthesizedExpression(p) => {
                self.scan_expression(&p.expression, direct_var)
            }
            Expression::CallExpression(call) => {
                if let Expression::Identifier(id) = unwrap_parens(&call.callee) {
                    let name = id.name.as_str();
                    if is_static_macro(name) {
                        self.macro_errors.push((
                            call.span.start as usize,
                            format!("compile-time macro `{name}` must be a top-level statement"),
                        ));
                    } else if let Some(api) = ScriptApi::from_ident(name) {
                        self.used_apis.insert(api);
                        match api {
                            ScriptApi::Reactive => {
                                let extracted = call
                                    .arguments
                                    .first()
                                    .and_then(|a| a.as_expression())
                                    .map(unwrap_parens)
                                    .and_then(|e| match e {
                                        Expression::ObjectExpression(obj) => {
                                            let mut count = 0usize;
                                            for pk in &obj.properties {
                                                if let ObjectPropertyKind::ObjectProperty(prop) = pk
                                                {
                                                    match &prop.key {
                                                        PropertyKey::StaticIdentifier(k) => {
                                                            self.declared_state_keys
                                                                .insert(k.name.as_str().to_owned());
                                                            count += 1;
                                                        }
                                                        PropertyKey::StaticStringLiteral(s) => {
                                                            if let Some(txt) = s.value.as_str() {
                                                                self.declared_state_keys
                                                                    .insert(txt.to_owned());
                                                                count += 1;
                                                            }
                                                        }
                                                        _ => {}
                                                    }
                                                }
                                            }
                                            Some(count)
                                        }
                                        _ => None,
                                    });
                                if extracted.unwrap_or(0) == 0
                                    && let Some(v) = direct_var
                                {
                                    self.declared_state_keys.insert(v.to_owned());
                                }
                            }
                            ScriptApi::Computed => {
                                if let Some(v) = direct_var {
                                    self.declared_state_keys.insert(v.to_owned());
                                }
                            }
                            ScriptApi::ExportBinding => {
                                if let Some(s) = first_string_arg(&call.arguments) {
                                    self.declared_state_keys.insert(s);
                                }
                            }
                            ScriptApi::DefineCommand => {
                                if let Some(cmd) = first_string_arg(&call.arguments) {
                                    self.declared_commands.insert(cmd);
                                }
                            }
                            _ => {}
                        }
                    }
                }
                self.scan_expression(&call.callee, None);
                for arg in &call.arguments {
                    self.scan_argument(arg);
                }
            }
            Expression::ImportExpression(imp) => {
                self.macro_errors.push((
                    imp.span.start as usize,
                    "dynamic `import()` is not supported in `<script setup>`".into(),
                ));
            }
            Expression::NewExpression(n) => {
                self.scan_expression(&n.callee, None);
                for arg in &n.arguments {
                    self.scan_argument(arg);
                }
            }
            Expression::FunctionExpression(f) => {
                if let Some(body) = &f.body {
                    self.scan_statements(&body.statements);
                }
            }
            Expression::ArrowFunctionExpression(a) => match &a.body {
                ArrowFunctionBody::FunctionBody(body) => {
                    self.scan_statements(&body.statements);
                }
                _ => {
                    if let Some(e) = a.body.as_expression() {
                        self.scan_expression(e, None);
                    }
                }
            },
            Expression::ObjectExpression(obj) => {
                for pk in &obj.properties {
                    match pk {
                        ObjectPropertyKind::ObjectProperty(prop) => {
                            if let Some(k) = prop.key.as_expression() {
                                self.scan_expression(k, None);
                            }
                            self.scan_expression(&prop.value, None);
                        }
                        ObjectPropertyKind::MethodProperty(m) => {
                            if let Some(k) = m.key.as_expression() {
                                self.scan_expression(k, None);
                            }
                            if let Some(body) = &m.value.body {
                                self.scan_statements(&body.statements);
                            }
                        }
                        ObjectPropertyKind::SpreadProperty(spread) => {
                            self.scan_expression(&spread.argument, None);
                        }
                    }
                }
            }
            Expression::ArrayExpression(arr) => {
                for elem in &arr.elements {
                    match elem {
                        ArrayExpressionElement::SpreadElement(s) => {
                            self.scan_expression(&s.argument, None);
                        }
                        ArrayExpressionElement::Elision(_) => {}
                        _ => self.scan_expression(elem.to_expression(), None),
                    }
                }
            }
            Expression::TemplateLiteral(tpl) => {
                for e in &tpl.expressions {
                    self.scan_expression(e, None);
                }
            }
            Expression::TaggedTemplateExpression(tt) => {
                self.scan_expression(&tt.tag, None);
                for e in &tt.quasi.expressions {
                    self.scan_expression(e, None);
                }
            }
            Expression::SequenceExpression(seq) => {
                for e in &seq.expressions {
                    self.scan_expression(e, None);
                }
            }
            Expression::ConditionalExpression(c) => {
                self.scan_expression(&c.test, None);
                self.scan_expression(&c.consequent, None);
                self.scan_expression(&c.alternate, None);
            }
            Expression::BinaryExpression(b) => {
                self.scan_expression(&b.left, None);
                self.scan_expression(&b.right, None);
            }
            Expression::LogicalExpression(l) => {
                self.scan_expression(&l.left, None);
                self.scan_expression(&l.right, None);
            }
            Expression::AssignmentExpression(a) => {
                self.scan_expression(&a.right, None);
            }
            Expression::UnaryExpression(u) => self.scan_expression(&u.argument, None),
            Expression::UpdateExpression(_) => {}
            Expression::AwaitExpression(a) => self.scan_expression(&a.argument, None),
            Expression::YieldExpression(y) => {
                if let Some(arg) = &y.argument {
                    self.scan_expression(arg, None);
                }
            }
            Expression::ChainExpression(c) => match &c.expression {
                ChainElement::CallExpression(call) => {
                    self.scan_expression(&call.callee, None);
                    for arg in &call.arguments {
                        self.scan_argument(arg);
                    }
                }
                _ => {
                    if let Some(m) = c.expression.as_member_expression() {
                        self.scan_member(m);
                    }
                }
            },
            Expression::ComputedMemberExpression(m) => {
                self.scan_expression(&m.object, None);
                self.scan_expression(&m.expression, None);
            }
            Expression::StaticMemberExpression(m) => {
                self.scan_expression(&m.object, None);
            }
            Expression::PrivateFieldExpression(m) => {
                self.scan_expression(&m.object, None);
            }
            _ => {}
        }
    }

    fn scan_argument<'a>(&mut self, arg: &'a Argument<'a>) {
        match arg {
            Argument::SpreadElement(s) => self.scan_expression(&s.argument, None),
            _ => self.scan_expression(arg.to_expression(), None),
        }
    }

    fn scan_member<'a>(&mut self, m: &'a MemberExpression<'a>) {
        match m {
            MemberExpression::ComputedMemberExpression(c) => {
                self.scan_expression(&c.object, None);
                self.scan_expression(&c.expression, None);
            }
            MemberExpression::StaticMemberExpression(s) => {
                self.scan_expression(&s.object, None);
            }
            MemberExpression::PrivateFieldExpression(p) => {
                self.scan_expression(&p.object, None);
            }
        }
    }
}

fn first_string_arg<'a>(args: &[Argument<'a>]) -> Option<String> {
    let expr = args.first()?.as_expression()?;
    match unwrap_parens(expr) {
        Expression::StringLiteral(s) => s.value.as_str().map(str::to_owned),
        Expression::TemplateLiteral(tpl) if tpl.expressions.is_empty() => tpl
            .quasis
            .first()
            .and_then(|q| q.value.cooked.as_ref())
            .and_then(|s| s.as_str())
            .map(str::to_owned),
        _ => None,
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
