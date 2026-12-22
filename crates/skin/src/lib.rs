//! Skin packages: manifest loading, inheritance, validation, installation,
//! registry, and 3-stage design system lowering (Schema 6).

#![forbid(unsafe_code)]

mod contour;
pub mod fonts;
mod geometry;
mod kit_variants;
mod load;
mod look;
mod lower;
pub mod manifest;
mod params;
pub mod part_style;
mod pipeline;
mod prepared;
mod raw;
mod registry;
pub mod responsive;
pub mod skin_kit;
mod style;
mod user_style;

#[cfg(test)]
mod tests;

pub use contour::*;
pub use fonts::{
    BUILTIN_FONT_PREFIX, BuiltinFont, BuiltinFonts, builtin_font, builtin_fonts_dir, builtin_path,
    font_family, font_name, is_builtin_font,
};
pub use geometry::*;
pub use load::{BaseResolver, LoadedSkin, MAX_IMAGE_SIDE, SKIN_TAGS, load, standalone_manifest};
pub use lower::{SkinLoweringOptions, SurfaceTextOverrides, lower_skin};
pub use manifest::*;
pub use params::{
    ParamSite, coerce_values, resolve as resolve_params, retain_valid as retain_valid_params,
};
pub use pipeline::{BoundInput, BoundNode, MaterialBinding};
pub use prepared::PreparedSkin;
pub use raw::RawSkinManifest;
pub use registry::{
    DEFAULT_SKIN, InstallOutcome, SkinEntry, SkinRegistry, TemplateBundleEntry, builtin_dir,
};
pub use responsive::*;
pub use skin_kit::{check_skin_template_compat, provided_components};
pub use style::{LoadedStyle, MAX_SKIN_STYLESHEET_BYTES, SKIN_STYLE_FILE};

use nanatype_pkg::{
    DiagnosticTarget, INTEGRITY_FILE, MAX_FILE_BYTES, MAX_PACKAGE_BYTES, PACKAGE_FORMAT,
    PROCESSORS, PackageProject, PipelineSpec, Severity, SkinDiagnostic, SkinFiles,
    clean_resource_path, verify_integrity,
};
use nanatype_template::{
    DesignSystem, MAX_TEMPLATES_PER_PACKAGE, PaletteSpec, ParamCheck, ParamGroup, ParamSpec,
    ParamType, PresetSpec, ResolvedTemplate, TemplateSpec, load_templates_bundle,
    validate_template,
};
use nanatype_wgsl::{MaterialSpec, ShaderSpec};

use nanatype_pkg::{package, shipped};
use nanatype_template::{design_system, template};

#[cfg(test)]
use nanatype_pkg::{
    DataValue, DirFiles, FileError, MANIFEST, MemoryFiles, PACKAGE_MANIFEST, PackageCapability,
    PackageManifest, SkinOrigin, ZipFiles, clean_path, deep_merge, read_manifest,
};
#[cfg(test)]
use nanatype_template::{
    MAX_TEMPLATE_DEPTH, ParamError, Resolved, TEMPLATE_NOW_PLAYING, builtin_templates, text_len,
};
#[cfg(test)]
use nanatype_wgsl::{self as wgsl, ShaderActive, shader_cost, validate_material, validate_shader};
#[cfg(test)]
use toml::Table as TomlTable;

use nanatype_model::Rgba8;
use std::collections::BTreeMap;

/// Resolve a semantic [`ThemeColor`] with optional dynamic cover accent and skin
/// dialogue nameplate color fallback.
pub fn resolve_color_with_skin(
    ds: &DesignSystem,
    color: ThemeColor,
    dynamic_accent: Option<Rgba8>,
    skin: Option<&Skin>,
) -> Rgba8 {
    ds.resolve_color_with_dynamic(
        color,
        dynamic_accent,
        skin.map(|s| (s.dialogue.nameplate.color, s.dialogue.nameplate.text_color)),
    )
}

/// Resolve `template_id` in priority order:
/// 1. Explicit `templates/*.vue` or `overrides == template_id` in `skin`
/// 2. External template registry (`extra_templates`)
/// 3. Built-in universal templates (`builtin_templates()`)
pub fn resolve_template<'a>(
    template_id: &str,
    skin: &'a PreparedSkin,
    extra_templates: Option<&'a BTreeMap<String, TemplateSpec>>,
) -> Option<ResolvedTemplate<'a>> {
    resolve_template_with_owners(template_id, skin, extra_templates, None)
}

/// Resolve `template_id` while attributing external templates to their owning package ID.
pub fn resolve_template_with_owners<'a>(
    template_id: &str,
    skin: &'a PreparedSkin,
    extra_templates: Option<&'a BTreeMap<String, TemplateSpec>>,
    extra_owners: Option<&'a BTreeMap<String, String>>,
) -> Option<ResolvedTemplate<'a>> {
    nanatype_template::resolve_template_parts(
        template_id,
        skin.effective_design_system(),
        Some(skin.meta.id.as_str()),
        skin.template_override(template_id),
        extra_templates,
        extra_owners,
    )
}
