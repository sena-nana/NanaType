//! `<script setup>` static macro extractor and runtime JS policy analyzer
//! powered by `oxc_parser`.

use std::collections::{BTreeMap, BTreeSet};

use oxc_allocator::Allocator;
use oxc_ast::ast::{
    Argument, ArrayAssignmentTargetElement, ArrayExpressionElement, ArrayPatternElement,
    ArrowFunctionBody, AssignmentTarget, AssignmentTargetMaybeDefault, AssignmentTargetProperty,
    BindingPattern, CallExpression, ChainElement, Class, ClassElement, Declaration,
    ExportDefaultDeclarationKind, Expression, ForStatementInit, ForStatementLeft, FormalParameters,
    Function, ImportDeclarationSpecifier, MemberExpression, ObjectPropertyKind, PropertyKey,
    SimpleAssignmentTarget, Statement, UnaryOperator, VariableDeclaration,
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

const NANATYPE_VUE_EXPORTS: &[&str] = &[
    "defineMeta",
    "defineParams",
    "definePresets",
    "defineParamGroups",
    "reactive",
    "computed",
    "onEvent",
    "onTick",
    "defineCommand",
    "useData",
    "drawCanvas",
    "exportBinding",
    "NanaFrame",
    "NanaPanel",
    "NanaCard",
    "NanaBadge",
    "NanaProgress",
    "NanaDivider",
    "NanaAvatar",
    "NanaHeader",
    "NanaListItem",
    "NanaAlert",
    "NanaStat",
    "NanaDialogue",
    "NanaLog",
    "NanaCanvas",
    "Row",
    "Col",
    "Column",
    "Box",
    "Overlay",
    "Spacer",
    "Marquee",
    "Text",
    "RichText",
    "Image",
    "Progress",
    "Badge",
    "Divider",
    "DialogueFrame",
    "DialogueSurface",
    "DialogueContent",
    "DialogueText",
    "DialogueReply",
    "DialogueNameplate",
    "DialoguePortrait",
    "DialogueDecor",
    "DialogueShaders",
    "DialogueTail",
    "DialogueContinue",
    "DialogueSweep",
    "LogFrame",
    "LogPanel",
    "LogDecor",
    "LogTitle",
    "LogList",
    "LogRow",
    "LogRowField",
    "LogRowSection",
    "LogSearch",
    "Decor",
    "Shader",
    "Component",
];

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
                let mut valid = true;
                match &decl.specifiers {
                    Some(specs) if !specs.is_empty() => {
                        for s in specs {
                            match s {
                                ImportDeclarationSpecifier::ImportSpecifier(named) => {
                                    let imported = named.imported.name().as_str();
                                    let local = named.local.name.as_str();
                                    if local != imported {
                                        valid = false;
                                        diags.push(map.error(
                                            full_source,
                                            base + named.span.start as usize,
                                            "script.esm",
                                            format!(
                                                "aliased `@nanatype/vue` import `{imported} as {local}` is not supported"
                                            ),
                                        ));
                                    } else if !NANATYPE_VUE_EXPORTS.contains(&imported) {
                                        valid = false;
                                        diags.push(map.error(
                                            full_source,
                                            base + named.span.start as usize,
                                            "script.esm",
                                            format!("unknown `@nanatype/vue` import `{imported}`"),
                                        ));
                                    }
                                }
                                _ => {
                                    valid = false;
                                    diags.push(map.error(
                                        full_source,
                                        base + decl.span.start as usize,
                                        "script.esm",
                                        "default and namespace imports from `@nanatype/vue` are not supported; use named imports",
                                    ));
                                }
                            }
                        }
                    }
                    _ => {
                        valid = false;
                        diags.push(map.error(
                            full_source,
                            base + decl.span.start as usize,
                            "script.esm",
                            "side-effect `import '@nanatype/vue'` is not supported; use named imports",
                        ));
                    }
                }
                if valid {
                    macro_spans.push(MacroSpan {
                        start: decl.span.start as usize,
                        end: decl.span.end as usize,
                    });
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
        standalone_computeds: Vec::new(),
        exported_computed_vars: BTreeSet::new(),
        macro_errors: Vec::new(),
    };
    for stmt in &runtime_stmts {
        scanner.scan_statement(stmt);
    }
    for (var_name, offset) in &scanner.standalone_computeds {
        if var_name
            .as_deref()
            .is_none_or(|name| !scanner.exported_computed_vars.contains(name))
        {
            scanner.macro_errors.push((
                *offset,
                "unexported standalone `computed(...)` is not supported; define it inside `reactive({ ... })` or pass it to `exportBinding(key, ...)`".into(),
            ));
        }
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
    standalone_computeds: Vec<(Option<String>, usize)>,
    exported_computed_vars: BTreeSet<String>,
    macro_errors: Vec<(usize, String)>,
}

fn direct_call_ident<'a>(expr: &'a Expression<'a>, target: &str) -> Option<&'a CallExpression<'a>> {
    match unwrap_parens(expr) {
        Expression::CallExpression(call) => {
            matches!(unwrap_parens(&call.callee), Expression::Identifier(id) if id.name == target)
                .then_some(call.as_ref())
        }
        _ => None,
    }
}

fn is_primitive_or_array_expr(expr: &Expression<'_>) -> bool {
    matches!(
        unwrap_parens(expr),
        Expression::NumericLiteral(_)
            | Expression::StringLiteral(_)
            | Expression::BooleanLiteral(_)
            | Expression::NullLiteral(_)
            | Expression::BigIntLiteral(_)
            | Expression::RegExpLiteral(_)
            | Expression::TemplateLiteral(_)
            | Expression::ArrayExpression(_)
            | Expression::UnaryExpression(_)
    ) || matches!(unwrap_parens(expr), Expression::Identifier(id) if id.name == "undefined")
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
                match &f.left {
                    ForStatementLeft::VariableDeclaration(v) => self.scan_var_decl(v),
                    _ => {
                        if let Some(target) = f.left.as_assignment_target() {
                            self.scan_assignment_target(target);
                        }
                    }
                }
                self.scan_expression(&f.right, None);
                self.scan_statement(&f.body);
            }
            Statement::ForOfStatement(f) => {
                match &f.left {
                    ForStatementLeft::VariableDeclaration(v) => self.scan_var_decl(v),
                    _ => {
                        if let Some(target) = f.left.as_assignment_target() {
                            self.scan_assignment_target(target);
                        }
                    }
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
                    if let Some(param) = &handler.param {
                        self.scan_binding_pattern(&param.pattern);
                    }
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
            Statement::FunctionDeclaration(f) => self.scan_function(f),
            Statement::ClassDeclaration(c) => self.scan_class(c),
            Statement::ExportDefaultDeclaration(e) => match &e.declaration {
                ExportDefaultDeclarationKind::FunctionDeclaration(f) => self.scan_function(f),
                ExportDefaultDeclarationKind::ClassDeclaration(c) => self.scan_class(c),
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
            Declaration::FunctionDeclaration(f) => self.scan_function(f),
            Declaration::ClassDeclaration(c) => self.scan_class(c),
            _ => {}
        }
    }

    fn scan_function<'a>(&mut self, f: &'a Function<'a>) {
        self.scan_formal_parameters(&f.params);
        if let Some(body) = &f.body {
            self.scan_statements(&body.statements);
        }
    }

    fn scan_formal_parameters<'a>(&mut self, params: &'a FormalParameters<'a>) {
        for p in &params.items {
            self.scan_binding_pattern(&p.pattern);
            if let Some(init) = &p.initializer {
                self.scan_expression(init, None);
            }
        }
        if let Some(rest) = &params.rest {
            self.scan_binding_pattern(&rest.rest.argument);
        }
    }

    fn scan_binding_pattern<'a>(&mut self, pat: &'a BindingPattern<'a>) {
        match pat {
            BindingPattern::BindingIdentifier(_) => {}
            BindingPattern::ObjectPattern(obj) => {
                for prop in &obj.properties {
                    self.scan_property_key(&prop.key);
                    self.scan_binding_pattern(&prop.value);
                }
                if let Some(rest) = &obj.rest {
                    self.scan_binding_pattern(&rest.argument);
                }
            }
            BindingPattern::ArrayPattern(arr) => {
                for elem in &arr.elements {
                    if !matches!(elem, ArrayPatternElement::Elision(_))
                        && let Some(bp) = elem.as_binding_pattern()
                    {
                        self.scan_binding_pattern(bp);
                    }
                }
                if let Some(rest) = &arr.rest {
                    self.scan_binding_pattern(&rest.argument);
                }
            }
            BindingPattern::AssignmentPattern(ap) => {
                self.scan_binding_pattern(&ap.left);
                self.scan_expression(&ap.right, None);
            }
        }
    }

    fn scan_property_key<'a>(&mut self, key: &'a PropertyKey<'a>) {
        if let Some(expr) = key.as_expression() {
            self.scan_expression(expr, None);
        }
    }

    fn scan_class<'a>(&mut self, c: &'a Class<'a>) {
        for d in &c.decorators {
            self.scan_expression(&d.expression, None);
        }
        if let Some(h) = &c.heritage {
            self.scan_expression(&h.expression, None);
        }
        for el in &c.body.body {
            match el {
                ClassElement::StaticBlock(sb) => self.scan_statements(&sb.body),
                ClassElement::MethodDefinition(m) => {
                    for d in &m.decorators {
                        self.scan_expression(&d.expression, None);
                    }
                    self.scan_property_key(&m.key);
                    self.scan_function(&m.value);
                }
                ClassElement::PropertyDefinition(p) => {
                    for d in &p.decorators {
                        self.scan_expression(&d.expression, None);
                    }
                    self.scan_property_key(&p.key);
                    if let Some(val) = &p.value {
                        self.scan_expression(val, None);
                    }
                }
                ClassElement::AccessorProperty(a) => {
                    for d in &a.decorators {
                        self.scan_expression(&d.expression, None);
                    }
                    self.scan_property_key(&a.key);
                    if let Some(val) = &a.value {
                        self.scan_expression(val, None);
                    }
                }
                ClassElement::TSIndexSignature(_) => {}
            }
        }
    }

    fn scan_var_decl<'a>(&mut self, v: &'a VariableDeclaration<'a>) {
        for decl in &v.declarations {
            self.scan_binding_pattern(&decl.id);
            let var_name = match &decl.id {
                BindingPattern::BindingIdentifier(id) => Some(id.name.as_str()),
                _ => None,
            };
            if let Some(init) = &decl.init {
                self.scan_expression(init, var_name);
            }
        }
    }

    fn scan_call<'a>(&mut self, call: &'a CallExpression<'a>, direct_var: Option<&str>) {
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
                        self.scan_reactive_call(call);
                        return;
                    }
                    ScriptApi::Computed => {
                        self.standalone_computeds
                            .push((direct_var.map(str::to_owned), call.span.start as usize));
                    }
                    ScriptApi::ExportBinding => {
                        self.scan_export_binding_call(call);
                        return;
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

    fn scan_reactive_call<'a>(&mut self, call: &'a CallExpression<'a>) {
        match call.arguments.first().and_then(|a| a.as_expression()) {
            None => {
                self.macro_errors.push((
                    call.span.start as usize,
                    "`reactive(...)` requires a plain object argument".into(),
                ));
            }
            Some(arg0) if is_primitive_or_array_expr(arg0) => {
                self.macro_errors.push((
                    arg0.span().start as usize,
                    "`reactive(...)` requires an object literal, not a primitive or array".into(),
                ));
            }
            Some(arg0) => {
                if let Expression::ObjectExpression(obj) = unwrap_parens(arg0) {
                    for pk in &obj.properties {
                        match pk {
                            ObjectPropertyKind::ObjectProperty(prop) => {
                                match &prop.key {
                                    PropertyKey::StaticIdentifier(k) => {
                                        self.declared_state_keys.insert(k.name.as_str().to_owned());
                                    }
                                    PropertyKey::StaticStringLiteral(s) => {
                                        if let Some(txt) = s.value.as_str() {
                                            self.declared_state_keys.insert(txt.to_owned());
                                        }
                                    }
                                    _ => {}
                                }
                                self.scan_property_key(&prop.key);
                                if let Some(comp) = direct_call_ident(&prop.value, "computed") {
                                    self.used_apis.insert(ScriptApi::Computed);
                                    for c_arg in &comp.arguments {
                                        self.scan_argument(c_arg);
                                    }
                                } else {
                                    if let Expression::Identifier(val_id) =
                                        unwrap_parens(&prop.value)
                                    {
                                        self.exported_computed_vars
                                            .insert(val_id.name.as_str().to_owned());
                                    }
                                    self.scan_expression(&prop.value, None);
                                }
                            }
                            ObjectPropertyKind::MethodProperty(m) => {
                                self.scan_property_key(&m.key);
                                self.scan_function(&m.value);
                            }
                            ObjectPropertyKind::SpreadProperty(spread) => {
                                self.scan_expression(&spread.argument, None);
                            }
                        }
                    }
                    for arg in call.arguments.iter().skip(1) {
                        self.scan_argument(arg);
                    }
                    return;
                }
            }
        }
        self.scan_expression(&call.callee, None);
        for arg in &call.arguments {
            self.scan_argument(arg);
        }
    }

    fn scan_export_binding_call<'a>(&mut self, call: &'a CallExpression<'a>) {
        if let Some(s) = first_string_arg(&call.arguments) {
            self.declared_state_keys.insert(s);
        }
        self.scan_expression(&call.callee, None);
        if let Some(arg0) = call.arguments.first() {
            self.scan_argument(arg0);
        }
        if let Some(arg1) = call.arguments.get(1) {
            if let Some(expr) = arg1.as_expression() {
                if let Some(comp) = direct_call_ident(expr, "computed") {
                    self.used_apis.insert(ScriptApi::Computed);
                    for c_arg in &comp.arguments {
                        self.scan_argument(c_arg);
                    }
                } else {
                    if let Expression::Identifier(id) = unwrap_parens(expr) {
                        self.exported_computed_vars
                            .insert(id.name.as_str().to_owned());
                    }
                    self.scan_expression(expr, None);
                }
            } else {
                self.scan_argument(arg1);
            }
        }
        for arg in call.arguments.iter().skip(2) {
            self.scan_argument(arg);
        }
    }

    fn scan_expression<'a>(&mut self, expr: &'a Expression<'a>, direct_var: Option<&str>) {
        match expr {
            Expression::ParenthesizedExpression(p) => {
                self.scan_expression(&p.expression, direct_var)
            }
            Expression::CallExpression(call) => self.scan_call(call, direct_var),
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
            Expression::FunctionExpression(f) => self.scan_function(f),
            Expression::ArrowFunctionExpression(a) => {
                self.scan_formal_parameters(&a.params);
                match &a.body {
                    ArrowFunctionBody::FunctionBody(body) => {
                        self.scan_statements(&body.statements);
                    }
                    _ => {
                        if let Some(e) = a.body.as_expression() {
                            self.scan_expression(e, None);
                        }
                    }
                }
            }
            Expression::ClassExpression(c) => self.scan_class(c),
            Expression::ObjectExpression(obj) => {
                for pk in &obj.properties {
                    match pk {
                        ObjectPropertyKind::ObjectProperty(prop) => {
                            self.scan_property_key(&prop.key);
                            self.scan_expression(&prop.value, None);
                        }
                        ObjectPropertyKind::MethodProperty(m) => {
                            self.scan_property_key(&m.key);
                            self.scan_function(&m.value);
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
            Expression::PrivateInExpression(p) => {
                self.scan_expression(&p.right, None);
            }
            Expression::LogicalExpression(l) => {
                self.scan_expression(&l.left, None);
                self.scan_expression(&l.right, None);
            }
            Expression::AssignmentExpression(a) => {
                self.scan_assignment_target(&a.left);
                self.scan_expression(&a.right, None);
            }
            Expression::UnaryExpression(u) => self.scan_expression(&u.argument, None),
            Expression::UpdateExpression(u) => self.scan_simple_assignment_target(&u.argument),
            Expression::AwaitExpression(a) => self.scan_expression(&a.argument, None),
            Expression::YieldExpression(y) => {
                if let Some(arg) = &y.argument {
                    self.scan_expression(arg, None);
                }
            }
            Expression::ChainExpression(c) => match &c.expression {
                ChainElement::CallExpression(call) => self.scan_call(call, direct_var),
                ChainElement::TSNonNullExpression(e) => {
                    self.scan_expression(&e.expression, None);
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

    fn scan_assignment_target<'a>(&mut self, target: &'a AssignmentTarget<'a>) {
        match target {
            AssignmentTarget::ArrayAssignmentTarget(arr) => {
                for elem in &arr.elements {
                    match elem {
                        ArrayAssignmentTargetElement::Elision(_) => {}
                        ArrayAssignmentTargetElement::AssignmentTargetWithDefault(d) => {
                            self.scan_assignment_target(&d.binding);
                            self.scan_expression(&d.init, None);
                        }
                        _ => {
                            if let Some(t) = elem.as_assignment_target() {
                                self.scan_assignment_target(t);
                            }
                        }
                    }
                }
                if let Some(rest) = &arr.rest {
                    self.scan_assignment_target(&rest.target);
                }
            }
            AssignmentTarget::ObjectAssignmentTarget(obj) => {
                for prop in &obj.properties {
                    match prop {
                        AssignmentTargetProperty::AssignmentTargetPropertyIdentifier(p) => {
                            if let Some(init) = &p.init {
                                self.scan_expression(init, None);
                            }
                        }
                        AssignmentTargetProperty::AssignmentTargetPropertyProperty(p) => {
                            self.scan_property_key(&p.name);
                            match &p.binding {
                                AssignmentTargetMaybeDefault::AssignmentTargetWithDefault(d) => {
                                    self.scan_assignment_target(&d.binding);
                                    self.scan_expression(&d.init, None);
                                }
                                _ => {
                                    if let Some(t) = p.binding.as_assignment_target() {
                                        self.scan_assignment_target(t);
                                    }
                                }
                            }
                        }
                    }
                }
                if let Some(rest) = &obj.rest {
                    self.scan_assignment_target(&rest.target);
                }
            }
            _ => {
                if let Some(simple) = target.as_simple_assignment_target() {
                    self.scan_simple_assignment_target(simple);
                }
            }
        }
    }

    fn scan_simple_assignment_target<'a>(&mut self, target: &'a SimpleAssignmentTarget<'a>) {
        if let Some(m) = target.as_member_expression() {
            self.scan_member(m);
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
