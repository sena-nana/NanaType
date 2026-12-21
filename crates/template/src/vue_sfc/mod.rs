//! Unified standard Vue 3 Single-File Component (SFC) compiler.

pub mod script;
pub mod sfc;
pub mod style;
mod template;

#[cfg(test)]
mod tests;

pub use script::{ScriptAnalysis, ScriptApi, ScriptArtifact, ScriptPolicy, analyze_script};
pub use sfc::{SfcAttr, SfcBlock, SfcDocument, SourceMap, parse_sfc};
pub use style::{CssColorToken, ScopedStyleRule, StyleSheet, parse_scoped_style};
pub use template::compile_template;

use crate::template::TemplateSpec;
use nanatype_pkg::SkinDiagnostic;

/// Every value exported by `@nanatype/vue`.
///
/// TypeScript stripping and script analysis both reject unknown imports, and
/// `packages/nanatype-vue/nanatype-vue.d.ts` is checked against this list.
pub(crate) const NANATYPE_VUE_VALUE_EXPORTS: &[&str] = &[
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
    "NanaCanvas",
    "Row",
    "Col",
    "Column",
    "Box",
    "Spacer",
    "Marquee",
    "Text",
    "RichText",
    "Image",
    "DisplayTrack",
    "RichTextReveal",
    "LogFeed",
];

#[derive(Debug, Clone, PartialEq)]
pub struct CompiledSfc {
    pub spec: TemplateSpec,
    pub script: ScriptArtifact,
    pub diagnostics: Vec<SkinDiagnostic>,
}

/// Compile a Vue 3 SFC under strict declarative-only policy (`capabilities = ["template"]`).
pub fn compile_sfc(file: &str, source: &str) -> Result<CompiledSfc, Vec<SkinDiagnostic>> {
    compile_sfc_with_policy(file, source, ScriptPolicy::DeclarativeOnly)
}

/// Compile a Vue 3 SFC with an explicit [`ScriptPolicy`].
pub fn compile_sfc_with_policy(
    file: &str,
    source: &str,
    policy: ScriptPolicy,
) -> Result<CompiledSfc, Vec<SkinDiagnostic>> {
    let (doc, map) = parse_sfc(file, source)?;

    let mut diags = Vec::new();
    let script_analysis = match analyze_script(source, &map, doc.script.as_ref(), policy) {
        Ok(a) => Some(a),
        Err(mut errs) => {
            diags.append(&mut errs);
            None
        }
    };
    let styles = match parse_scoped_style(source, &map, doc.style.as_ref()) {
        Ok(s) => Some(s),
        Err(mut errs) => {
            diags.append(&mut errs);
            None
        }
    };

    if !diags.is_empty() {
        return Err(diags);
    }

    let script_analysis = script_analysis.unwrap();
    let styles = styles.unwrap();
    let mut spec = compile_template(source, &map, &doc.template, &script_analysis, &styles)?;
    spec.script = script_analysis.artifact.clone();
    spec.sfc_hash = Some(*blake3::hash(source.as_bytes()).as_bytes());

    Ok(CompiledSfc {
        spec,
        script: script_analysis.artifact,
        diagnostics: Vec::new(),
    })
}
