//! Skin packages.
//!
//! A package has a `package.toml`, optional `skin.toml`, and explicitly owned
//! resources. Skins style dialogue, history and input content; operator controls
//! keep the independent application palette. Inheritance merges configuration
//! while retaining each resource's package owner. The renderer interprets the
//! same generic schema for every skin and never selects behavior by skin ID.

#![forbid(unsafe_code)]

pub mod bindings;
pub use bindings::{
    BindingKind, BindingNamespace, BindingPath, CHAT_SLOT_FIELDS, HOST_BINDINGS, HostBindingSpec,
    TextPart, TextTemplate, ValueFormatter, all_host_binding_paths, host_binding_kind,
};
mod contour;
mod data;
pub use data::{
    DataAccess, DataDisclosure, DataFormat, DataQuery, DataSpec, DataValue, JsonConstraints,
    JsonType, LoadedData, MAX_QUERY_RESULT_BYTES, TextData, load_data, parse_data, resolve_data,
    split_reference,
};
mod design_system;
pub use design_system::{
    DesignSystem, DesignSystemPatch, MAX_CUSTOM_SURFACES, MAX_CUSTOM_TEXT_STYLES, MotionTokens,
    PaletteSpec, SpacingTokens, SurfacePatch, SurfaceRole, SurfaceRoles, SurfaceSpec, TextRole,
    TextStyleSpec, ThemeColor, TypographyRoles,
};
mod files;
mod fonts;
mod geometry;
mod handwriting;
pub use handwriting::{StrokeCommand, StrokeData, StrokeGlyph};
mod load;
mod lower;
pub use lower::{finalize_skin, lower_design_system};
mod manifest;
mod pipeline;
pub use pipeline::{
    BoundInput, BoundNode, MAX_PIPELINE_TEXTURE_SIDE, MaterialBinding, PROCESSORS, ParamSig,
    PipelineOutput, PipelineSpec, PortSource, PortType, ProcessorSignature, TextureSource,
    processor,
};
mod package;
mod params;
pub use params::{
    EnumOption, MAX_PARAMS, ParamCheck, ParamError, ParamGroup, ParamGroupListing, ParamSet,
    ParamSite, ParamSpec, ParamType, PresetSpec, Resolved, coerce_values,
    resolve as resolve_params, retain_valid as retain_valid_params, text_len,
};
mod project;
pub use package::{
    PACKAGE_FORMAT, PACKAGE_MANIFEST, PackageCapability, PackageManifest, ScriptSpec,
    clean_resource_path,
};
mod ts_strip;
pub use project::{
    INTEGRITY_FILE, PackageProject, PackageSeal, SealIdentity, SealStatus, verify_integrity,
};
pub use ts_strip::{
    is_typescript_lang, sfc_has_typescript, strip_sfc_typescript, strip_typescript_script,
};
mod registry;
mod responsive;
pub use responsive::*;
mod shipped;
mod template;
mod template_params;
pub use template::{
    AxisAlign, Condition, ConditionLiteral, ImageFit, ImageSource, JustifyContent, KitPropValue,
    ListDirection, MAX_CONDITION_DEPTH, MAX_INTERPOLATION_PARTS, MAX_TEMPLATE_DEPTH,
    MAX_TEMPLATE_NODES, MAX_TEMPLATES_PER_PACKAGE, NodeLayout, PositionMode, ProgressVariant,
    ResolvedTemplate, RevealBindingMode, SizeSpec, TEMPLATE_CAPTIONS, TEMPLATE_CLOCK,
    TEMPLATE_COUNTDOWN, TEMPLATE_COUNTER, TEMPLATE_DANMAKU, TEMPLATE_DIALOGUE, TEMPLATE_GIFT_ALERT,
    TEMPLATE_GOAL_BAR, TEMPLATE_HISTORY, TEMPLATE_LYRICS, TEMPLATE_NOW_PLAYING,
    TEMPLATE_SONG_QUEUE, TEMPLATE_SUPERCHAT_BOARD, TEMPLATE_SUPPORTERS, TEMPLATE_TICKER,
    TEMPLATE_TODO, TEMPLATE_VOTE, TemplateBundle, TemplateFit, TemplateNode, TemplateSpec,
    builtin_templates, load_templates_bundle, resolve_template, resolve_template_with_owners,
    validate_template, validate_template_without_skin_params,
};
pub use template_params::TypedParamBinding;
mod vue_sfc;
pub use vue_sfc::*;
mod wgsl;
pub use wgsl::*;
mod sound_pack;
pub use sound_pack::{
    LoadedSoundPack, SOUNDS_MANIFEST, SoundPackEntry, layer as layer_sounds, read_sounds,
    supplies_keys, supplies_typing,
};

#[cfg(test)]
mod tests;

pub use contour::*;
pub use files::{
    DirFiles, FileError, MAX_FILE_BYTES, MAX_PACKAGE_BYTES, MemoryFiles, SkinFiles, ZipFiles,
    clean_path,
};
pub use fonts::{
    BUILTIN_FONT_PREFIX, BuiltinFont, BuiltinFonts, builtin_font, builtin_fonts_dir, builtin_path,
    font_family, font_name, is_builtin_font,
};
pub use geometry::*;
pub use load::{
    BaseResolver, DiagnosticTarget, LoadedSkin, MANIFEST, MAX_DECOR, MAX_IMAGE_SIDE, MAX_SHADOWS,
    MAX_STOPS, SKIN_TAGS, Severity, SkinDiagnostic, SkinOrigin, deep_merge, load, read_manifest,
    standalone_manifest,
};
pub use manifest::*;
mod skin_kit;
pub use registry::{
    DEFAULT_SKIN, InstallOutcome, SkinEntry, SkinRegistry, TemplateBundleEntry, builtin_dir,
};
pub use skin_kit::{
    KitComponent, KitComponentPatch, KitComponentStyle, KitDensity, KitDensityPatch,
    KitImportSource, KitLayoutHints, KitTextSlot, KitTextSlotPatch, KitVariant, KitVariantPatch,
    ResolvedKitStyle, SKIN_KIT_VERSION, STANDARD_VARIANTS, SkinKitConfig, SkinKitOverlay,
    SkinTemplateCompat, all_base_kit_components, check_skin_template_compat, density_padding_scale,
    density_spacing_scale, resolve_base_kit_component, resolve_kit_style, standard_density_patch,
    standard_variant_patch, validate_override_params,
};
pub use toml::Table as TomlTable;
