//! Package stylesheet closure and compilation through NanaUI's CSS engine.

use std::collections::BTreeMap;
use std::sync::{Arc, LazyLock};

use nanatype_pkg::{DiagnosticTarget, SkinDiagnostic, SkinFiles};
use nanatype_style::{
    CompiledSkinStyle, PartRegistry, PropertyParserRegistry, StyleCompileOptions, StyleSourceFile,
    VarScope, set_host_variable,
};
use nanatype_template::{DesignSystem, Resolved};
use toml::{Table, Value};

pub const SKIN_STYLE_FILE: &str = "skin.ntcss";
pub const MAX_SKIN_STYLESHEET_BYTES: usize = 512 * 1024;

#[derive(Debug, Clone)]
pub struct LoadedStyle {
    pub compiled: Arc<CompiledSkinStyle>,
    /// The package closure as authored, without host-generated sheets.
    pub sources: Arc<[StyleSourceFile]>,
    /// The user's personalization, compiled above `sources`.
    pub user: Option<StyleSourceFile>,
    /// Resource paths qualified by their declaring package for resolution,
    /// fingerprints, and exports.
    pub resource_paths: Arc<[String]>,
}

impl Default for LoadedStyle {
    /// The style of a sheet without rules.
    fn default() -> Self {
        static EMPTY: LazyLock<LoadedStyle> = LazyLock::new(|| LoadedStyle {
            compiled: Arc::new(
                CompiledSkinStyle::compile_sources(
                    &[],
                    &PartRegistry::builtin(),
                    &PropertyParserRegistry::builtin(),
                    StyleCompileOptions::default(),
                )
                .expect("a sheet without rules compiles"),
            ),
            sources: Arc::default(),
            user: None,
            resource_paths: Arc::default(),
        });
        EMPTY.clone()
    }
}

impl LoadedStyle {
    /// Where the file `resource` names is found, qualified by the package that
    /// declares it.
    pub(crate) fn resource_path(
        &self,
        resource: &nanatype_style::StyleResourceRef,
    ) -> Option<&str> {
        let index = self.compiled.resource_refs().iter().position(|candidate| {
            candidate.file == resource.file
                && candidate.kind == resource.kind
                && candidate.role == resource.role
                && candidate.path == resource.path
        })?;
        self.resource_paths.get(index).map(String::as_str)
    }
}

impl PartialEq for LoadedStyle {
    /// Two styles are equal when they draw the same: same sheets, same
    /// expanded operations (tokens and params included), same resources. The
    /// name of a sheet carries the package id and only serves diagnostics.
    fn eq(&self, other: &Self) -> bool {
        let css = |style: &Self| {
            let sheets = style.sources.iter().chain(&style.user);
            sheets.map(|sheet| sheet.css.clone()).collect::<Vec<_>>()
        };
        (Arc::ptr_eq(&self.compiled, &other.compiled)
            || (self.sources.len() == other.sources.len()
                && css(self) == css(other)
                && self.compiled.same_operations(&other.compiled)))
            && self.resource_paths == other.resource_paths
    }
}

/// What a stylesheet closure is compiled against besides its own text.
pub struct StyleInputs<'a> {
    pub design_system: &'a DesignSystem,
    pub params: &'a BTreeMap<String, Resolved>,
    pub user: Option<&'a StyleSourceFile>,
    pub registry: &'a PartRegistry,
    pub active_package_id: &'a str,
}

/// Read the inherited `.ntcss` closure in root-to-child cascade order.
///
/// Each stylesheet keeps its own file identity. NanaUI stitches the closure
/// into one cascade and `nanatype-style` remaps diagnostics and resources back
/// to the declaring sheet.
pub fn load_style_sources(
    chain: &[Table],
    layers: &[Arc<dyn SkinFiles>],
    out: &mut Vec<SkinDiagnostic>,
) -> Vec<StyleSourceFile> {
    let mut sources = Vec::new();
    for (index, files) in layers.iter().enumerate().rev() {
        if !files.exists(SKIN_STYLE_FILE) {
            continue;
        }
        let bytes = match files.read(SKIN_STYLE_FILE) {
            Ok(bytes) => bytes,
            Err(error) => {
                out.push(SkinDiagnostic::error(
                    SKIN_STYLE_FILE,
                    format!("{SKIN_STYLE_FILE}: {error}"),
                ));
                continue;
            }
        };
        if bytes.len() > MAX_SKIN_STYLESHEET_BYTES {
            out.push(SkinDiagnostic::error(
                SKIN_STYLE_FILE,
                format!(
                    "`{SKIN_STYLE_FILE}` exceeds the {} KiB stylesheet limit",
                    MAX_SKIN_STYLESHEET_BYTES / 1024
                ),
            ));
            continue;
        }
        let css = match String::from_utf8(bytes) {
            Ok(css) => css,
            Err(_) => {
                out.push(SkinDiagnostic::error(
                    SKIN_STYLE_FILE,
                    format!("`{SKIN_STYLE_FILE}` is not UTF-8"),
                ));
                continue;
            }
        };
        let package_id = files
            .cached_package_manifest()
            .map(|package| package.meta.id.clone())
            .or_else(|| {
                nanatype_pkg::PackageManifest::read(&**files)
                    .ok()
                    .map(|package| package.meta.id)
            })
            .unwrap_or_else(|| {
                chain
                    .get(index)
                    .and_then(|table| table.get("meta"))
                    .and_then(Value::as_table)
                    .and_then(|meta| meta.get("id"))
                    .and_then(Value::as_str)
                    .unwrap_or("skin")
                    .to_owned()
            });
        sources.push(StyleSourceFile {
            file: Arc::from(format!("{package_id}/{SKIN_STYLE_FILE}")),
            css: Arc::from(css),
        });
    }
    sources
}

pub fn compile_style(
    sources: &[StyleSourceFile],
    inputs: &StyleInputs<'_>,
    out: &mut Vec<SkinDiagnostic>,
) -> Option<LoadedStyle> {
    let mut variables = VarScope::new();
    for (name, value) in host_variables(inputs.design_system) {
        set_host_variable(&mut variables, name, &value);
    }
    for (id, value) in inputs.params {
        set_host_variable(&mut variables, &format!("--param-{id}"), &param_css(value));
    }
    let mut options = StyleCompileOptions {
        variables,
        ..StyleCompileOptions::default()
    };
    // The user's sheet comes first so that its layer is the first one, then the
    // host's variants for the skin to refine; the budget stays the author's.
    let mut cascade = Vec::with_capacity(sources.len() + 2);
    if let Some(user) = inputs.user {
        cascade.push(user.clone());
    }
    cascade.extend(crate::kit_variants::kit_variants(sources));
    for host in &cascade {
        options.budget.max_stylesheet_bytes += host.css.len() + 1;
        options.budget.max_rules += host.css.matches('{').count();
    }
    cascade.extend_from_slice(sources);
    match CompiledSkinStyle::compile_sources(
        &cascade,
        inputs.registry,
        &PropertyParserRegistry::builtin(),
        options,
    ) {
        Ok(compiled) => {
            let resource_paths = compiled
                .resource_refs()
                .iter()
                .map(|resource| {
                    let owner = resource
                        .file
                        .rsplit_once('/')
                        .map(|(owner, _)| owner)
                        .unwrap_or(inputs.active_package_id);
                    if resource.path.starts_with("pkg:") || owner == inputs.active_package_id {
                        resource.path.to_string()
                    } else {
                        format!("pkg:{owner}/{}", resource.path)
                    }
                })
                .collect::<Vec<_>>();
            Some(LoadedStyle {
                compiled: Arc::new(compiled),
                sources: Arc::from(sources.to_vec()),
                user: inputs.user.cloned(),
                resource_paths: Arc::from(resource_paths),
            })
        }
        Err(errors) => {
            out.extend(errors.into_iter().map(to_skin_diagnostic));
            None
        }
    }
}

pub fn to_skin_diagnostic(error: nanatype_style::StyleDiagnostic) -> SkinDiagnostic {
    let (line, column) = error.span.line_col(&error.file);
    let message = format!("{}:{}:{}: {}", error.file, line, column, error.message);
    let diagnostic = if error.is_error() {
        SkinDiagnostic::error(SKIN_STYLE_FILE, message)
    } else {
        SkinDiagnostic::warning(SKIN_STYLE_FILE, message)
    };
    diagnostic.with_target(DiagnosticTarget::Source {
        file: error.file.to_string(),
        line,
        column,
    })
}

/// A param value as the CSS value `var(--param-<id>)` expands to. Numbers are
/// unitless, so a sheet gives them their unit with `calc()`; switches are
/// `1` or `0`; choices are their option id.
fn param_css(value: &Resolved) -> String {
    match value {
        Resolved::Number(value) => value.to_string(),
        Resolved::Bool(value) => u8::from(*value).to_string(),
        Resolved::Color(value) => value.to_hex(),
        Resolved::Enum { id, .. } => id.clone(),
        Resolved::Text(value) => crate::user_style::css_string(value),
    }
}

fn host_variables(design_system: &DesignSystem) -> Vec<(&'static str, String)> {
    let palette = &design_system.palette;
    let spacing = &design_system.spacing;
    vec![
        ("--accent", palette.accent.to_hex()),
        ("--surface", palette.surface.to_hex()),
        ("--surface-alt", palette.surface_alt.to_hex()),
        ("--surface-subtle", palette.surface_subtle.to_hex()),
        ("--border", palette.border.to_hex()),
        ("--text", palette.text.to_hex()),
        ("--text-muted", palette.text_muted.to_hex()),
        ("--text-on-accent", palette.text_on_accent.to_hex()),
        (
            "--success",
            palette
                .success
                .unwrap_or_else(|| nanatype_model::Rgba8::rgb(46, 174, 96))
                .to_hex(),
        ),
        (
            "--warning",
            palette
                .warning
                .unwrap_or_else(|| nanatype_model::Rgba8::rgb(230, 162, 60))
                .to_hex(),
        ),
        (
            "--danger",
            palette
                .danger
                .unwrap_or_else(|| nanatype_model::Rgba8::rgb(220, 76, 76))
                .to_hex(),
        ),
        ("--space-xs", format_px(spacing.xs)),
        ("--space-sm", format_px(spacing.sm)),
        ("--space-md", format_px(spacing.md)),
        ("--space-lg", format_px(spacing.lg)),
        ("--space-xl", format_px(spacing.xl)),
        ("--radius-sm", format_px(spacing.radius_sm)),
        ("--radius-md", format_px(spacing.radius_md)),
        ("--radius-lg", format_px(spacing.radius_lg)),
        ("--font-body", "body".into()),
        ("--font-name", "name".into()),
        ("--font-accent", "accent".into()),
    ]
}

fn format_px(value: f32) -> String {
    if value.fract() == 0.0 {
        format!("{}px", value as i64)
    } else {
        format!("{value}px")
    }
}
