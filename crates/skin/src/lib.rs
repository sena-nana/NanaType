//! Skin packages: manifest loading, inheritance, validation, installation,
//! registry, and 3-stage design system lowering (Schema 6).

#![forbid(unsafe_code)]

mod contour;
pub mod fonts;
mod geometry;
mod load;
mod lower;
pub mod manifest;
mod params;
mod pipeline;
mod prepared;
mod raw;
mod registry;
pub mod responsive;
pub mod skin_kit;

#[cfg(test)]
mod tests;

pub use contour::*;
pub use fonts::{
    BUILTIN_FONT_PREFIX, BuiltinFont, BuiltinFonts, builtin_font, builtin_fonts_dir, builtin_path,
    font_family, font_name, is_builtin_font,
};
pub use geometry::*;
pub use load::{BaseResolver, LoadedSkin, MAX_IMAGE_SIDE, SKIN_TAGS, load, standalone_manifest};
pub use lower::{
    SkinLoweringOptions, SurfaceTextOverrides, lower_design_system, lower_skin, scale_nameplate,
};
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
pub use skin_kit::{
    BASE_KIT_SOURCE, KitComponent, KitComponentStyle, KitDensity, KitDensityPatch, KitLayoutHints,
    KitTextSlot, KitVariant, KitVariantPatch, ResolvedKitStyle, SKIN_KIT_VERSION,
    STANDARD_VARIANTS, SkinKitConfig, SkinTemplateCompat, all_base_kit_components,
    check_kit_compatibility, check_skin_template_compat, density_padding_scale,
    density_spacing_scale, resolve_base_kit_component, resolve_kit_style, standard_density_patch,
    standard_variant_patch, validate_component_style, validate_override_params,
};
pub use toml::Table as TomlTable;

// Re-exports from layered crates for ergonomic downstream usage.
pub use nanatype_pkg::{
    DataAccess, DataDisclosure, DataFormat, DataQuery, DataSpec, DataValue, DiagnosticTarget,
    DirFiles, FileError, INTEGRITY_FILE, JsonConstraints, JsonType, LayeredFiles, LoadedData,
    LoadedSoundPack, Localized, MANIFEST, MAX_FILE_BYTES, MAX_MATERIAL_VEC4, MAX_PACKAGE_BYTES,
    MAX_PIPELINE_DEPTH, MAX_PIPELINE_TEXTURE_SIDE, MAX_PIPELINES, MemoryFiles, Meta,
    PACKAGE_FORMAT, PACKAGE_MANIFEST, PROCESSORS, PackageCapability, PackageFiles, PackageManifest,
    PackageProject, PackageSeal, ParamSig, PipelineOutput, PipelineSpec, PortSource, PortType,
    PrefixFiles, ProcessorSignature, SKIN_SCHEMA, SOUNDS_MANIFEST, ScriptSpec, SealIdentity,
    SealStatus, Severity, ShaderEffect, ShaderTarget, SkinDiagnostic, SkinFiles, SkinOrigin,
    SoundPackEntry, StrokeCommand, StrokeData, StrokeGlyph, TextData, TextureSource, ZipFiles,
    clean_path, clean_resource_path, deep_merge, load_data, localized, parse_data, processor,
    read_manifest, read_sounds, resolve_data, split_reference, supplies_keys, supplies_typing,
    verify_integrity,
};
pub use nanatype_template::{
    AxisAlign, Condition, ConditionLiteral, DesignSystem, Edges, EnumOption, ImageFit, ImageSource,
    JustifyContent, KitPropValue, ListDirection, LogFeedKind, MAX_CONDITION_DEPTH,
    MAX_CUSTOM_SURFACES, MAX_CUSTOM_TEXT_STYLES, MAX_DECOR, MAX_INTERPOLATION_PARTS, MAX_PARAMS,
    MAX_SHADOWS, MAX_STOPS, MAX_TEMPLATE_DEPTH, MAX_TEMPLATE_NODES, MAX_TEMPLATES_PER_PACKAGE,
    MotionTokens, NodeLayout, PaletteSpec, ParamCheck, ParamError, ParamGroup, ParamGroupListing,
    ParamSet, ParamSpec, ParamType, PositionMode, PresetSpec, ProgressVariant, Resolved,
    ResolvedTemplate, RevealBindingMode, SizeSpec, SpacingTokens, SurfaceRole, SurfaceRoles,
    SurfaceSpec, TEMPLATE_CAPTIONS, TEMPLATE_CLOCK, TEMPLATE_COUNTDOWN, TEMPLATE_COUNTER,
    TEMPLATE_DANMAKU, TEMPLATE_DIALOGUE, TEMPLATE_GIFT_ALERT, TEMPLATE_GOAL_BAR, TEMPLATE_HISTORY,
    TEMPLATE_LYRICS, TEMPLATE_NOW_PLAYING, TEMPLATE_SONG_QUEUE, TEMPLATE_SUBTITLE_LINE,
    TEMPLATE_SUPERCHAT_BOARD, TEMPLATE_SUPPORTERS, TEMPLATE_TICKER, TEMPLATE_TODO, TEMPLATE_VOTE,
    TemplateBundle, TemplateFit, TemplateNode, TemplateNodeKind, TemplateSpec, TextAlign, TextPart,
    TextRole, TextTemplate, ThemeColor, TypedParamBinding, TypographyRoles, ValueFormatter,
    all_host_binding_paths, builtin_templates, host_binding_kind, is_typescript_lang,
    load_templates_bundle, sfc_has_typescript, strip_sfc_typescript, strip_typescript_script,
    text_len, validate_template, validate_template_without_skin_params,
};
pub use nanatype_wgsl::{
    MAX_EXPRESSION_DEPTH, MAX_SHADER_BYTES, MAX_SHADER_NODES, MAX_SHADER_SLOTS, MaterialSpec,
    SHADER_PRELUDE, ShaderActive, ShaderProgram, ShaderSpec, SlotBinding, SlotComponent,
    shader_cost, validate_material, validate_shader,
};

use nanatype_model::Rgba8;
use std::collections::BTreeMap;

pub use nanatype_pkg::{data, files, package, project, shipped, sound_pack};
pub use nanatype_template::{bindings, design_system, template, ts_strip, vue_sfc};
pub use nanatype_wgsl as wgsl;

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
