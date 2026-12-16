//! Scene templates, Vue SFC compiler, TypeScript erasure, visual design
//! system tokens, parameter schemas, and Skin Kit component specifications.

pub mod bindings;
pub mod design_system;
pub mod params;
pub mod skin_kit;
pub mod style;
pub mod template;
pub mod template_params;
pub mod ts_strip;
pub mod vue_sfc;

pub use bindings::{
    BindingKind, BindingNamespace, BindingPath, CHAT_SLOT_FIELDS, HOST_BINDINGS, HostBindingSpec,
    TextPart, TextTemplate, ValueFormatter, all_host_binding_paths, host_binding_kind,
};
pub use design_system::{
    DesignSystem, DesignSystemPatch, MAX_CUSTOM_SURFACES, MAX_CUSTOM_TEXT_STYLES, MotionTokens,
    PaletteSpec, ShapePatch, SpacingTokens, SurfacePatch, SurfaceRole, SurfaceRoles, SurfaceSpec,
    TextRole, TextStylePatch, TextStyleSpec, ThemeColor, TypographyRoles, valid_role_id,
};
pub use params::{
    EnumOption, MAX_CHECKS, MAX_GROUPS, MAX_OPTIONS, MAX_PARAMS, MAX_PRESETS, MAX_TEXT_GRAPHEMES,
    ParamCheck, ParamError, ParamGroup, ParamGroupListing, ParamSet, ParamSpec, ParamType,
    PresetSpec, Resolved, Schema, coerce_values_for_schema, read_schema, text_len, validate_schema,
};
pub use skin_kit::{
    BASE_KIT_SOURCE, KitComponent, KitComponentPatch, KitComponentStyle, KitDensity,
    KitDensityPatch, KitImportSource, KitLayoutHints, KitTextSlot, KitTextSlotPatch, KitVariant,
    KitVariantPatch, ResolvedKitStyle, SKIN_KIT_VERSION, STANDARD_VARIANTS, SkinKitConfig,
    SkinKitOverlay, SkinTemplateCompat, all_base_kit_components, check_kit_compatibility,
    density_padding_scale, density_spacing_scale, resolve_base_kit_component, resolve_kit_style,
    standard_density_patch, standard_variant_patch, validate_component_style,
    validate_override_params,
};
pub use style::{
    Anchor, Appearance, BorderStyleSpec, ColorRef, ColorRole, ContourPreset, DecorLayer,
    DecorMotionKind, DecorMotionSpec, DecorSpec, DecorWhen, Edge, FileKind, FontRole, GradientKind,
    GradientSpec, Len, MAX_DECOR, MAX_SHADOWS, MAX_STOPS, MotifPreset, NineSlice, ShadowSpec,
    ShapeSpec, TextAlign, TextShadowSpec, TextStrokeSpec, check_borders, check_corners,
    check_decor, check_gradient, check_shadows, check_shape, in_range,
};
pub use template::{
    AxisAlign, Condition, ConditionLiteral, ImageFit, ImageSource, JustifyContent, KitPropValue,
    ListDirection, MAX_CONDITION_DEPTH, MAX_INTERPOLATION_PARTS, MAX_TEMPLATE_DEPTH,
    MAX_TEMPLATE_NODES, MAX_TEMPLATE_SFC_BYTES, MAX_TEMPLATES_PER_PACKAGE, NodeLayout,
    PositionMode, ProgressVariant, ResolvedTemplate, RevealBindingMode, SizeSpec,
    TEMPLATE_CAPTIONS, TEMPLATE_CLOCK, TEMPLATE_COUNTDOWN, TEMPLATE_COUNTER, TEMPLATE_DANMAKU,
    TEMPLATE_DIALOGUE, TEMPLATE_GIFT_ALERT, TEMPLATE_GOAL_BAR, TEMPLATE_HISTORY, TEMPLATE_LYRICS,
    TEMPLATE_NOW_PLAYING, TEMPLATE_SONG_QUEUE, TEMPLATE_SUPERCHAT_BOARD, TEMPLATE_SUPPORTERS,
    TEMPLATE_TICKER, TEMPLATE_TODO, TEMPLATE_VOTE, TemplateBundle, TemplateFit, TemplateNode,
    TemplateNodeKind, TemplateSpec, builtin_templates, load_templates_bundle,
    load_templates_bundle_for, load_vue_templates_into, resolve_template_parts,
    template_package_id, valid_template_id, validate_template,
    validate_template_without_skin_params,
};
pub use template_params::TypedParamBinding;
pub use ts_strip::{
    PackageProjectTsExt, export_project, is_typescript_lang, sfc_has_typescript,
    strip_sfc_typescript, strip_typescript_script,
};
pub use vue_sfc::{
    CompiledSfc, CssColorToken, ScopedStyleRule, ScriptAnalysis, ScriptApi, ScriptArtifact,
    ScriptPolicy, SfcAttr, SfcBlock, SfcDocument, SourceMap, StyleSheet, compile_sfc,
    compile_sfc_with_policy, compile_template, parse_scoped_style, parse_sfc,
};
