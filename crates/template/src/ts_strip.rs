//! Build/export-time TypeScript-to-JavaScript Span eraser for `.vue` SFCs via `oxc_parser`.
//!
//! Runtime `.ntpkg` loading (`vue_sfc::parse_sfc`) intentionally rejects
//! untranspiled `lang="ts"` so shipping packages always contain clean, auditable JS.
//! Authoring/export tooling (`PackageProject::export` / `SkinRegistry::export`)
//! strips erasable TypeScript syntax cleanly before writing `.ntpkg` archives,
//! preserving comments and exact source line numbers.

use oxc_allocator::Allocator;
use oxc_ast::ast::*;
use oxc_parser::Source;
use oxc_span::{GetSpan, SourceType, Span};

use std::path::Path;

use crate::vue_sfc::sfc::{SfcAttr, find_script_block};
use nanatype_pkg::{FileError, PackageProject};

pub fn export_project(project: &PackageProject, dest: &Path) -> Result<(), FileError> {
    project.export_with(dest, sfc_has_typescript, strip_sfc_typescript)
}

pub trait PackageProjectTsExt {
    fn strip_typescript(&mut self) -> Result<bool, FileError>;
    fn export(&self, dest: &Path) -> Result<(), FileError>;
}

impl PackageProjectTsExt for PackageProject {
    fn strip_typescript(&mut self) -> Result<bool, FileError> {
        self.strip_typescript_with(sfc_has_typescript, strip_sfc_typescript)
    }

    fn export(&self, dest: &Path) -> Result<(), FileError> {
        export_project(self, dest)
    }
}

const NANATYPE_VUE_VALUE_EXPORTS: &[&str] = &[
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

/// Return `true` if `lang` names a TypeScript dialect (`ts`, `tsx`, `typescript`).
pub fn is_typescript_lang(lang: &str) -> bool {
    matches!(
        lang.trim().to_ascii_lowercase().as_str(),
        "ts" | "tsx" | "typescript"
    )
}

/// Return `true` if `sfc_source` contains a `<script ... lang="ts|tsx|typescript">` block.
pub fn sfc_has_typescript(sfc_source: &str) -> bool {
    find_script_block(sfc_source)
        .ok()
        .flatten()
        .is_some_and(|block| script_ts_lang(&block.attrs).is_some())
}

fn script_ts_lang(attrs: &[SfcAttr]) -> Option<&str> {
    attrs
        .iter()
        .find(|a| a.name == "lang")
        .and_then(|a| a.value.as_deref())
        .filter(|v| is_typescript_lang(v))
}

fn format_diagnostics<D: std::fmt::Display>(
    file: &str,
    diagnostics: impl IntoIterator<Item = D>,
) -> FileError {
    let rendered = diagnostics
        .into_iter()
        .map(|d| d.to_string())
        .collect::<Vec<_>>()
        .join("\n");
    FileError::Io(format!(
        "{file}: TypeScript transpilation failed:\n{rendered}"
    ))
}

/// Strip TypeScript syntax from a `<script setup lang="ts">` body into clean JS.
pub fn strip_typescript_script(file: &str, code: &str, is_tsx: bool) -> Result<String, FileError> {
    let allocator = Allocator::default();
    let ts_source_type = if is_tsx {
        SourceType::tsx()
    } else {
        SourceType::ts()
    };

    let parsed = Source::from_str(code, ts_source_type, &allocator).parse();
    if !parsed.diagnostics.is_empty() {
        return Err(format_diagnostics(file, parsed.diagnostics));
    }

    let mut collector = SpanCollector {
        file,
        src: code,
        bytes: code.as_bytes(),
        spans: Vec::new(),
    };
    collector.visit_statements(&parsed.program.body)?;

    let mut out = code.as_bytes().to_vec();
    for span in collector.spans {
        let start = span.start as usize;
        let end = span.end as usize;
        if start < end
            && end <= out.len()
            && code.is_char_boundary(start)
            && code.is_char_boundary(end)
        {
            for b in &mut out[start..end] {
                if !matches!(*b, b'\n' | b'\r') {
                    *b = b' ';
                }
            }
        }
    }

    let stripped = String::from_utf8(out)
        .map_err(|e| FileError::Io(format!("{file}: invalid UTF-8 after type erasure: {e}")))?;

    let js_alloc = Allocator::default();
    let js_source_type = if is_tsx {
        SourceType::jsx()
    } else {
        SourceType::mjs()
    };
    let check = Source::from_str(&stripped, js_source_type, &js_alloc).parse();
    if !check.diagnostics.is_empty() {
        return Err(format_diagnostics(file, check.diagnostics));
    }

    Ok(stripped)
}

fn rebuild_script_open_tag(attrs: &[SfcAttr]) -> String {
    let mut parts = Vec::with_capacity(attrs.len());
    for attr in attrs {
        if attr.name == "lang" {
            continue;
        }
        match &attr.value {
            Some(val) => parts.push(format!("{}=\"{val}\"", attr.name)),
            None => parts.push(attr.name.clone()),
        }
    }
    if parts.is_empty() {
        "<script>".to_owned()
    } else {
        format!("<script {}>", parts.join(" "))
    }
}

/// Strip TypeScript from `<script setup lang="ts">` inside an SFC, producing pure JS `<script setup>`.
///
/// Non-TypeScript SFCs are returned unchanged.
pub fn strip_sfc_typescript(file: &str, sfc_source: &str) -> Result<String, FileError> {
    let block = find_script_block(sfc_source).map_err(|e| FileError::Io(format!("{file}: {e}")))?;
    let Some(block) = block else {
        return Ok(sfc_source.to_owned());
    };
    let Some(lang) = script_ts_lang(&block.attrs) else {
        return Ok(sfc_source.to_owned());
    };

    let is_tsx = lang.trim().eq_ignore_ascii_case("tsx");
    let raw_script = &sfc_source[block.open_end..block.content_end];
    let stripped_js = strip_typescript_script(file, raw_script, is_tsx)?;

    let mut out = String::with_capacity(sfc_source.len());
    out.push_str(&sfc_source[..block.tag_start]);
    out.push_str(&rebuild_script_open_tag(&block.attrs));
    out.push_str(&stripped_js);
    out.push_str(&sfc_source[block.content_end..]);
    Ok(out)
}

struct SpanCollector<'a> {
    file: &'a str,
    src: &'a str,
    bytes: &'a [u8],
    spans: Vec<Span>,
}

impl<'a> SpanCollector<'a> {
    fn err(&self, msg: impl std::fmt::Display) -> FileError {
        FileError::Io(format!("{}: {msg}", self.file))
    }

    fn push(&mut self, span: Span) {
        if span.end > span.start {
            self.spans.push(span);
        }
    }

    fn push_opt(&mut self, span: Option<Span>) {
        if let Some(s) = span {
            self.push(s);
        }
    }

    fn skip_ws_and_comments(&self, mut i: usize, limit: usize) -> usize {
        let limit = limit.min(self.bytes.len());
        while i < limit {
            let b = self.bytes[i];
            if b.is_ascii_whitespace() {
                i += 1;
            } else if b == b'/' && i + 1 < limit && self.bytes[i + 1] == b'/' {
                i += 2;
                while i < limit && self.bytes[i] != b'\n' {
                    i += 1;
                }
            } else if b == b'/' && i + 1 < limit && self.bytes[i + 1] == b'*' {
                i += 2;
                while i + 1 < limit && !(self.bytes[i] == b'*' && self.bytes[i + 1] == b'/') {
                    i += 1;
                }
                i = (i + 2).min(limit);
            } else if !b.is_ascii()
                && let Some(ch) = self.src[i..limit].chars().next()
                && ch.is_whitespace()
            {
                i += ch.len_utf8();
            } else {
                break;
            }
        }
        i
    }

    fn next_token(&self, pos: usize, limit: usize) -> Option<(usize, usize)> {
        let start = self.skip_ws_and_comments(pos, limit);
        let limit = limit.min(self.bytes.len());
        if start >= limit {
            return None;
        }
        let b = self.bytes[start];
        if b.is_ascii_alphabetic() || b == b'_' || b == b'$' {
            let mut end = start + 1;
            while end < limit
                && (self.bytes[end].is_ascii_alphanumeric()
                    || self.bytes[end] == b'_'
                    || self.bytes[end] == b'$')
            {
                end += 1;
            }
            Some((start, end))
        } else {
            Some((start, start + 1))
        }
    }

    fn erase_next_byte(&mut self, start: u32, limit: u32, target: u8) {
        let pos = self.skip_ws_and_comments(start as usize, limit as usize);
        if self.bytes.get(pos) == Some(&target) {
            self.push(Span::new(pos as u32, (pos + 1) as u32));
        }
    }

    fn erase_next_keyword(&mut self, start: u32, limit: u32, kw: &str) -> Option<usize> {
        let (tok_start, tok_end) = self.next_token(start as usize, limit as usize)?;
        if &self.src[tok_start..tok_end] == kw {
            self.push(Span::new(tok_start as u32, tok_end as u32));
            Some(tok_start)
        } else {
            None
        }
    }

    fn erase_ts_modifiers(&mut self, mut pos: usize, limit: usize) {
        while let Some((tok_start, tok_end)) = self.next_token(pos, limit) {
            if matches!(
                &self.src[tok_start..tok_end],
                "public" | "private" | "protected" | "override" | "readonly" | "abstract"
            ) {
                self.push(Span::new(tok_start as u32, tok_end as u32));
            }
            pos = tok_end;
        }
    }

    fn erase_type_specifiers(&mut self, items: &[(Span, bool)], end_limit: u32) {
        let Some(last_kept) = items.iter().rposition(|(_, is_type)| !*is_type) else {
            return;
        };
        for (idx, (span, is_type)) in items.iter().enumerate() {
            if !*is_type || idx > last_kept {
                continue;
            }
            let after = self.skip_ws_and_comments(span.end as usize, end_limit as usize);
            let end = if self.bytes.get(after) == Some(&b',') {
                (after + 1) as u32
            } else {
                span.end
            };
            self.push(Span::new(span.start, end));
        }
        if last_kept + 1 < items.len() {
            let comma =
                self.skip_ws_and_comments(items[last_kept].0.end as usize, end_limit as usize);
            if self.bytes.get(comma) == Some(&b',') {
                self.push(Span::new(comma as u32, items.last().unwrap().0.end));
            }
        }
    }

    fn erase_export_specifiers(
        &mut self,
        export_kind: ImportOrExportKind,
        specs: &[ExportSpecifier<'_>],
        stmt_span: Span,
        end_limit: u32,
    ) {
        if export_kind == ImportOrExportKind::Type
            || (!specs.is_empty()
                && specs
                    .iter()
                    .all(|s| s.export_kind == ImportOrExportKind::Type))
        {
            self.push(stmt_span);
        } else {
            let items: Vec<(Span, bool)> = specs
                .iter()
                .map(|s| (s.span, s.export_kind == ImportOrExportKind::Type))
                .collect();
            self.erase_type_specifiers(&items, end_limit);
        }
    }

    fn erase_suffix_kw(
        &mut self,
        expr: &Expression<'_>,
        full: Span,
        kw: &str,
    ) -> Result<(), FileError> {
        self.visit_expr(expr)?;
        if let Some(kw_start) = self.erase_next_keyword(expr.span().end, full.end, kw) {
            self.push(Span::new(kw_start as u32, full.end));
        }
        Ok(())
    }

    fn erase_non_null(&mut self, expr: &Expression<'_>, full: Span) -> Result<(), FileError> {
        self.visit_expr(expr)?;
        self.erase_next_byte(expr.span().end, full.end, b'!');
        Ok(())
    }

    fn erase_type_assertion(&mut self, e: &TSTypeAssertion<'_>) -> Result<(), FileError> {
        let after = self.skip_ws_and_comments(
            e.type_annotation.span().end as usize,
            e.expression.span().start as usize,
        );
        let end = if self.bytes.get(after) == Some(&b'>') {
            (after + 1) as u32
        } else {
            e.type_annotation.span().end
        };
        self.push(Span::new(e.span.start, end));
        self.visit_expr(&e.expression)
    }

    fn validate_nanatype_vue_import(&self, decl: &ImportDeclaration<'_>) -> Result<(), FileError> {
        if decl.import_kind == ImportOrExportKind::Type {
            return Ok(());
        }
        let Some(specs) = &decl.specifiers else {
            return Err(self
                .err("side-effect `import '@nanatype/vue'` is not supported; use named imports"));
        };
        for spec in specs {
            match spec {
                ImportDeclarationSpecifier::ImportSpecifier(s) => {
                    if s.import_kind == ImportOrExportKind::Type {
                        continue;
                    }
                    let imported = module_export_name(&s.imported).unwrap_or("");
                    let local = s.local.name.as_str();
                    if imported != local {
                        return Err(self.err(format!(
                            "aliased `@nanatype/vue` import `{imported} as {local}` is not supported"
                        )));
                    }
                    if !NANATYPE_VUE_VALUE_EXPORTS.contains(&imported) {
                        return Err(
                            self.err(format!("unknown `@nanatype/vue` import `{imported}`"))
                        );
                    }
                }
                ImportDeclarationSpecifier::ImportDefaultSpecifier(_)
                | ImportDeclarationSpecifier::ImportNamespaceSpecifier(_) => {
                    return Err(self.err(
                        "default and namespace imports from `@nanatype/vue` are not supported; use named imports",
                    ));
                }
            }
        }
        Ok(())
    }

    fn is_erasable_decl(decl: &Declaration<'_>) -> bool {
        match decl {
            Declaration::TSTypeAliasDeclaration(_) | Declaration::TSInterfaceDeclaration(_) => true,
            Declaration::VariableDeclaration(v) => v.declare,
            Declaration::FunctionDeclaration(f) => f.declare || f.body.is_none(),
            Declaration::ClassDeclaration(c) => c.declare,
            Declaration::TSExternalModuleDeclaration(m) => m.declare,
            Declaration::TSNamespaceDeclaration(n) => n.declare,
            Declaration::TSGlobalDeclaration(g) => g.declare,
            Declaration::TSEnumDeclaration(_) | Declaration::TSImportEqualsDeclaration(_) => false,
        }
    }

    fn visit_statements(&mut self, stmts: &[Statement<'_>]) -> Result<(), FileError> {
        for stmt in stmts {
            self.visit_statement(stmt)?;
        }
        Ok(())
    }

    fn visit_statement(&mut self, stmt: &Statement<'_>) -> Result<(), FileError> {
        if let Some(decl) = stmt.as_declaration() {
            return self.visit_decl(decl);
        }
        match stmt {
            Statement::BlockStatement(b) => self.visit_statements(&b.body)?,
            Statement::ExpressionStatement(e) => self.visit_expr(&e.expression)?,
            Statement::ReturnStatement(r) => {
                if let Some(arg) = &r.argument {
                    self.visit_expr(arg)?;
                }
            }
            Statement::ThrowStatement(t) => self.visit_expr(&t.argument)?,
            Statement::IfStatement(i) => {
                self.visit_expr(&i.test)?;
                self.visit_statement(&i.consequent)?;
                if let Some(alt) = &i.alternate {
                    self.visit_statement(alt)?;
                }
            }
            Statement::WhileStatement(w) => {
                self.visit_expr(&w.test)?;
                self.visit_statement(&w.body)?;
            }
            Statement::DoWhileStatement(d) => {
                self.visit_statement(&d.body)?;
                self.visit_expr(&d.test)?;
            }
            Statement::ForStatement(f) => {
                if let Some(init) = &f.init {
                    match init {
                        ForStatementInit::VariableDeclaration(v) => self.visit_var_decl(v)?,
                        _ => {
                            if let Some(e) = init.as_expression() {
                                self.visit_expr(e)?;
                            }
                        }
                    }
                }
                if let Some(test) = &f.test {
                    self.visit_expr(test)?;
                }
                if let Some(update) = &f.update {
                    self.visit_expr(update)?;
                }
                self.visit_statement(&f.body)?;
            }
            Statement::ForInStatement(f) => {
                self.visit_for_left(&f.left)?;
                self.visit_expr(&f.right)?;
                self.visit_statement(&f.body)?;
            }
            Statement::ForOfStatement(f) => {
                self.visit_for_left(&f.left)?;
                self.visit_expr(&f.right)?;
                self.visit_statement(&f.body)?;
            }
            Statement::SwitchStatement(s) => {
                self.visit_expr(&s.discriminant)?;
                for case in &s.cases {
                    if let Some(test) = &case.test {
                        self.visit_expr(test)?;
                    }
                    self.visit_statements(&case.consequent)?;
                }
            }
            Statement::TryStatement(t) => {
                self.visit_statements(&t.block.body)?;
                if let Some(handler) = &t.handler {
                    if let Some(param) = &handler.param {
                        self.visit_binding_pattern(&param.pattern)?;
                        self.push_opt(param.type_annotation.as_ref().map(|ta| ta.span));
                    }
                    self.visit_statements(&handler.body.body)?;
                }
                if let Some(fin) = &t.finalizer {
                    self.visit_statements(&fin.body)?;
                }
            }
            Statement::LabeledStatement(l) => self.visit_statement(&l.body)?,
            Statement::WithStatement(w) => {
                self.visit_expr(&w.object)?;
                self.visit_statement(&w.body)?;
            }
            Statement::ImportDeclaration(decl) => {
                if decl.source.value == "@nanatype/vue" {
                    self.validate_nanatype_vue_import(decl)?;
                    self.push(decl.span);
                } else if decl.import_kind == ImportOrExportKind::Type {
                    self.push(decl.span);
                } else if let Some(specs) = &decl.specifiers
                    && !specs.is_empty()
                {
                    let items: Vec<(Span, bool)> = specs
                        .iter()
                        .map(|s| {
                            (
                                s.span(),
                                matches!(
                                    s,
                                    ImportDeclarationSpecifier::ImportSpecifier(sp)
                                        if sp.import_kind == ImportOrExportKind::Type
                                ),
                            )
                        })
                        .collect();
                    if items.iter().all(|(_, is_type)| *is_type) {
                        self.push(decl.span);
                    } else {
                        self.erase_type_specifiers(&items, decl.source.span.start);
                    }
                }
            }
            Statement::ExportNamedDeclaration(e) => {
                self.erase_export_specifiers(e.export_kind, &e.specifiers, e.span, e.span.end);
            }
            Statement::ExportFromDeclaration(e) => {
                self.erase_export_specifiers(
                    e.export_kind,
                    &e.specifiers,
                    e.span,
                    e.source.span.start,
                );
            }
            Statement::ExportAllDeclaration(e) if e.export_kind == ImportOrExportKind::Type => {
                self.push(e.span);
            }
            Statement::ExportDeclaration(e) => {
                if Self::is_erasable_decl(&e.declaration) {
                    self.push(e.span);
                } else {
                    self.visit_decl(&e.declaration)?;
                }
            }
            Statement::ExportDefaultDeclaration(e) => match &e.declaration {
                ExportDefaultDeclarationKind::TSInterfaceDeclaration(_) => self.push(e.span),
                ExportDefaultDeclarationKind::FunctionDeclaration(f) => {
                    if f.declare || f.body.is_none() {
                        self.push(e.span);
                    } else {
                        self.visit_function(f, false)?;
                    }
                }
                ExportDefaultDeclarationKind::ClassDeclaration(c) => {
                    if c.declare {
                        self.push(e.span);
                    } else {
                        self.visit_class(c)?;
                    }
                }
                _ => {
                    if let Some(expr) = e.declaration.as_expression() {
                        self.visit_expr(expr)?;
                    }
                }
            },
            Statement::TSExportAssignment(_) => {
                return Err(
                    self.err("`export =` is non-erasable TypeScript syntax and is not supported")
                );
            }
            Statement::TSNamespaceExportDeclaration(d) => self.push(d.span),
            _ => {}
        }
        Ok(())
    }

    fn visit_decl(&mut self, decl: &Declaration<'_>) -> Result<(), FileError> {
        match decl {
            Declaration::VariableDeclaration(v) => self.visit_var_decl(v),
            Declaration::FunctionDeclaration(f) => self.visit_function(f, false),
            Declaration::ClassDeclaration(c) => self.visit_class(c),
            Declaration::TSTypeAliasDeclaration(d) => {
                self.push(d.span);
                Ok(())
            }
            Declaration::TSInterfaceDeclaration(d) => {
                self.push(d.span);
                Ok(())
            }
            Declaration::TSEnumDeclaration(_) => {
                Err(self.err("TypeScript `enum` has runtime behavior and cannot be type-erased"))
            }
            Declaration::TSImportEqualsDeclaration(_) => {
                Err(self
                    .err("TypeScript `import =` is non-erasable syntax and cannot be type-erased"))
            }
            Declaration::TSNamespaceDeclaration(d) => {
                if d.declare {
                    self.push(d.span);
                    Ok(())
                } else {
                    Err(self.err(
                        "TypeScript `namespace`/`module` has runtime behavior and cannot be type-erased",
                    ))
                }
            }
            Declaration::TSExternalModuleDeclaration(d) => {
                if d.declare {
                    self.push(d.span);
                    Ok(())
                } else {
                    Err(self.err(
                        "TypeScript `module` declaration has runtime behavior and cannot be type-erased",
                    ))
                }
            }
            Declaration::TSGlobalDeclaration(d) => {
                if d.declare {
                    self.push(d.span);
                    Ok(())
                } else {
                    Err(self.err(
                        "TypeScript `global` declaration without `declare` cannot be type-erased",
                    ))
                }
            }
        }
    }

    fn visit_for_left(&mut self, left: &ForStatementLeft<'_>) -> Result<(), FileError> {
        match left {
            ForStatementLeft::VariableDeclaration(v) => self.visit_var_decl(v),
            _ => {
                if let Some(target) = left.as_assignment_target() {
                    self.visit_assignment_target(target)?;
                }
                Ok(())
            }
        }
    }

    fn visit_var_decl(&mut self, v: &VariableDeclaration<'_>) -> Result<(), FileError> {
        if v.declare {
            self.push(v.span);
            return Ok(());
        }
        for decl in &v.declarations {
            self.visit_binding_pattern(&decl.id)?;
            if decl.definite {
                let limit = decl
                    .type_annotation
                    .as_ref()
                    .map_or(decl.span.end, |ta| ta.span.start);
                self.erase_next_byte(decl.id.span().end, limit, b'!');
            }
            self.push_opt(decl.type_annotation.as_ref().map(|ta| ta.span));
            if let Some(init) = &decl.init {
                self.visit_expr(init)?;
            }
        }
        Ok(())
    }

    fn visit_binding_pattern(&mut self, pat: &BindingPattern<'_>) -> Result<(), FileError> {
        match pat {
            BindingPattern::BindingIdentifier(_) => {}
            BindingPattern::ObjectPattern(obj) => {
                for prop in &obj.properties {
                    self.visit_property_key(&prop.key)?;
                    self.visit_binding_pattern(&prop.value)?;
                }
                if let Some(rest) = &obj.rest {
                    self.visit_binding_pattern(&rest.argument)?;
                }
            }
            BindingPattern::ArrayPattern(arr) => {
                for elem in &arr.elements {
                    if !matches!(elem, ArrayPatternElement::Elision(_))
                        && let Some(bp) = elem.as_binding_pattern()
                    {
                        self.visit_binding_pattern(bp)?;
                    }
                }
                if let Some(rest) = &arr.rest {
                    self.visit_binding_pattern(&rest.argument)?;
                }
            }
            BindingPattern::AssignmentPattern(ap) => {
                self.visit_binding_pattern(&ap.left)?;
                self.visit_expr(&ap.right)?;
            }
        }
        Ok(())
    }

    fn visit_function(&mut self, f: &Function<'_>, is_ctor: bool) -> Result<(), FileError> {
        if f.declare || f.body.is_none() {
            self.push(f.span);
            return Ok(());
        }
        self.push_opt(f.type_parameters.as_ref().map(|tp| tp.span));
        if let Some(this_p) = &f.this_param {
            let after =
                self.skip_ws_and_comments(this_p.span.end as usize, f.params.span.end as usize);
            let end = if self.bytes.get(after) == Some(&b',') {
                (after + 1) as u32
            } else {
                this_p.span.end
            };
            self.push(Span::new(this_p.span.start, end));
        }
        self.visit_formal_parameters(&f.params, is_ctor)?;
        self.push_opt(f.return_type.as_ref().map(|rt| rt.span));
        if let Some(body) = &f.body {
            self.visit_statements(&body.statements)?;
        }
        Ok(())
    }

    fn visit_formal_parameters(
        &mut self,
        params: &FormalParameters<'_>,
        is_ctor: bool,
    ) -> Result<(), FileError> {
        for p in &params.items {
            if p.accessibility.is_some() || p.readonly || p.r#override {
                let kind = if is_ctor {
                    "constructor parameter properties"
                } else {
                    "parameter property modifiers"
                };
                return Err(self.err(format!(
                    "TypeScript {kind} (`public`/`private`/`protected`/`readonly`/`override`) have runtime behavior and cannot be type-erased"
                )));
            }
            self.visit_binding_pattern(&p.pattern)?;
            if p.optional {
                let limit = p
                    .type_annotation
                    .as_ref()
                    .map(|ta| ta.span.start)
                    .or_else(|| p.initializer.as_ref().map(|i| i.span().start))
                    .unwrap_or(p.span.end);
                self.erase_next_byte(p.pattern.span().end, limit, b'?');
            }
            self.push_opt(p.type_annotation.as_ref().map(|ta| ta.span));
            if let Some(init) = &p.initializer {
                self.visit_expr(init)?;
            }
        }
        if let Some(rest) = &params.rest {
            self.visit_binding_pattern(&rest.rest.argument)?;
            self.push_opt(rest.type_annotation.as_ref().map(|ta| ta.span));
        }
        Ok(())
    }

    fn visit_class(&mut self, c: &Class<'_>) -> Result<(), FileError> {
        if c.declare {
            self.push(c.span);
            return Ok(());
        }
        let after_decorators = c.decorators.last().map_or(c.span.start, |d| d.span.end);
        if c.r#abstract {
            self.erase_next_keyword(after_decorators, c.body.span.start, "abstract");
        }
        self.push_opt(c.type_parameters.as_ref().map(|tp| tp.span));
        if let Some(h) = &c.heritage {
            self.visit_expr(&h.expression)?;
            self.push_opt(h.type_arguments.as_ref().map(|ta| ta.span));
        }
        if let (Some(first), Some(last)) = (c.implements.first(), c.implements.last()) {
            let bound = c
                .heritage
                .as_ref()
                .map(|h| {
                    h.type_arguments
                        .as_ref()
                        .map_or(h.expression.span().end, |ta| ta.span.end)
                })
                .or_else(|| c.type_parameters.as_ref().map(|tp| tp.span.end))
                .or_else(|| c.id.as_ref().map(|id| id.span.end))
                .unwrap_or(after_decorators);
            if let Some(kw) = self.erase_next_keyword(bound, first.span.start, "implements") {
                self.push(Span::new(kw as u32, last.span.end));
            }
        }
        for el in &c.body.body {
            match el {
                ClassElement::StaticBlock(sb) => self.visit_statements(&sb.body)?,
                ClassElement::TSIndexSignature(sig) => self.push(sig.span),
                ClassElement::MethodDefinition(m) => {
                    if m.r#type == MethodDefinitionType::TSAbstractMethodDefinition
                        || m.value.body.is_none()
                    {
                        self.push(m.span);
                    } else {
                        let start = m.decorators.last().map_or(m.span.start, |d| d.span.end);
                        self.erase_ts_modifiers(start as usize, m.key.span().start as usize);
                        self.visit_property_key(&m.key)?;
                        if m.optional {
                            let limit = m
                                .value
                                .type_parameters
                                .as_ref()
                                .map_or(m.value.params.span.start, |tp| tp.span.start);
                            self.erase_next_byte(m.key.span().end, limit, b'?');
                        }
                        self.visit_function(&m.value, m.kind == MethodDefinitionKind::Constructor)?;
                    }
                }
                ClassElement::PropertyDefinition(p) => {
                    if p.declare || p.r#type == PropertyDefinitionType::TSAbstractPropertyDefinition
                    {
                        self.push(p.span);
                    } else {
                        let start = p.decorators.last().map_or(p.span.start, |d| d.span.end);
                        self.erase_ts_modifiers(start as usize, p.key.span().start as usize);
                        self.visit_property_key(&p.key)?;
                        let limit = p
                            .type_annotation
                            .as_ref()
                            .map(|ta| ta.span.start)
                            .or_else(|| p.value.as_ref().map(|v| v.span().start))
                            .unwrap_or(p.span.end);
                        if p.optional {
                            self.erase_next_byte(p.key.span().end, limit, b'?');
                        } else if p.definite {
                            self.erase_next_byte(p.key.span().end, limit, b'!');
                        }
                        self.push_opt(p.type_annotation.as_ref().map(|ta| ta.span));
                        if let Some(val) = &p.value {
                            self.visit_expr(val)?;
                        }
                    }
                }
                ClassElement::AccessorProperty(a) => {
                    if a.r#type == AccessorPropertyType::TSAbstractAccessorProperty {
                        self.push(a.span);
                    } else {
                        let start = a.decorators.last().map_or(a.span.start, |d| d.span.end);
                        self.erase_ts_modifiers(start as usize, a.key.span().start as usize);
                        self.visit_property_key(&a.key)?;
                        if a.definite {
                            let limit = a
                                .type_annotation
                                .as_ref()
                                .map(|ta| ta.span.start)
                                .or_else(|| a.value.as_ref().map(|v| v.span().start))
                                .unwrap_or(a.span.end);
                            self.erase_next_byte(a.key.span().end, limit, b'!');
                        }
                        self.push_opt(a.type_annotation.as_ref().map(|ta| ta.span));
                        if let Some(val) = &a.value {
                            self.visit_expr(val)?;
                        }
                    }
                }
            }
        }
        Ok(())
    }

    fn visit_property_key(&mut self, key: &PropertyKey<'_>) -> Result<(), FileError> {
        if let Some(expr) = key.as_expression() {
            self.visit_expr(expr)?;
        }
        Ok(())
    }

    fn visit_expr(&mut self, expr: &Expression<'_>) -> Result<(), FileError> {
        match expr {
            Expression::TSAsExpression(e) => {
                self.erase_suffix_kw(&e.expression, e.span, "as")?;
            }
            Expression::TSSatisfiesExpression(e) => {
                self.erase_suffix_kw(&e.expression, e.span, "satisfies")?;
            }
            Expression::TSNonNullExpression(e) => self.erase_non_null(&e.expression, e.span)?,
            Expression::TSTypeAssertion(e) => self.erase_type_assertion(e)?,
            Expression::TSInstantiationExpression(e) => {
                self.visit_expr(&e.expression)?;
                self.push(e.type_arguments.span);
            }
            Expression::ParenthesizedExpression(p) => self.visit_expr(&p.expression)?,
            Expression::CallExpression(c) => {
                self.visit_expr(&c.callee)?;
                self.push_opt(c.type_arguments.as_ref().map(|ta| ta.span));
                for arg in &c.arguments {
                    self.visit_argument(arg)?;
                }
            }
            Expression::NewExpression(n) => {
                self.visit_expr(&n.callee)?;
                self.push_opt(n.type_arguments.as_ref().map(|ta| ta.span));
                for arg in &n.arguments {
                    self.visit_argument(arg)?;
                }
            }
            Expression::TaggedTemplateExpression(t) => {
                self.visit_expr(&t.tag)?;
                self.push_opt(t.type_arguments.as_ref().map(|ta| ta.span));
                for e in &t.quasi.expressions {
                    self.visit_expr(e)?;
                }
            }
            Expression::FunctionExpression(f) => self.visit_function(f, false)?,
            Expression::ArrowFunctionExpression(a) => {
                self.push_opt(a.type_parameters.as_ref().map(|tp| tp.span));
                self.visit_formal_parameters(&a.params, false)?;
                self.push_opt(a.return_type.as_ref().map(|rt| rt.span));
                match &a.body {
                    ArrowFunctionBody::FunctionBody(body) => {
                        self.visit_statements(&body.statements)?;
                    }
                    _ => {
                        if let Some(e) = a.body.as_expression() {
                            self.visit_expr(e)?;
                        }
                    }
                }
            }
            Expression::ClassExpression(c) => self.visit_class(c)?,
            Expression::ArrayExpression(arr) => {
                for elem in &arr.elements {
                    match elem {
                        ArrayExpressionElement::SpreadElement(s) => self.visit_expr(&s.argument)?,
                        ArrayExpressionElement::Elision(_) => {}
                        _ => self.visit_expr(elem.to_expression())?,
                    }
                }
            }
            Expression::ObjectExpression(obj) => {
                for pk in &obj.properties {
                    match pk {
                        ObjectPropertyKind::ObjectProperty(prop) => {
                            self.visit_property_key(&prop.key)?;
                            self.visit_expr(&prop.value)?;
                        }
                        ObjectPropertyKind::MethodProperty(m) => {
                            self.visit_property_key(&m.key)?;
                            self.visit_function(&m.value, false)?;
                        }
                        ObjectPropertyKind::SpreadProperty(s) => self.visit_expr(&s.argument)?,
                    }
                }
            }
            Expression::TemplateLiteral(tpl) => {
                for e in &tpl.expressions {
                    self.visit_expr(e)?;
                }
            }
            Expression::SequenceExpression(seq) => {
                for e in &seq.expressions {
                    self.visit_expr(e)?;
                }
            }
            Expression::ConditionalExpression(c) => {
                self.visit_expr(&c.test)?;
                self.visit_expr(&c.consequent)?;
                self.visit_expr(&c.alternate)?;
            }
            Expression::BinaryExpression(b) => {
                self.visit_expr(&b.left)?;
                self.visit_expr(&b.right)?;
            }
            Expression::PrivateInExpression(p) => self.visit_expr(&p.right)?,
            Expression::LogicalExpression(l) => {
                self.visit_expr(&l.left)?;
                self.visit_expr(&l.right)?;
            }
            Expression::AssignmentExpression(a) => {
                self.visit_assignment_target(&a.left)?;
                self.visit_expr(&a.right)?;
            }
            Expression::UnaryExpression(u) => self.visit_expr(&u.argument)?,
            Expression::UpdateExpression(u) => self.visit_simple_assignment_target(&u.argument)?,
            Expression::AwaitExpression(a) => self.visit_expr(&a.argument)?,
            Expression::YieldExpression(y) => {
                if let Some(arg) = &y.argument {
                    self.visit_expr(arg)?;
                }
            }
            Expression::ImportExpression(imp) => {
                self.visit_expr(&imp.source)?;
                if let Some(opts) = &imp.options {
                    self.visit_expr(opts)?;
                }
            }
            Expression::ChainExpression(c) => match &c.expression {
                ChainElement::CallExpression(call) => {
                    self.visit_expr(&call.callee)?;
                    self.push_opt(call.type_arguments.as_ref().map(|ta| ta.span));
                    for arg in &call.arguments {
                        self.visit_argument(arg)?;
                    }
                }
                ChainElement::TSNonNullExpression(e) => {
                    self.erase_non_null(&e.expression, e.span)?
                }
                _ => {
                    if let Some(m) = c.expression.as_member_expression() {
                        self.visit_member(m)?;
                    }
                }
            },
            Expression::ComputedMemberExpression(m) => {
                self.visit_expr(&m.object)?;
                self.visit_expr(&m.expression)?;
            }
            Expression::StaticMemberExpression(m) => self.visit_expr(&m.object)?,
            Expression::PrivateFieldExpression(m) => self.visit_expr(&m.object)?,
            Expression::JSXElement(el) => self.visit_jsx_element(el)?,
            Expression::JSXFragment(frag) => {
                for child in &frag.children {
                    self.visit_jsx_child(child)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn visit_argument(&mut self, arg: &Argument<'_>) -> Result<(), FileError> {
        match arg {
            Argument::SpreadElement(s) => self.visit_expr(&s.argument),
            _ => self.visit_expr(arg.to_expression()),
        }
    }

    fn visit_member(&mut self, m: &MemberExpression<'_>) -> Result<(), FileError> {
        match m {
            MemberExpression::ComputedMemberExpression(c) => {
                self.visit_expr(&c.object)?;
                self.visit_expr(&c.expression)
            }
            MemberExpression::StaticMemberExpression(s) => self.visit_expr(&s.object),
            MemberExpression::PrivateFieldExpression(p) => self.visit_expr(&p.object),
        }
    }

    fn visit_assignment_target(&mut self, target: &AssignmentTarget<'_>) -> Result<(), FileError> {
        match target {
            AssignmentTarget::ArrayAssignmentTarget(arr) => {
                for elem in &arr.elements {
                    match elem {
                        ArrayAssignmentTargetElement::Elision(_) => {}
                        ArrayAssignmentTargetElement::AssignmentTargetWithDefault(d) => {
                            self.visit_assignment_target(&d.binding)?;
                            self.visit_expr(&d.init)?;
                        }
                        _ => {
                            if let Some(t) = elem.as_assignment_target() {
                                self.visit_assignment_target(t)?;
                            }
                        }
                    }
                }
                if let Some(rest) = &arr.rest {
                    self.visit_assignment_target(&rest.target)?;
                }
            }
            AssignmentTarget::ObjectAssignmentTarget(obj) => {
                for prop in &obj.properties {
                    match prop {
                        AssignmentTargetProperty::AssignmentTargetPropertyIdentifier(p) => {
                            if let Some(init) = &p.init {
                                self.visit_expr(init)?;
                            }
                        }
                        AssignmentTargetProperty::AssignmentTargetPropertyProperty(p) => {
                            self.visit_property_key(&p.name)?;
                            match &p.binding {
                                AssignmentTargetMaybeDefault::AssignmentTargetWithDefault(d) => {
                                    self.visit_assignment_target(&d.binding)?;
                                    self.visit_expr(&d.init)?;
                                }
                                _ => {
                                    if let Some(t) = p.binding.as_assignment_target() {
                                        self.visit_assignment_target(t)?;
                                    }
                                }
                            }
                        }
                    }
                }
                if let Some(rest) = &obj.rest {
                    self.visit_assignment_target(&rest.target)?;
                }
            }
            _ => {
                if let Some(simple) = target.as_simple_assignment_target() {
                    self.visit_simple_assignment_target(simple)?;
                }
            }
        }
        Ok(())
    }

    fn visit_simple_assignment_target(
        &mut self,
        target: &SimpleAssignmentTarget<'_>,
    ) -> Result<(), FileError> {
        match target {
            SimpleAssignmentTarget::TSAsExpression(e) => {
                self.erase_suffix_kw(&e.expression, e.span, "as")
            }
            SimpleAssignmentTarget::TSSatisfiesExpression(e) => {
                self.erase_suffix_kw(&e.expression, e.span, "satisfies")
            }
            SimpleAssignmentTarget::TSNonNullExpression(e) => {
                self.erase_non_null(&e.expression, e.span)
            }
            SimpleAssignmentTarget::TSTypeAssertion(e) => self.erase_type_assertion(e),
            _ => {
                if let Some(m) = target.as_member_expression() {
                    self.visit_member(m)
                } else {
                    Ok(())
                }
            }
        }
    }

    fn visit_jsx_element(&mut self, el: &JSXElement<'_>) -> Result<(), FileError> {
        self.push_opt(el.opening_element.type_arguments.as_ref().map(|ta| ta.span));
        for attr in &el.opening_element.attributes {
            match attr {
                JSXAttributeItem::Attribute(a) => {
                    if let Some(val) = &a.value {
                        match val {
                            JSXAttributeValue::ExpressionContainer(c) => {
                                if let Some(expr) = c.expression.as_expression() {
                                    self.visit_expr(expr)?;
                                }
                            }
                            JSXAttributeValue::Element(inner) => self.visit_jsx_element(inner)?,
                            JSXAttributeValue::Fragment(frag) => {
                                for child in &frag.children {
                                    self.visit_jsx_child(child)?;
                                }
                            }
                            JSXAttributeValue::StringLiteral(_) => {}
                        }
                    }
                }
                JSXAttributeItem::SpreadAttribute(s) => self.visit_expr(&s.argument)?,
            }
        }
        for child in &el.children {
            self.visit_jsx_child(child)?;
        }
        Ok(())
    }

    fn visit_jsx_child(&mut self, child: &JSXChild<'_>) -> Result<(), FileError> {
        match child {
            JSXChild::Element(el) => self.visit_jsx_element(el),
            JSXChild::Fragment(frag) => {
                for c in &frag.children {
                    self.visit_jsx_child(c)?;
                }
                Ok(())
            }
            JSXChild::ExpressionContainer(c) => {
                if let Some(expr) = c.expression.as_expression() {
                    self.visit_expr(expr)?;
                }
                Ok(())
            }
            JSXChild::Spread(s) => self.visit_expr(&s.expression),
            JSXChild::Text(_) => Ok(()),
        }
    }
}

fn module_export_name<'a>(n: &'a ModuleExportName<'a>) -> Option<&'a str> {
    match n {
        ModuleExportName::IdentifierName(id) => Some(id.name.as_str()),
        ModuleExportName::IdentifierReference(id) => Some(id.name.as_str()),
        ModuleExportName::StringLiteral(s) => s.value.as_str(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::load_templates_bundle;
    use crate::vue_sfc::{ScriptArtifact, ScriptPolicy, compile_sfc, compile_sfc_with_policy};
    use nanatype_pkg::{PACKAGE_MANIFEST, PackageProject, SkinFiles, ZipFiles};
    use std::collections::BTreeMap;

    #[test]
    fn strips_declarative_typescript_sfc_to_zero_error_pure_js() {
        let ts_sfc = r#"<script setup lang="ts">
import { defineMeta, defineParams } from '@nanatype/vue';
import type { NanaMeta } from '@nanatype/vue';

interface UnusedMetaAlias {
  title: string;
}

defineMeta({
  name: "TS Card" as const,
  default_size: [400, 120] as [number, number],
} satisfies NanaMeta);

defineParams({
  show_title: { type: "bool", default: true, name: "Title" },
});
</script>

<template>
  <NanaFrame>
    <Text v-if="param.show_title">{{ media.title }}</Text>
  </NanaFrame>
</template>
"#;
        assert!(sfc_has_typescript(ts_sfc));
        // Runtime compiler must still reject untranspiled TS
        assert!(compile_sfc("card.vue", ts_sfc).is_err());

        let js_sfc = strip_sfc_typescript("card.vue", ts_sfc).unwrap();
        assert!(!sfc_has_typescript(&js_sfc));
        assert!(!js_sfc.contains("lang=\"ts\""));
        assert!(!js_sfc.contains("interface UnusedMetaAlias"));
        assert!(!js_sfc.contains("import "));
        assert!(js_sfc.contains("<script setup>"));
        assert_eq!(
            ts_sfc.lines().count(),
            js_sfc.lines().count(),
            "line count must stay exact"
        );

        let compiled = compile_sfc("card.vue", &js_sfc).expect("stripped declarative SFC compiles");
        assert_eq!(compiled.script, ScriptArtifact::None);
        assert_eq!(compiled.spec.default_size, [400.0, 120.0]);
        assert!(compiled.spec.params.contains_key("show_title"));
    }

    #[test]
    fn strips_runtime_typescript_sfc_and_compiles_with_allow_runtime() {
        let ts_sfc = r#"<script setup lang="ts">
import { defineMeta, reactive, onEvent, defineCommand, drawCanvas } from '@nanatype/vue';

interface CounterState {
  count: number;
  label: string;
}

defineMeta({
  name: { "en-US": "TS Counter" },
  default_size: [280, 140],
});

const state = reactive<CounterState>({
  count: 0,
  label: "Ready",
});

const formatLabel = (n: number): string => `Lines: ${n}`;

onEvent("line_start", (_event) => {
  state.count += 1;
  state.label = formatLabel(state.count);
});

defineCommand("reset", () => {
  state.count = 0;
  state.label = formatLabel(0);
});

drawCanvas("meter", (ctx) => {
  ctx.rect(0, 0, Math.min(state.count, 20) * 12, 24, [60, 150, 210, 255], 8);
});
</script>

<template>
  <NanaPanel @click="reset">
    <NanaStat label="Count" :value="state.count" />
    <Text>{{ state.label }}</Text>
    <NanaCanvas id="meter" width="240" height="24" />
  </NanaPanel>
</template>
"#;
        let js_sfc = strip_sfc_typescript("counter.vue", ts_sfc).unwrap();
        assert!(!js_sfc.contains(": number"));
        assert!(!js_sfc.contains(": string"));
        assert!(!js_sfc.contains("<CounterState>"));
        assert!(!js_sfc.contains("interface CounterState"));

        let compiled = compile_sfc_with_policy("counter.vue", &js_sfc, ScriptPolicy::AllowRuntime)
            .expect("stripped runtime SFC compiles");
        let ScriptArtifact::Module {
            source,
            used_apis,
            declared_state_keys,
            declared_commands,
        } = &compiled.script
        else {
            panic!("expected ScriptArtifact::Module");
        };
        assert!(!source.contains("defineMeta"));
        assert!(source.contains("const formatLabel = (n"));
        assert!(source.contains("=> `Lines: ${n}`"));
        assert_eq!(used_apis.len(), 4);
        assert!(declared_state_keys.contains(&"count".to_owned()));
        assert!(declared_state_keys.contains(&"label".to_owned()));
        assert_eq!(declared_commands, &vec!["reset".to_owned()]);
    }

    #[test]
    fn preserves_comments_and_exact_line_numbers_across_erasable_constructs() {
        let ts = concat!(
            "// header comment\n",
            "import { reactive, type NanaMeta } from '@nanatype/vue';\n",
            "type Pair<T> = [T, T];\n",
            "interface Boxed {\n",
            "  value: number;\n",
            "}\n",
            "declare const hostVersion: string;\n",
            "declare function hostPing(id: number): void;\n",
            "export type { Boxed };\n",
            "const state = reactive<Boxed>({ value: 1 });\n",
            "// keep inline comment\n",
            "const v = (state.value! as number) satisfies number;\n",
            "function fmt<T>(x: T, opt?: string): T {\n",
            "  /* body comment */\n",
            "  return x;\n",
            "}\n",
        );
        let js = strip_typescript_script("preserve.ts", ts, false).unwrap();
        assert_eq!(
            ts.split('\n').count(),
            js.split('\n').count(),
            "line count must match exactly"
        );
        let lines: Vec<&str> = js.lines().collect();
        assert_eq!(lines[0], "// header comment");
        assert!(lines[1].trim().is_empty());
        assert!(lines[2].trim().is_empty());
        assert!(lines[3].trim().is_empty());
        assert!(lines[4].trim().is_empty());
        assert!(lines[5].trim().is_empty());
        assert!(lines[6].trim().is_empty());
        assert!(lines[7].trim().is_empty());
        assert!(lines[8].trim().is_empty());
        assert!(lines[9].contains("const state = reactive"));
        assert!(!lines[9].contains("<Boxed>"));
        assert_eq!(lines[10], "// keep inline comment");
        assert!(lines[11].contains("const v = (state.value"));
        assert!(!lines[11].contains("satisfies"));
        assert!(!lines[11].contains(" as "));
        assert!(!lines[11].contains('!'));
        assert!(lines[12].contains("function fmt"));
        assert!(!lines[12].contains("<T>"));
        assert!(!lines[12].contains("?:"));
        assert_eq!(lines[13].trim(), "/* body comment */");
    }

    #[test]
    fn rejects_non_erasable_runtime_typescript_and_bad_nanatype_vue_imports() {
        for (case, src) in [
            ("enum", "enum Color { Red, Blue }"),
            ("const enum", "const enum Mode { Fast = 1 }"),
            ("namespace", "namespace Util { export const x = 1; }"),
            ("module", "module Legacy { export const x = 1; }"),
            (
                "ctor param prop",
                "class C { constructor(public x: number) {} }",
            ),
            (
                "ctor readonly param",
                "class C { constructor(readonly x: number) {} }",
            ),
            ("import equals", "import x = require('./foo');"),
            (
                "aliased @nanatype/vue",
                "import { reactive as r } from '@nanatype/vue';",
            ),
            (
                "unknown @nanatype/vue",
                "import { doesNotExist } from '@nanatype/vue';",
            ),
            ("default @nanatype/vue", "import nt from '@nanatype/vue';"),
            (
                "namespace @nanatype/vue",
                "import * as nt from '@nanatype/vue';",
            ),
        ] {
            let err = strip_typescript_script("bad.ts", src, false).unwrap_err();
            assert!(!err.to_string().is_empty(), "{case} should return an error");
        }
    }

    #[test]
    fn full_export_roundtrip_strips_typescript_natively() {
        let ts_vue = br#"<script setup lang="ts">
import { defineMeta, reactive } from '@nanatype/vue';
type Count = number;
defineMeta({ name: "Roundtrip TS", default_size: [260, 110] });
const state = reactive<{ n: Count }>({ n: 1 as Count });
</script>
<template>
  <NanaFrame><NanaStat label="N" :value="state.n" /></NanaFrame>
</template>
"#;
        let mut project = PackageProject::default();
        project.files = BTreeMap::from([
            (
                PACKAGE_MANIFEST.into(),
                b"format=1\nschema=5\nid='example.ts.roundtrip'\nversion='1.0.0'\ncapabilities=['template','script']\n"
                    .to_vec(),
            ),
            ("templates/card.vue".into(), ts_vue.to_vec()),
        ]);
        let dir = tempfile::tempdir().unwrap();
        let archive = dir.path().join("roundtrip.ntpkg");
        project.export(&archive).unwrap();

        let files = ZipFiles::open(&archive).unwrap();
        let exported = String::from_utf8(files.read("templates/card.vue").unwrap()).unwrap();
        assert!(!sfc_has_typescript(&exported));
        let bundle = load_templates_bundle(&files).unwrap();
        assert!(bundle.templates.contains_key("example.ts.roundtrip/card"));
    }

    #[test]
    fn rejects_invalid_typescript_syntax() {
        let bad =
            "<script setup lang=\"ts\">\nconst x: = ;\n</script>\n<template><Box /></template>";
        assert!(strip_sfc_typescript("bad.vue", bad).is_err());
    }
}
