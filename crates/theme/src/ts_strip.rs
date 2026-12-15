//! Build/export-time TypeScript-to-JavaScript stripping for `.vue` SFCs via `oxc`.
//!
//! Runtime `.ntpkg` loading (`vue_sfc::parse_sfc`) intentionally rejects
//! untranspiled `lang="ts"` so shipping packages always contain clean, auditable JS.
//! Authoring/export tooling (`PackageProject::export` / `SkinRegistry::export`)
//! strips TypeScript type annotations cleanly before writing `.ntpkg` archives.

#[cfg(feature = "ts-export")]
use std::path::Path;

#[cfg(feature = "ts-export")]
use oxc_allocator::Allocator;
#[cfg(feature = "ts-export")]
use oxc_ast::ast::Statement;
#[cfg(feature = "ts-export")]
use oxc_codegen::{Codegen, CodegenOptions, IndentChar};
#[cfg(feature = "ts-export")]
use oxc_parser::Source;
#[cfg(feature = "ts-export")]
use oxc_semantic::SemanticBuilder;
#[cfg(feature = "ts-export")]
use oxc_span::SourceType;
#[cfg(feature = "ts-export")]
use oxc_transformer::{TransformOptions, Transformer};

use crate::FileError;
use crate::vue_sfc::sfc::{SfcAttr, find_script_block};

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

#[cfg(feature = "ts-export")]
fn is_nanatype_vue_import(stmt: &Statement<'_>) -> bool {
    let Statement::ImportDeclaration(decl) = stmt else {
        return false;
    };
    decl.source.value == "@nanatype/vue"
}

#[cfg(feature = "ts-export")]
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
#[cfg(feature = "ts-export")]
pub fn strip_typescript_script(file: &str, code: &str, is_tsx: bool) -> Result<String, FileError> {
    let allocator = Allocator::default();
    let source_type = if is_tsx {
        SourceType::tsx()
    } else {
        SourceType::ts()
    };

    let parsed = Source::from_str(code, source_type, &allocator).parse();
    if !parsed.diagnostics.is_empty() {
        return Err(format_diagnostics(file, parsed.diagnostics));
    }
    let mut program = parsed.program;

    let semantic_ret = SemanticBuilder::new()
        .with_excess_capacity(2.0)
        .with_enum_eval(true)
        .build(&program);
    if !semantic_ret.diagnostics.is_empty() {
        return Err(format_diagnostics(file, semantic_ret.diagnostics));
    }
    let scoping = semantic_ret.semantic.into_scoping();

    let transform_options = TransformOptions::default();
    let transform_ret = Transformer::new(&allocator, Path::new(file), &transform_options)
        .build_with_scoping(scoping, &mut program);
    if !transform_ret.diagnostics.is_empty() {
        return Err(format_diagnostics(file, transform_ret.diagnostics));
    }

    // Type declarations and `import type` are stripped by Transformer; drop
    // `@nanatype/vue` value imports too since those APIs are ambient globals at runtime.
    program.body.retain(|stmt| !is_nanatype_vue_import(stmt));

    let codegen = Codegen::new()
        .with_options(CodegenOptions {
            indent_char: IndentChar::Space,
            indent_width: 2,
            ..CodegenOptions::default()
        })
        .build(&program);

    Ok(codegen.code)
}

#[cfg(not(feature = "ts-export"))]
pub fn strip_typescript_script(
    file: &str,
    _code: &str,
    _is_tsx: bool,
) -> Result<String, FileError> {
    Err(FileError::Io(format!(
        "{file}: TypeScript transpilation requires the `ts-export` feature on `nanatype-theme`"
    )))
}

#[cfg(feature = "ts-export")]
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

    #[cfg(not(feature = "ts-export"))]
    {
        let _ = lang;
        Err(FileError::Io(format!(
            "{file}: `<script lang=\"{lang}\">` requires the `ts-export` feature on `nanatype-theme` to strip TypeScript before packaging"
        )))
    }

    #[cfg(feature = "ts-export")]
    {
        let is_tsx = lang.trim().eq_ignore_ascii_case("tsx");
        let raw_script = &sfc_source[block.open_end..block.content_end];
        let stripped_js = strip_typescript_script(file, raw_script, is_tsx)?;

        let mut out = String::with_capacity(sfc_source.len());
        out.push_str(&sfc_source[..block.tag_start]);
        out.push_str(&rebuild_script_open_tag(&block.attrs));
        let trimmed = stripped_js.trim();
        if !trimmed.is_empty() {
            out.push('\n');
            out.push_str(trimmed);
        }
        out.push('\n');
        out.push_str(&sfc_source[block.content_end..]);
        Ok(out)
    }
}

#[cfg(all(test, feature = "ts-export"))]
mod tests {
    use super::*;
    use crate::vue_sfc::{ScriptArtifact, ScriptPolicy, compile_sfc, compile_sfc_with_policy};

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
        assert!(source.contains("const formatLabel = (n) =>"));
        assert_eq!(used_apis.len(), 4);
        assert!(declared_state_keys.contains(&"count".to_owned()));
        assert!(declared_state_keys.contains(&"label".to_owned()));
        assert_eq!(declared_commands, &vec!["reset".to_owned()]);
    }

    #[test]
    fn rejects_invalid_typescript_syntax() {
        let bad =
            "<script setup lang=\"ts\">\nconst x: = ;\n</script>\n<template><Box /></template>";
        assert!(strip_sfc_typescript("bad.vue", bad).is_err());
    }
}
