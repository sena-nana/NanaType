//! NanaType skin style core.
//!
//! NanaUI is the single owner of CSS syntax, selectors, cascade, variables,
//! at-rules, and standard-property lowering onto [`nana_ui_core::StyleOp`].
//! NanaType adds semantic component parts, `-nt-*` property lowering onto
//! [`NanaStyleOp`], package resource references, validation, budgets, and
//! runtime resolution against a typed [`PartTree`].
//!
//! Contract v1 uses NanaUI's ordinary `[part="name"]` attribute syntax because
//! NanaUI e85ee26 has no `::part()` AST. Only unconditional document-root
//! custom properties are compiled; non-root `--*` declarations are rejected.
//! NanaUI evaluates `@supports` internally, so those predicates can query only
//! standard NanaUI properties until it exposes a host-property predicate.
//! Public selectors are limited to registered contract tags, `[part]`,
//! `[data-template]` for templates, declared states, and declared public
//! attributes; classes, ids, universals, arbitrary attributes, and
//! pseudo-elements are rejected by contract validation.
//! The default registry contains the twelve Skin Kit contracts,
//! `nana-dialogue`, `nana-history`, and the shared `template` vocabulary;
//! package template contracts register under the same `template` tag and are
//! distinguished by canonical `data-template` identity/version.
//!
//! Template contracts may register after a stylesheet is compiled. Explicit
//! `template[data-template="..."]` selectors whose contract is not registered
//! yet stay pending; [`CompiledSkinStyle::with_registry`] and
//! [`CompiledSkinStyle::rebind_registry`] validate and index the already
//! compiled rules against the updated registry without retaining or
//! re-parsing CSS text.

mod budget;
mod compile;
mod contract;
mod diagnostic;
mod op;
mod properties;
mod rewrite;
mod selector;

pub use budget::{
    ShaderBudget, ShaderBudgetError, ShaderPlan, ShaderProgramUse, plan_shader_budget,
};
pub use compile::{
    CompiledKeyframe, CompiledKeyframeTrack, CompiledSkinStyle, ContainerContext, ResolveScratch,
    ResolvedPartStyle, StyleBudget, StyleCompileOptions, StyleResolveEnv, StyleRevision,
    StyleSourceFile,
};
pub use contract::{
    Capabilities, CapabilityGroup, ContractError, ContractId, ParentRule, PartAvailability,
    PartContract, PartId, PartNode, PartPresence, PartRegistry, PartRole, PartSafety, PartTree,
    SHARED_TEMPLATE_IDENTITY, ShaderGrants, StateContract, StateKind, TEMPLATE_ATTRIBUTE,
    TEMPLATE_TAG, ValidationError, valid_role_id,
};
pub use diagnostic::{StyleDiagnostic, StyleDiagnosticCode, StyleSeverity};
pub use op::{
    ContourKind, ContourStyle, DecorAnchor, DecorFontStyle, DecorLayerStyle, DecorMotionKindStyle,
    DecorMotionStyle, DecorSpecStyle, DecorStyle, DecorWhenStyle, FrameStyle, MaterialStyle,
    MotifKind, MotifStyle, MotionStyle, NanaStyleOp, ShaderStyle, ShaderTarget, StyleResourceKind,
    StyleResourceRef, StyleResourceRole, StyleSource,
};
pub use properties::{
    NanaPropertyParser, ParsedNanaProperty, PropertyParseContext, PropertyParseError,
    PropertyParserRegistry,
};
pub use rewrite::qualify_css_urls;
pub use selector::{AttributePartSelector, CompoundBinding, PART_ATTRIBUTE, PartSelectorAdapter};

pub use nana_ui_core::{LayoutStyle, LengthSpec, MediaEnv, StyleOp};
pub use nana_ui_css::{
    CompileContext, CompiledAnimation, CompiledTransition, ComplexSelector, ComponentValue,
    CompoundSelector, ParsedSheet, PseudoElement, Span, TypeSelector, VarScope,
};

/// Add a trusted host CSS token value to a variable scope through NanaUI's
/// tokenizer. Malformed values fail closed instead of entering a second parser.
pub fn set_host_variable(scope: &mut VarScope, name: &str, value: &str) {
    let mut diagnostics = Vec::new();
    let values = nana_ui_css::syntax::parse_component_values(value, &mut diagnostics);
    if diagnostics.is_empty() {
        scope.set(name.to_owned(), values);
    }
}
