//! One-time stylesheet compilation and indexed runtime resolution.
//!
//! NanaUI owns the complete CSS pipeline. NanaType intercepts only its own
//! `-nt-*` declarations because `nana_ui_css::compile_declarations` has no
//! host-property callback: those values are first expanded by NanaUI's
//! `expand_vars`, then sent to [`PropertyParserRegistry`].
//!
//! NanaUI's `@supports` evaluator runs inside `parse_stylesheet` and therefore
//! can only query standard NanaUI properties. Host `-nt-*` properties cannot
//! participate in `@supports` until NanaUI exposes a host-property predicate.
//!
//! Contract v1 supports only document-root custom properties. NanaUI's
//! `ParsedSheet::root_var_scope` supplies those declarations; any non-root
//! `--*` declaration fails with a source-mapped diagnostic instead of being
//! counted and silently dropped.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use nana_ui_core::{
    AnimatableProperty, ContainerType, DisplaySpec, Easing, FilterValue, FontFaceRule, LayoutStyle,
    LengthSpec, MediaEnv, MediaQueryList, MotionCurve, MotionValue, MotionValueKind, PaintColor,
    StyleOp, VisibilitySpec,
};
use nana_ui_css::Span;
use nana_ui_css::syntax::at_rule::{KeyframesRule, LayerOrder};
use nana_ui_css::{
    CascadeKey, CompileContext, CompiledDecls, ComponentValue, ContainerQuery, Declaration,
    ParsedSheet, Specificity, VarScope, compile_declarations, expand_vars, parse_stylesheet,
};

use crate::budget::ShaderBudget;
use crate::contract::{PartContract, PartId, PartRegistry, PartTree};
use crate::diagnostic::{StyleDiagnostic, StyleDiagnosticCode};
use crate::op::{MotionStyle, NanaStyleOp, StyleResourceKind, StyleResourceRef, StyleResourceRole};
use crate::properties::{PropertyParseContext, PropertyParserRegistry, normalize_property_name};
use crate::rewrite::font_face_urls;
use crate::selector::{
    AttributePartSelector, PartSelectorAdapter, SelectorBinding, selector_matches,
    validate_selector,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StyleBudget {
    pub max_stylesheet_bytes: usize,
    pub max_rules: usize,
    pub max_selectors_per_rule: usize,
    pub max_declarations_per_rule: usize,
    pub max_resource_refs: usize,
    pub max_compiled_ops: usize,
    pub shader: ShaderBudget,
}

impl Default for StyleBudget {
    fn default() -> Self {
        Self {
            max_stylesheet_bytes: 512 * 1024,
            max_rules: 4096,
            max_selectors_per_rule: 64,
            max_declarations_per_rule: 256,
            max_resource_refs: 256,
            max_compiled_ops: 262_144,
            shader: ShaderBudget::default(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct StyleCompileOptions {
    pub budget: StyleBudget,
    pub compile_context: CompileContext,
    /// Host/design-system variables. Document-root stylesheet variables are
    /// resolved by NanaUI and layered above these values.
    pub variables: VarScope,
}

impl Default for StyleCompileOptions {
    fn default() -> Self {
        Self {
            budget: StyleBudget::default(),
            compile_context: CompileContext::default(),
            variables: VarScope::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ContainerContext {
    pub name: Option<Arc<str>>,
    pub container_type: ContainerType,
    pub width: f32,
    pub height: f32,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct StyleResolveEnv {
    pub media: MediaEnv,
    /// Nearest query container first.
    pub container: Option<ContainerContext>,
    /// Additional eligible ancestors, nearest first. A container may appear
    /// more than once when it declares multiple `container-name`s.
    pub container_ancestors: Vec<ContainerContext>,
}

/// Which rules of one contract an environment and a set of states let through.
/// Two equal revisions of a style resolve its parts alike, so a host rebuilds
/// only when this changes and not at every step of a window being resized.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StyleRevision {
    conditions: Vec<bool>,
    states: BTreeMap<String, String>,
}

#[derive(Debug, Default)]
pub struct ResolveScratch {
    best_match: Vec<usize>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedPartStyle {
    pub part: PartId,
    /// Ordered low-to-high cascade of NanaUI style leaves.
    pub style_ops: Vec<StyleOp>,
    /// Ordered low-to-high cascade of NanaType-specific operations.
    pub nana_ops: Vec<NanaStyleOp>,
    /// Resource references used by matched declarations.
    pub resource_refs: Vec<StyleResourceRef>,
    /// `style_ops` applied once through NanaUI's layout style model.
    pub layout: LayoutStyle,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CompiledKeyframe {
    pub offset: f32,
    pub value: MotionValue,
    pub easing: Option<Easing>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CompiledKeyframeTrack {
    pub property: AnimatableProperty,
    pub stops: Vec<CompiledKeyframe>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StyleSourceFile {
    pub file: Arc<str>,
    pub css: Arc<str>,
}

#[derive(Debug, Clone)]
struct SourceMap {
    spans: Vec<(usize, usize, Arc<str>)>,
}

impl SourceMap {
    fn locate(&self, span: Span) -> (Arc<str>, Span) {
        for (start, end, file) in &self.spans {
            if span.start >= *start && span.start <= *end {
                return (
                    Arc::clone(file),
                    Span::new(
                        span.start.saturating_sub(*start),
                        span.end.min(*end).saturating_sub(*start),
                    ),
                );
            }
        }
        self.spans
            .last()
            .map(|(_, _, file)| (Arc::clone(file), Span::EMPTY))
            .unwrap_or_else(|| (Arc::from("skin.ntcss"), Span::EMPTY))
    }

    fn remap_diagnostic(&self, diagnostic: &mut StyleDiagnostic) {
        (diagnostic.file, diagnostic.span) = self.locate(diagnostic.span);
    }

    fn remap_resource(&self, resource: &mut StyleResourceRef) {
        (resource.file, resource.span) = self.locate(resource.span);
    }
}

#[derive(Debug, Clone)]
struct CompiledConditions {
    media: Vec<MediaQueryList>,
    container: Option<ContainerQuery>,
}

impl CompiledConditions {
    fn is_empty(&self) -> bool {
        self.media.is_empty() && self.container.is_none()
    }

    fn hold_in(&self, env: &StyleResolveEnv) -> bool {
        self.media.iter().all(|query| query.matches(&env.media))
            && self
                .container
                .as_ref()
                .is_none_or(|query| container_matches(query, env))
    }
}

#[derive(Debug, Clone)]
struct CompiledSelector {
    selector: nana_ui_css::ComplexSelector,
    specificity: Specificity,
}

#[derive(Debug, Clone, PartialEq)]
#[allow(clippy::large_enum_variant)]
enum CompiledOp {
    Standard(Vec<StyleOp>),
    Nana(NanaStyleOp),
}

#[derive(Debug, Clone)]
struct CompiledDeclarationSet {
    operations: Arc<[CompiledOp]>,
    resources: Arc<[StyleResourceRef]>,
    /// Normalized declaration names with their spans for contract-dependent
    /// safety diagnostics when this set is bound to a part contract.
    property_spans: Arc<[(String, Span)]>,
    /// `-nt-*` operations that require capability validation against a part.
    nana_gates: Arc<[NanaOperationGate]>,
    op_count: usize,
}

impl CompiledDeclarationSet {
    fn same_operations(&self, other: &Self) -> bool {
        let without_sheet = |op: &NanaStyleOp| {
            let mut op = op.clone();
            for resource in op.resources_mut() {
                resource.file = Arc::from("");
            }
            op
        };
        self.operations.len() == other.operations.len()
            && self
                .operations
                .iter()
                .zip(other.operations.iter())
                .all(|(a, b)| match (a, b) {
                    (CompiledOp::Nana(x), CompiledOp::Nana(y)) => {
                        x == y || without_sheet(x) == without_sheet(y)
                    }
                    _ => a == b,
                })
    }

    fn is_empty(&self) -> bool {
        self.operations.is_empty() && self.resources.is_empty()
    }

    fn safety_span(&self, property: &str) -> Span {
        self.property_spans
            .iter()
            .rev()
            .find(|(name, _)| {
                if property == "outline" {
                    name.starts_with("outline")
                } else if property == "user-select" {
                    matches!(name.as_str(), "user-select" | "-webkit-user-select")
                } else {
                    name == property
                }
            })
            .or_else(|| self.property_spans.first())
            .map_or(Span::EMPTY, |(_, span)| *span)
    }

    fn transform_nana_ops(&mut self, mut transform: impl FnMut(&mut NanaStyleOp)) {
        let operations = self
            .operations
            .iter()
            .map(|operation| {
                let mut operation = operation.clone();
                if let CompiledOp::Nana(op) = &mut operation {
                    transform(op);
                }
                operation
            })
            .collect::<Vec<_>>();
        self.op_count = count_compiled_ops(&operations);
        self.operations = operations.into();
    }

    fn without_nana_ops(&mut self, remove: impl Fn(&NanaStyleOp) -> bool) {
        let mut retained = Vec::with_capacity(self.operations.len());
        let mut index_map = vec![None; self.operations.len()];
        for (old_index, operation) in self.operations.iter().enumerate() {
            let keep = match operation {
                CompiledOp::Nana(op) => !remove(op),
                CompiledOp::Standard(_) => true,
            };
            if keep {
                index_map[old_index] = Some(retained.len());
                retained.push(operation.clone());
            }
        }
        self.op_count = count_compiled_ops(&retained);
        self.operations = retained.into();
        let gates = self
            .nana_gates
            .iter()
            .filter_map(|gate| {
                let operation_index = (*index_map.get(gate.operation_index)?)?;
                Some(NanaOperationGate {
                    operation_index,
                    property: Arc::clone(&gate.property),
                    span: gate.span,
                })
            })
            .collect::<Vec<_>>();
        self.nana_gates = gates.into();
    }
}

fn count_compiled_ops(operations: &[CompiledOp]) -> usize {
    operations
        .iter()
        .map(|operation| match operation {
            CompiledOp::Standard(ops) => ops.len(),
            CompiledOp::Nana(_) => 1,
        })
        .sum()
}

#[derive(Debug, Clone)]
struct NanaOperationGate {
    operation_index: usize,
    property: Arc<str>,
    span: Span,
}

/// One rule whose declarations have been compiled independently of any
/// concrete contract. Selectors remain NanaUI-parsed ASTs in the combined
/// stylesheet source space; binding them to a registry happens separately.
#[derive(Debug, Clone)]
struct CompiledRule {
    rule_index: usize,
    layer: LayerOrder,
    source_order: u32,
    selectors: Vec<CompiledSelector>,
    conditions: Arc<CompiledConditions>,
    normal: CompiledDeclarationSet,
    important: CompiledDeclarationSet,
}

#[derive(Debug, Clone)]
struct CompiledRuleGroup {
    target: PartId,
    logical_group: usize,
    selectors: Vec<CompiledSelector>,
    conditions: Arc<CompiledConditions>,
    operations: Arc<[CompiledOp]>,
    resources: Arc<[StyleResourceRef]>,
}

#[derive(Debug, Clone)]
struct CompiledCandidate {
    group: usize,
    selector: usize,
    key: CascadeKey,
}

#[derive(Debug, Default)]
struct BoundStyle {
    groups: Vec<CompiledRuleGroup>,
    candidates: Vec<CompiledCandidate>,
    index: BTreeMap<PartId, Vec<usize>>,
    pending_templates: BTreeSet<Arc<str>>,
    diagnostics: Vec<StyleDiagnostic>,
}

#[derive(Debug, Clone)]
pub struct CompiledSkinStyle {
    file: Arc<str>,
    source_map: SourceMap,
    /// Registry-independent compiled rules. Rebinding validates and indexes
    /// these without retaining or re-parsing the original CSS text.
    rules: Arc<[CompiledRule]>,
    groups: Vec<CompiledRuleGroup>,
    candidates: Vec<CompiledCandidate>,
    logical_group_count: usize,
    /// Combined candidate indexes, already sorted by NanaUI `CascadeKey`.
    index: BTreeMap<PartId, Vec<usize>>,
    resource_refs: Arc<[StyleResourceRef]>,
    diagnostics: Arc<[StyleDiagnostic]>,
    keyframes: Arc<BTreeMap<String, KeyframesRule>>,
    compiled_keyframes: Arc<BTreeMap<String, Vec<CompiledKeyframeTrack>>>,
    font_faces: Arc<[FontFaceRule]>,
    pending_templates: BTreeSet<Arc<str>>,
    adapter: Arc<dyn PartSelectorAdapter>,
    registry: Arc<PartRegistry>,
    shader_budget: ShaderBudget,
}

impl CompiledSkinStyle {
    pub fn compile(
        file: impl Into<Arc<str>>,
        css: &str,
        registry: &PartRegistry,
        parsers: &PropertyParserRegistry,
        options: StyleCompileOptions,
    ) -> Result<Self, Vec<StyleDiagnostic>> {
        Self::compile_with_adapter(
            file,
            css,
            registry,
            parsers,
            options,
            Arc::new(AttributePartSelector),
        )
    }

    pub fn compile_with_adapter(
        file: impl Into<Arc<str>>,
        css: &str,
        registry: &PartRegistry,
        parsers: &PropertyParserRegistry,
        options: StyleCompileOptions,
        adapter: Arc<dyn PartSelectorAdapter>,
    ) -> Result<Self, Vec<StyleDiagnostic>> {
        Self::compile_sources_with_adapter(
            &[StyleSourceFile {
                file: file.into(),
                css: css.into(),
            }],
            registry,
            parsers,
            options,
            adapter,
        )
    }

    pub fn compile_sources(
        sources: &[StyleSourceFile],
        registry: &PartRegistry,
        parsers: &PropertyParserRegistry,
        options: StyleCompileOptions,
    ) -> Result<Self, Vec<StyleDiagnostic>> {
        Self::compile_sources_with_adapter(
            sources,
            registry,
            parsers,
            options,
            Arc::new(AttributePartSelector),
        )
    }

    pub fn compile_sources_with_adapter(
        sources: &[StyleSourceFile],
        registry: &PartRegistry,
        parsers: &PropertyParserRegistry,
        options: StyleCompileOptions,
        adapter: Arc<dyn PartSelectorAdapter>,
    ) -> Result<Self, Vec<StyleDiagnostic>> {
        let total_bytes = sources
            .iter()
            .map(|source| source.css.len())
            .sum::<usize>()
            .saturating_add(sources.len().saturating_sub(1));
        if total_bytes > options.budget.max_stylesheet_bytes {
            let (file, span) = sources
                .last()
                .map(|source| (Arc::clone(&source.file), Span::new(0, source.css.len())))
                .unwrap_or_else(|| (Arc::from("skin.ntcss"), Span::EMPTY));
            return Err(vec![StyleDiagnostic::error(
                file,
                StyleDiagnosticCode::BudgetExceeded,
                span,
                format!(
                    "stylesheet closure exceeds the {} byte budget",
                    options.budget.max_stylesheet_bytes
                ),
            )]);
        }

        let mut css = String::with_capacity(total_bytes);
        let mut map = SourceMap { spans: Vec::new() };
        for (index, source) in sources.iter().enumerate() {
            let start = css.len();
            css.push_str(&source.css);
            let end = css.len();
            map.spans.push((start, end, Arc::clone(&source.file)));
            if index + 1 < sources.len() {
                css.push('\n');
            }
        }
        let file: Arc<str> = sources
            .last()
            .map(|source| Arc::clone(&source.file))
            .unwrap_or_else(|| Arc::from("skin.ntcss"));
        let css = css.as_str();
        let parsed = parse_stylesheet(css);
        let mut diagnostics: Vec<StyleDiagnostic> = parsed
            .diags
            .iter()
            .cloned()
            .map(|diagnostic| StyleDiagnostic::from_css(&file, diagnostic))
            .collect();

        if parsed.rules.len() > options.budget.max_rules {
            diagnostics.push(StyleDiagnostic::error(
                file.clone(),
                StyleDiagnosticCode::BudgetExceeded,
                Span::new(0, css.len()),
                format!(
                    "stylesheet has {} rules; the budget is {}",
                    parsed.rules.len(),
                    options.budget.max_rules
                ),
            ));
        }
        if diagnostics.iter().any(StyleDiagnostic::is_error) {
            for diagnostic in &mut diagnostics {
                map.remap_diagnostic(diagnostic);
            }
            return Err(diagnostics);
        }

        let theme = if options.compile_context.color_opts.dark_scheme {
            "dark"
        } else {
            "light"
        };
        let root_vars = merge_root_variables(&parsed, options.variables, theme);
        let compiled_keyframes = compile_keyframe_tracks(
            &file,
            &parsed.keyframes,
            &root_vars,
            &options.compile_context,
            &mut diagnostics,
        );

        let mut rules = Vec::new();
        let mut resource_refs = Vec::new();
        let mut compiled_ops = 0usize;
        let mut resource_budget_reported = false;
        let mut operation_budget_reported = false;

        for (span, url) in font_face_urls(css) {
            let (source_file, local_span) = map.locate(span);
            match StyleResourceRef::new(
                source_file.clone(),
                StyleResourceKind::Font,
                StyleResourceRole::Font,
                url,
                "@font-face",
                local_span,
            ) {
                Ok(resource) => push_unique_resource(&mut resource_refs, &resource),
                Err(message) => diagnostics.push(StyleDiagnostic::error(
                    file.clone(),
                    StyleDiagnosticCode::Resource,
                    span,
                    message,
                )),
            }
        }

        for (rule_index, rule) in parsed.rules.iter().enumerate() {
            if resource_budget_reported && operation_budget_reported {
                break;
            }
            for custom in &rule.custom_props {
                let resource_start = resource_refs.len();
                collect_url_resources(
                    &file,
                    &custom.value,
                    StyleResourceKind::Image,
                    StyleResourceRole::Other,
                    &custom.name,
                    &mut resource_refs,
                    &mut diagnostics,
                );
                for resource in &mut resource_refs[resource_start..] {
                    map.remap_resource(resource);
                }
            }
            if !rule.custom_props.is_empty() {
                let root_target = rule.media.is_empty()
                    && rule.container.is_none()
                    && rule.selectors.0.iter().all(selector_targets_document_root);
                if !root_target {
                    for custom in &rule.custom_props {
                        diagnostics.push(StyleDiagnostic::error(
                            file.clone(),
                            StyleDiagnosticCode::UnsupportedVariableScope,
                            custom.span,
                            format!(
                                "custom property `{}` is only supported on unconditional document-root selectors in contract v1",
                                custom.name
                            ),
                        ));
                    }
                }
            }

            if rule.selectors.0.len() > options.budget.max_selectors_per_rule {
                diagnostics.push(StyleDiagnostic::error(
                    file.clone(),
                    StyleDiagnosticCode::BudgetExceeded,
                    rule.span,
                    format!(
                        "rule has {} selectors; the budget is {}",
                        rule.selectors.0.len(),
                        options.budget.max_selectors_per_rule
                    ),
                ));
                continue;
            }
            let declaration_count = rule.declarations.len() + rule.custom_props.len();
            if declaration_count > options.budget.max_declarations_per_rule {
                diagnostics.push(StyleDiagnostic::error(
                    file.clone(),
                    StyleDiagnosticCode::BudgetExceeded,
                    rule.span,
                    format!(
                        "rule has {declaration_count} declarations/custom properties; the budget is {}",
                        options.budget.max_declarations_per_rule
                    ),
                ));
                continue;
            }

            let container = match &rule.container {
                None => None,
                Some(Ok(query)) => Some(query.clone()),
                Some(Err(reason)) => {
                    diagnostics.push(StyleDiagnostic::warning(
                        file.clone(),
                        StyleDiagnosticCode::UnsupportedContainer,
                        rule.span,
                        format!(
                            "`@container` query uses {reason}, which NanaType cannot evaluate; rule ignored"
                        ),
                    ));
                    continue;
                }
            };

            if rule.declarations.is_empty() {
                continue;
            }

            let conditions = Arc::new(CompiledConditions {
                media: rule.media.clone(),
                container,
            });

            let normal: Vec<Declaration> = rule
                .declarations
                .iter()
                .filter(|declaration| !declaration.important)
                .cloned()
                .collect();
            let important: Vec<Declaration> = rule
                .declarations
                .iter()
                .filter(|declaration| declaration.important)
                .cloned()
                .collect();

            let (normal, mut normal_diagnostics) = compile_declaration_set(
                &file,
                &normal,
                parsers,
                &root_vars,
                &options.compile_context,
                &map,
            );
            diagnostics.append(&mut normal_diagnostics);
            let (important, mut important_diagnostics) = compile_declaration_set(
                &file,
                &important,
                parsers,
                &root_vars,
                &options.compile_context,
                &map,
            );
            diagnostics.append(&mut important_diagnostics);

            for compiled in [&normal, &important] {
                if compiled.is_empty() {
                    continue;
                }
                compiled_ops = compiled_ops.saturating_add(compiled.op_count);
                for resource in compiled.resources.iter() {
                    push_unique_resource(&mut resource_refs, resource);
                }
                if resource_refs.len() > options.budget.max_resource_refs
                    && !resource_budget_reported
                {
                    resource_budget_reported = true;
                    diagnostics.push(StyleDiagnostic::error(
                        file.clone(),
                        StyleDiagnosticCode::BudgetExceeded,
                        Span::new(0, css.len()),
                        format!(
                            "stylesheet exceeds the {} resource-reference budget",
                            options.budget.max_resource_refs
                        ),
                    ));
                }
                if compiled_ops > options.budget.max_compiled_ops && !operation_budget_reported {
                    operation_budget_reported = true;
                    diagnostics.push(StyleDiagnostic::error(
                        file.clone(),
                        StyleDiagnosticCode::BudgetExceeded,
                        Span::new(0, css.len()),
                        format!(
                            "stylesheet exceeds the {} compiled-operation budget",
                            options.budget.max_compiled_ops
                        ),
                    ));
                }
            }

            if normal.is_empty() && important.is_empty() {
                continue;
            }
            rules.push(CompiledRule {
                rule_index,
                layer: rule.layer,
                source_order: rule.source_order,
                selectors: rule
                    .selectors
                    .0
                    .iter()
                    .map(|selector| CompiledSelector {
                        selector: selector.clone(),
                        specificity: selector.specificity(),
                    })
                    .collect(),
                conditions,
                normal,
                important,
            });
        }

        if resource_refs.len() > options.budget.max_resource_refs && !resource_budget_reported {
            diagnostics.push(StyleDiagnostic::error(
                file.clone(),
                StyleDiagnosticCode::BudgetExceeded,
                Span::new(0, css.len()),
                format!(
                    "stylesheet references {} resources; the budget is {}",
                    resource_refs.len(),
                    options.budget.max_resource_refs
                ),
            ));
        }
        if compiled_ops > options.budget.max_compiled_ops && !operation_budget_reported {
            diagnostics.push(StyleDiagnostic::error(
                file.clone(),
                StyleDiagnosticCode::BudgetExceeded,
                Span::new(0, css.len()),
                format!(
                    "stylesheet compiles to {compiled_ops} operations; the budget is {}",
                    options.budget.max_compiled_ops
                ),
            ));
        }
        if diagnostics.iter().any(StyleDiagnostic::is_error) {
            for diagnostic in &mut diagnostics {
                map.remap_diagnostic(diagnostic);
            }
            return Err(diagnostics);
        }
        for diagnostic in &mut diagnostics {
            map.remap_diagnostic(diagnostic);
        }

        let rules: Arc<[CompiledRule]> = rules.into();
        let mut bound = bind_rules(&rules, registry, adapter.as_ref(), &file);
        for diagnostic in &mut bound.diagnostics {
            map.remap_diagnostic(diagnostic);
        }
        diagnostics.append(&mut bound.diagnostics);
        if diagnostics.iter().any(StyleDiagnostic::is_error) {
            return Err(diagnostics);
        }
        let logical_group_count = parsed.rules.len() * 2;
        Ok(Self {
            file,
            source_map: map,
            rules,
            groups: bound.groups,
            candidates: bound.candidates,
            logical_group_count,
            index: bound.index,
            resource_refs: resource_refs.into(),
            diagnostics: diagnostics.into(),
            keyframes: Arc::new(parsed.keyframes),
            compiled_keyframes: Arc::new(compiled_keyframes),
            font_faces: parsed.font_faces.into(),
            pending_templates: bound.pending_templates,
            adapter,
            registry: Arc::new(registry.clone()),
            shader_budget: options.budget.shader,
        })
    }

    /// Rebind this compiled stylesheet to a registry that has gained template
    /// contracts since compilation.
    ///
    /// Declarations, variable expansion, conditions, and selectors were
    /// compiled once. Rebinding validates selector targets and contract-gated
    /// operations against the new registry and rebuilds the candidate index
    /// from the stored compiled rules; CSS text is neither retained nor
    /// re-parsed. On error, the existing binding is left unchanged.
    pub fn rebind_registry(&mut self, registry: &PartRegistry) -> Result<(), Vec<StyleDiagnostic>> {
        let mut bound = bind_rules(&self.rules, registry, self.adapter.as_ref(), &self.file);
        for diagnostic in &mut bound.diagnostics {
            self.source_map.remap_diagnostic(diagnostic);
        }
        if bound.diagnostics.iter().any(StyleDiagnostic::is_error) {
            return Err(bound.diagnostics);
        }
        self.groups = bound.groups;
        self.candidates = bound.candidates;
        self.index = bound.index;
        self.pending_templates = bound.pending_templates;
        self.registry = Arc::new(registry.clone());
        Ok(())
    }

    /// Return a rebound copy of this compiled stylesheet for `registry`.
    ///
    /// This shares the immutable compiled rules and resources with `self`
    /// while rebuilding only the registry-dependent binding and candidate
    /// index.
    pub fn with_registry(&self, registry: &PartRegistry) -> Result<Self, Vec<StyleDiagnostic>> {
        let mut bound = bind_rules(&self.rules, registry, self.adapter.as_ref(), &self.file);
        for diagnostic in &mut bound.diagnostics {
            self.source_map.remap_diagnostic(diagnostic);
        }
        if bound.diagnostics.iter().any(StyleDiagnostic::is_error) {
            return Err(bound.diagnostics);
        }
        Ok(Self {
            file: Arc::clone(&self.file),
            source_map: self.source_map.clone(),
            rules: Arc::clone(&self.rules),
            groups: bound.groups,
            candidates: bound.candidates,
            logical_group_count: self.logical_group_count,
            index: bound.index,
            resource_refs: Arc::clone(&self.resource_refs),
            diagnostics: Arc::clone(&self.diagnostics),
            keyframes: Arc::clone(&self.keyframes),
            compiled_keyframes: Arc::clone(&self.compiled_keyframes),
            font_faces: Arc::clone(&self.font_faces),
            pending_templates: bound.pending_templates,
            adapter: Arc::clone(&self.adapter),
            registry: Arc::new(registry.clone()),
            shader_budget: self.shader_budget,
        })
    }

    /// Template contract IDs explicitly referenced by selectors that could not
    /// be bound yet because the contract is not registered.
    pub fn pending_template_contracts(&self) -> impl Iterator<Item = &str> {
        self.pending_templates.iter().map(Arc::as_ref)
    }

    /// The registry snapshot this binding was validated against.
    pub fn registry(&self) -> &PartRegistry {
        self.registry.as_ref()
    }

    pub fn file(&self) -> &str {
        &self.file
    }

    pub fn resource_refs(&self) -> &[StyleResourceRef] {
        &self.resource_refs
    }

    pub fn diagnostics(&self) -> &[StyleDiagnostic] {
        &self.diagnostics
    }

    pub fn keyframes(&self) -> &BTreeMap<String, KeyframesRule> {
        &self.keyframes
    }

    pub fn compiled_keyframes(&self) -> &BTreeMap<String, Vec<CompiledKeyframeTrack>> {
        &self.compiled_keyframes
    }

    pub fn has_runtime_animations(&self) -> bool {
        self.rules.iter().any(|rule| {
            [&rule.normal, &rule.important]
                .into_iter()
                .flat_map(|declarations| declarations.operations.iter())
                .any(|operation| {
                    matches!(
                        operation,
                        CompiledOp::Nana(NanaStyleOp::Motion(motion))
                            if !motion.animations.is_empty()
                    )
                })
        })
    }

    /// Whether both styles were expanded into the same operations. Meant for
    /// styles of the same sources, whose selectors therefore already agree:
    /// what may differ is host variables, host transformations, and the package
    /// a sheet belongs to, which only names where its resources were declared.
    pub fn same_operations(&self, other: &Self) -> bool {
        self.rules.len() == other.rules.len()
            && self.rules.iter().zip(other.rules.iter()).all(|(a, b)| {
                a.normal.same_operations(&b.normal) && a.important.same_operations(&b.important)
            })
            && self.compiled_keyframes == other.compiled_keyframes
    }

    /// Whether any compiled rule is guarded by NanaUI's `@container`.
    pub fn has_container_queries(&self) -> bool {
        self.groups
            .iter()
            .any(|group| group.conditions.container.is_some())
    }

    /// Every extent at which some `@container` condition starts or stops
    /// holding, ascending and starting at 0. Conditions are constant from one
    /// entry up to the next, so resolving a part at each of them covers every
    /// result a container's size can produce.
    pub fn container_breakpoints(&self) -> Vec<f32> {
        let mut points: Vec<f32> = self
            .groups
            .iter()
            .filter_map(|group| group.conditions.container.as_ref())
            .flat_map(|query| &query.intervals)
            .flat_map(|interval| [interval.lo, interval.hi])
            .filter(|extent| extent.is_finite() && *extent > 0.0)
            .chain([0.0])
            .collect();
        points.sort_by(f32::total_cmp);
        points.dedup();
        points
    }

    /// Names (without `data-`) of the states that rules for `contract` select
    /// on. Hosts track costly live states only for sheets that look at them.
    pub fn selected_states(&self, contract: &crate::ContractId) -> BTreeSet<&str> {
        let mut names = BTreeSet::new();
        for group in &self.groups {
            if &group.target.contract == contract {
                for selector in &group.selectors {
                    crate::selector::collect_states(&selector.selector, &mut names);
                }
            }
        }
        names
    }

    /// The [`StyleRevision`] of `contract` in `env`, for a host whose parts
    /// are all in `states`.
    pub fn revision(
        &self,
        contract: &crate::ContractId,
        env: &StyleResolveEnv,
        states: &BTreeMap<String, String>,
    ) -> StyleRevision {
        let selected = self.selected_states(contract);
        StyleRevision {
            conditions: self
                .groups
                .iter()
                .filter(|group| &group.target.contract == contract)
                .filter(|group| !group.conditions.is_empty())
                .map(|group| group.conditions.hold_in(env))
                .collect(),
            states: states
                .iter()
                .filter(|(name, _)| selected.contains(name.as_str()))
                .map(|(name, value)| (name.clone(), value.clone()))
                .collect(),
        }
    }

    pub fn font_faces(&self) -> &[FontFaceRule] {
        &self.font_faces
    }

    pub fn application_count(&self) -> usize {
        self.groups.len()
    }

    pub fn candidate_count(&self) -> usize {
        self.candidates.len()
    }

    pub const fn shader_budget(&self) -> ShaderBudget {
        self.shader_budget
    }

    /// All compiled NanaType operations with their owning public part.
    ///
    /// This is used by package-level validation and shader budgeting; runtime
    /// resolution still applies cascade, conditions, and host safety first.
    pub fn nana_declarations(&self) -> impl Iterator<Item = (&PartId, &NanaStyleOp)> {
        self.groups.iter().flat_map(|group| {
            group
                .operations
                .iter()
                .filter_map(|operation| match operation {
                    CompiledOp::Nana(op) => Some((&group.target, op)),
                    CompiledOp::Standard(_) => None,
                })
        })
    }

    /// All compiled standard operations with their owning public part, like
    /// [`Self::nana_declarations`].
    pub fn standard_declarations(&self) -> impl Iterator<Item = (&PartId, &StyleOp)> {
        self.groups.iter().flat_map(|group| {
            group
                .operations
                .iter()
                .filter_map(|operation| match operation {
                    CompiledOp::Standard(ops) => Some(ops),
                    CompiledOp::Nana(_) => None,
                })
                .flatten()
                .map(|op| (&group.target, op))
        })
    }

    /// Whether this compiled stylesheet contains at least one effective rule
    /// targeting `contract`. This is the CSS equivalent of declaring a Skin
    /// Kit component as provided: component contracts are globally known, but
    /// a skin only supplies the components its own stylesheet targets.
    pub fn has_rules_for_contract(&self, contract: &crate::ContractId) -> bool {
        self.groups.iter().any(|group| {
            &group.target.contract == contract
                && (!group.operations.is_empty() || !group.resources.is_empty())
        })
    }

    /// Whether any compiled rule targets `part`, including the shared
    /// template vocabulary used by unbound template part names.
    pub fn has_rules_for_part(&self, part: &PartId) -> bool {
        if self.index.contains_key(part) {
            return true;
        }
        if !part.contract.is_template() || part.contract.is_shared_template() {
            return false;
        }
        self.registry
            .shared_template_contract()
            .and_then(|shared| {
                self.index
                    .contains_key(&PartId::new(shared.clone(), part.name.clone()))
                    .then_some(())
            })
            .is_some()
    }

    /// Return the same compiled cascade with CSS decor layers suppressed.
    ///
    /// Candidate indexes and group boundaries are unchanged; only the
    /// `-nt-decor` operations are removed. This is used when a host disables
    /// foreground ornament rendering without reparsing or recompiling CSS.
    /// The stored compiled rules are updated too, so later registry rebinding
    /// cannot restore the suppressed operations.
    pub fn without_decor_overlays(&self) -> Self {
        self.without_nana_ops(|op| {
            matches!(
                op,
                NanaStyleOp::Decor(_) | NanaStyleOp::DecorSpec(_) | NanaStyleOp::ClearDecor
            )
        })
    }

    /// Transform every compiled semantic `-nt-decor: decor(...)` operation
    /// without reparsing CSS or disturbing candidate order. Hosts use this for
    /// presentation policies that keep ornament geometry but suppress paint.
    /// The transformation remains authoritative across registry rebinding.
    pub fn transform_decor_overlays(
        &self,
        mut transform: impl FnMut(&crate::op::DecorSpecStyle) -> crate::op::DecorSpecStyle,
    ) -> Self {
        let rules = self
            .rules
            .iter()
            .map(|rule| {
                let mut rule = rule.clone();
                for set in [&mut rule.normal, &mut rule.important] {
                    set.transform_nana_ops(|operation| {
                        if let NanaStyleOp::DecorSpec(spec) = operation {
                            *spec = transform(spec);
                        }
                    });
                }
                rule
            })
            .collect::<Vec<_>>();
        self.with_transformed_rules(rules)
    }

    /// Return the same compiled cascade with CSS shader layers suppressed,
    /// including in the stored rules used by later registry rebinding.
    pub fn without_shader_overlays(&self) -> Self {
        self.without_nana_ops(|op| matches!(op, NanaStyleOp::Shader(_)))
    }

    fn without_nana_ops(&self, remove: impl Fn(&NanaStyleOp) -> bool) -> Self {
        let rules = self
            .rules
            .iter()
            .map(|rule| {
                let mut rule = rule.clone();
                rule.normal.without_nana_ops(&remove);
                rule.important.without_nana_ops(&remove);
                rule
            })
            .collect::<Vec<_>>();
        self.with_transformed_rules(rules)
    }

    fn with_transformed_rules(&self, rules: Vec<CompiledRule>) -> Self {
        let rules: Arc<[CompiledRule]> = rules.into();
        let bound = bind_rules(
            &rules,
            self.registry.as_ref(),
            self.adapter.as_ref(),
            &self.file,
        );
        debug_assert!(
            !bound.diagnostics.iter().any(StyleDiagnostic::is_error),
            "host style transformations must preserve a valid binding: {:?}",
            bound.diagnostics
        );
        Self {
            rules,
            groups: bound.groups,
            candidates: bound.candidates,
            index: bound.index,
            pending_templates: bound.pending_templates,
            ..self.clone()
        }
    }

    fn shared_rule_compatible(
        &self,
        group: &CompiledRuleGroup,
        node: &crate::contract::PartNode,
    ) -> bool {
        shared_group_compatible(&self.registry, group, node)
    }

    /// Resolve one stable tree path. Repeatable parts remain unambiguous
    /// because each occurrence has a distinct child-index path.
    pub fn resolve_path(
        &self,
        tree: &PartTree,
        path: &[usize],
        env: &StyleResolveEnv,
    ) -> Result<Option<ResolvedPartStyle>, StyleDiagnostic> {
        let mut scratch = ResolveScratch::default();
        self.resolve_path_with_scratch(tree, path, env, &mut scratch)
    }

    /// Resolve using caller-owned scratch storage for hot paths.
    pub fn resolve_path_with_scratch(
        &self,
        tree: &PartTree,
        path: &[usize],
        env: &StyleResolveEnv,
        scratch: &mut ResolveScratch,
    ) -> Result<Option<ResolvedPartStyle>, StyleDiagnostic> {
        let Some(node) = tree.node_at(path) else {
            return Ok(None);
        };
        let mut style_ops: Vec<StyleOp> = Vec::new();
        let mut nana_ops: Vec<NanaStyleOp> = Vec::new();
        let mut nana_owners: Vec<((crate::contract::CapabilityGroup, bool), usize)> = Vec::new();
        let mut resolved_resources: Vec<StyleResourceRef> = Vec::new();
        let mut outline_touched = false;
        let shared_index =
            if node.part.contract.is_template() && !node.part.contract.is_shared_template() {
                self.registry
                    .shared_template_contract()
                    .map(|contract| PartId::new(contract.clone(), node.part.name.clone()))
                    .and_then(|part| self.index.get(&part))
                    .map(Vec::as_slice)
            } else {
                None
            };
        let indexes = [self.index.get(&node.part).map(Vec::as_slice), shared_index];
        if indexes.iter().any(Option::is_some) {
            scratch
                .best_match
                .resize(self.logical_group_count, usize::MAX);
            for indexes in indexes.into_iter().flatten() {
                for &candidate_index in indexes {
                    let group = &self.groups[self.candidates[candidate_index].group];
                    scratch.best_match[group.logical_group] = usize::MAX;
                }
            }
            for indexes in indexes.into_iter().flatten() {
                for &candidate_index in indexes {
                    let candidate = &self.candidates[candidate_index];
                    let group = &self.groups[candidate.group];
                    if !self.shared_rule_compatible(group, node) {
                        continue;
                    }
                    if !group.conditions.hold_in(env) {
                        continue;
                    }
                    let selected = &group.selectors[candidate.selector];
                    if !selector_matches(&selected.selector, tree, path, self.adapter.as_ref()) {
                        continue;
                    }
                    let current = scratch.best_match[group.logical_group];
                    if current == usize::MAX || self.candidates[current].key < candidate.key {
                        scratch.best_match[group.logical_group] = candidate_index;
                    }
                }
            }
            for indexes in indexes.into_iter().flatten() {
                for &candidate_index in indexes {
                    let candidate = &self.candidates[candidate_index];
                    let group = &self.groups[candidate.group];
                    if scratch.best_match[group.logical_group] != candidate_index {
                        continue;
                    }
                    for operation in group.operations.iter() {
                        match operation {
                            CompiledOp::Standard(ops) => {
                                outline_touched |= ops.iter().any(|op| {
                                    matches!(
                                        op,
                                        StyleOp::OutlineWidth(_)
                                            | StyleOp::OutlineStyle(_)
                                            | StyleOp::OutlineColor(_)
                                    )
                                });
                                style_ops.extend(ops.iter().cloned());
                            }
                            CompiledOp::Nana(op) => {
                                if let Some(family) = nana_property_family(op) {
                                    let same_winning_rule = nana_property_accumulates_in_rule(op)
                                        && nana_owners.iter().any(|(owner, owner_group)| {
                                            *owner == family && *owner_group == group.logical_group
                                        });
                                    if !same_winning_rule {
                                        nana_ops.retain(|existing| {
                                            nana_property_family(existing) != Some(family)
                                        });
                                    }
                                    if let Some((_, owner_group)) =
                                        nana_owners.iter_mut().find(|(owner, _)| *owner == family)
                                    {
                                        *owner_group = group.logical_group;
                                    } else {
                                        nana_owners.push((family, group.logical_group));
                                    }
                                }
                                nana_ops.push(op.clone());
                            }
                        }
                    }
                    for resource in group.resources.iter() {
                        push_unique_resource(&mut resolved_resources, resource);
                    }
                }
            }
        }
        let mut layout = LayoutStyle::default();
        nana_ui_css::apply_style_ops(&mut layout, &style_ops);
        let Some(contract) = self.registry.part(&node.part) else {
            return Ok(None);
        };
        if let Some(message) = final_safety_violation(&layout, contract, outline_touched) {
            return Err(StyleDiagnostic::error(
                self.file.clone(),
                StyleDiagnosticCode::SemanticSafety,
                Span::EMPTY,
                message,
            ));
        }
        Ok(Some(ResolvedPartStyle {
            part: node.part.clone(),
            style_ops,
            nana_ops,
            resource_refs: resolved_resources,
            layout,
        }))
    }
}

fn shared_group_compatible(
    registry: &PartRegistry,
    group: &CompiledRuleGroup,
    node: &crate::contract::PartNode,
) -> bool {
    let Some(shared_contract) = registry.shared_template_contract() else {
        return true;
    };
    if &group.target.contract != shared_contract || &node.part.contract == shared_contract {
        return true;
    }
    let Some(shared_part) = registry.part(&group.target) else {
        return false;
    };
    let Some(local_part) = registry.part(&node.part) else {
        return false;
    };
    shared_part.is_compatible_with(local_part)
}

fn merge_root_variables(sheet: &ParsedSheet, host_variables: VarScope, theme: &str) -> VarScope {
    let mut merged = VarScope::with_parent(Arc::new(host_variables));
    let parsed_root = sheet.root_var_scope(theme);
    for (name, value) in parsed_root.local_entries() {
        merged.set(name.to_owned(), value.to_vec());
    }
    merged
}

fn compile_keyframe_tracks(
    file: &Arc<str>,
    keyframes: &BTreeMap<String, KeyframesRule>,
    variables: &VarScope,
    context: &CompileContext,
    diagnostics: &mut Vec<StyleDiagnostic>,
) -> BTreeMap<String, Vec<CompiledKeyframeTrack>> {
    let mut compiled = BTreeMap::new();
    for (name, rule) in keyframes {
        let mut by_offset: BTreeMap<u32, (f32, Vec<Declaration>)> = BTreeMap::new();
        for block in &rule.blocks {
            for stop in &block.stops {
                let offset = stop.as_progress();
                let key = (offset * 10_000.0).round() as u32;
                let entry = by_offset.entry(key).or_insert_with(|| (offset, Vec::new()));
                entry.1.extend(block.declarations.iter().cloned());
            }
        }
        let mut tracks: BTreeMap<AnimatableProperty, Vec<CompiledKeyframe>> = BTreeMap::new();
        for (offset, declarations) in by_offset.into_values() {
            let mut easing = None;
            let mut declarations_at_stop = Vec::new();
            for declaration in declarations {
                if declaration.name.starts_with("--") {
                    continue;
                }
                if declaration
                    .name
                    .eq_ignore_ascii_case("animation-timing-function")
                {
                    if let Some(MotionCurve::Easing(value)) =
                        nana_ui_css::parse_timing_function(&declaration.value)
                    {
                        easing = Some(value);
                    }
                    continue;
                }
                declarations_at_stop.push(declaration);
            }
            if declarations_at_stop.is_empty() {
                continue;
            }
            let mut css_diagnostics = Vec::new();
            let CompiledDecls { ops, .. } = compile_declarations(
                &declarations_at_stop,
                variables,
                None,
                context,
                &mut css_diagnostics,
            );
            diagnostics.extend(
                css_diagnostics
                    .into_iter()
                    .map(|diagnostic| StyleDiagnostic::from_css(file, diagnostic)),
            );
            for (property, value) in extract_keyframe_values(&ops) {
                tracks.entry(property).or_default().push(CompiledKeyframe {
                    offset,
                    value,
                    easing,
                });
            }
        }
        compiled.insert(
            name.clone(),
            tracks
                .into_iter()
                .map(|(property, stops)| CompiledKeyframeTrack { property, stops })
                .collect(),
        );
    }
    compiled
}

fn extract_keyframe_values(ops: &[StyleOp]) -> Vec<(AnimatableProperty, MotionValue)> {
    use AnimatableProperty as P;
    let mut values: BTreeMap<AnimatableProperty, MotionValue> = BTreeMap::new();
    let mut has_3d_or_unsupported = false;
    for op in ops {
        match op {
            StyleOp::Transform3d(Some(_)) => {
                has_3d_or_unsupported = true;
                values.remove(&P::Transform);
            }
            StyleOp::Opacity(Some(value)) => {
                values.insert(P::Opacity, MotionValue::Scalar(*value));
            }
            StyleOp::Transform(value) if !has_3d_or_unsupported => {
                values.insert(
                    P::Transform,
                    MotionValue::Transform(value.unwrap_or_default()),
                );
            }
            StyleOp::Background(value) => {
                values.insert(
                    P::Background,
                    MotionValue::Color(
                        value
                            .as_ref()
                            .map_or([0.0, 0.0, 0.0, 0.0], |color| color.to_srgb()),
                    ),
                );
            }
            StyleOp::Color(Some(value)) => {
                values.insert(P::Color, MotionValue::Color(value.to_srgb()));
            }
            StyleOp::Filter(value) => {
                values.insert(
                    P::Filter,
                    MotionValue::Filter(FilterValue::from(value.unwrap_or_default())),
                );
            }
            StyleOp::Width(Some(LengthSpec::Px(value))) => {
                values.insert(P::Width, MotionValue::Scalar(*value));
            }
            StyleOp::Height(Some(LengthSpec::Px(value))) => {
                values.insert(P::Height, MotionValue::Scalar(*value));
            }
            StyleOp::Padding(Some(LengthSpec::Px(value))) => {
                values.insert(P::Padding, MotionValue::Scalar(*value));
            }
            StyleOp::Margin(Some(LengthSpec::Px(value))) => {
                values.insert(P::Margin, MotionValue::Scalar(*value));
            }
            _ => {}
        }
    }
    values.retain(|property, value| {
        let kind = match value {
            MotionValue::Scalar(_) => MotionValueKind::Scalar,
            MotionValue::Color(_) => MotionValueKind::Color,
            MotionValue::Transform(_) => MotionValueKind::Transform,
            MotionValue::Filter(_) => MotionValueKind::Filter,
            MotionValue::Discrete(_) => MotionValueKind::Discrete,
            MotionValue::Clip(_) => MotionValueKind::Discrete,
        };
        property.stylesheet_track_value() == Some(kind)
    });
    values.into_iter().collect()
}

fn bind_rules(
    rules: &[CompiledRule],
    registry: &PartRegistry,
    adapter: &dyn PartSelectorAdapter,
    file: &Arc<str>,
) -> BoundStyle {
    let mut bound = BoundStyle::default();
    for rule in rules {
        let mut targets: BTreeMap<PartId, Vec<usize>> = BTreeMap::new();
        for (selector_index, selector) in rule.selectors.iter().enumerate() {
            match validate_selector(&selector.selector, registry, adapter, file) {
                Ok(SelectorBinding::Bound(target)) => {
                    targets.entry(target).or_default().push(selector_index);
                }
                Ok(SelectorBinding::PendingTemplate(template_ids)) => {
                    bound.pending_templates.extend(template_ids);
                }
                Err(mut errors) => bound.diagnostics.append(&mut errors),
            }
        }
        for (target, selector_indexes) in targets {
            let Some(contract) = registry.part(&target) else {
                bound.diagnostics.push(StyleDiagnostic::error(
                    file.clone(),
                    StyleDiagnosticCode::InvalidPart,
                    Span::EMPTY,
                    format!(
                        "contract `{}` has no public part `{}`",
                        target.contract, target.name
                    ),
                ));
                continue;
            };
            for (important, set) in [(false, &rule.normal), (true, &rule.important)] {
                if set.is_empty() {
                    continue;
                }
                validate_declaration_set(set, contract, file, &mut bound.diagnostics);
                let group_index = bound.groups.len();
                let mut group_selectors = Vec::with_capacity(selector_indexes.len());
                for (local_index, &selector_index) in selector_indexes.iter().enumerate() {
                    let selector = &rule.selectors[selector_index];
                    bound.candidates.push(CompiledCandidate {
                        group: group_index,
                        selector: local_index,
                        key: CascadeKey::new(
                            rule.layer,
                            important,
                            selector.specificity,
                            rule.source_order,
                        ),
                    });
                    group_selectors.push(CompiledSelector {
                        selector: selector.selector.clone(),
                        specificity: selector.specificity,
                    });
                }
                bound.groups.push(CompiledRuleGroup {
                    target: target.clone(),
                    logical_group: rule.rule_index * 2 + usize::from(important),
                    selectors: group_selectors,
                    conditions: Arc::clone(&rule.conditions),
                    operations: Arc::clone(&set.operations),
                    resources: Arc::clone(&set.resources),
                });
            }
        }
    }
    bound.index = build_candidate_index(&bound.candidates, &bound.groups);
    bound
}

fn validate_declaration_set(
    set: &CompiledDeclarationSet,
    contract: &PartContract,
    file: &Arc<str>,
    diagnostics: &mut Vec<StyleDiagnostic>,
) {
    if let Some(standard_ops) = set.operations.iter().find_map(|operation| match operation {
        CompiledOp::Standard(ops) => Some(ops.as_slice()),
        CompiledOp::Nana(_) => None,
    }) && let Some(violation) = typed_safety_violation(standard_ops, contract)
    {
        diagnostics.push(StyleDiagnostic::error(
            file.clone(),
            StyleDiagnosticCode::SemanticSafety,
            set.safety_span(violation.property),
            violation.message,
        ));
    }
    for gate in set.nana_gates.iter() {
        let CompiledOp::Nana(op) = &set.operations[gate.operation_index] else {
            continue;
        };
        let capability = op.capability_group();
        if !contract.supports(capability) {
            diagnostics.push(StyleDiagnostic::error(
                file.clone(),
                StyleDiagnosticCode::CapabilityDenied,
                gate.span,
                format!(
                    "`{}` requires capability `CapabilityGroup::{capability:?}`, which part `{}` does not support",
                    gate.property, contract.id
                ),
            ));
            continue;
        }
        if let NanaStyleOp::Shader(shader) = op
            && !contract.supports_shader_layer(shader.target)
        {
            diagnostics.push(StyleDiagnostic::error(
                file.clone(),
                StyleDiagnosticCode::CapabilityDenied,
                gate.span,
                format!(
                    "shader layer `{}` is not granted to part `{}`",
                    shader.target.as_str(),
                    contract.id
                ),
            ));
        }
    }
}

fn compile_declaration_set(
    file: &Arc<str>,
    declarations: &[Declaration],
    parsers: &PropertyParserRegistry,
    root_vars: &VarScope,
    compile_context: &CompileContext,
    map: &SourceMap,
) -> (CompiledDeclarationSet, Vec<StyleDiagnostic>) {
    let mut diagnostics = Vec::new();
    let mut property_spans = Vec::with_capacity(declarations.len());
    for declaration in declarations {
        property_spans.push((normalize_property_name(&declaration.name), declaration.span));
    }
    let mut standard = Vec::<(usize, Declaration, Vec<ComponentValue>)>::new();
    let mut standard_only = Vec::<Declaration>::new();
    let mut standard_motion = BTreeMap::<usize, Declaration>::new();
    for (position, declaration) in declarations.iter().enumerate() {
        if declaration.name.starts_with("-nt-") {
            continue;
        }
        let normalized = normalize_property_name(&declaration.name);
        let mut ignored = Vec::new();
        let expanded = expand_vars(
            &declaration.value,
            root_vars,
            compile_context.preserve_nana_tokens,
            &mut ignored,
        )
        .unwrap_or_else(|_| declaration.value.clone());
        if is_standard_motion_property(&normalized) {
            standard_motion.insert(position, declaration.clone());
        } else {
            standard_only.push(declaration.clone());
            standard.push((position, declaration.clone(), expanded));
        }
    }

    let mut standard_style_ops = Vec::new();
    let first_standard_position = standard.first().map(|(position, _, _)| *position);

    if !standard_only.is_empty() {
        let mut raw_diags = Vec::new();
        let CompiledDecls {
            ops,
            transitions,
            animations,
            custom_props: _,
        } = compile_declarations(
            &standard_only,
            root_vars,
            None,
            compile_context,
            &mut raw_diags,
        );
        diagnostics.extend(
            raw_diags
                .into_iter()
                .map(|diagnostic| StyleDiagnostic::from_css(file, diagnostic)),
        );
        standard_style_ops = ops;
        debug_assert!(transitions.is_empty() && animations.is_empty());
    }

    let mut resources = Vec::new();
    for (_, declaration, expanded) in &standard {
        let normalized = normalize_property_name(&declaration.name);
        let role = resource_role_for_property(&normalized);
        collect_url_resources(
            file,
            expanded,
            StyleResourceKind::Image,
            role,
            &normalized,
            &mut resources,
            &mut diagnostics,
        );
    }

    let mut custom_at =
        BTreeMap::<usize, (NanaStyleOp, Arc<str>, Span, Vec<StyleResourceRef>)>::new();
    for (position, declaration) in declarations.iter().enumerate() {
        if !declaration.name.starts_with("-nt-") {
            continue;
        }
        let Some(parser) = parsers.parser(&declaration.name) else {
            diagnostics.push(StyleDiagnostic::error(
                file.clone(),
                StyleDiagnosticCode::InvalidProperty,
                declaration.name_span,
                format!(
                    "unknown NanaType property `{}`; register it in PropertyParserRegistry",
                    declaration.name
                ),
            ));
            continue;
        };
        let mut raw_diags = Vec::new();
        let expanded = match expand_vars(
            &declaration.value,
            root_vars,
            compile_context.preserve_nana_tokens,
            &mut raw_diags,
        ) {
            Ok(expanded) => expanded,
            Err(_) => {
                diagnostics.extend(
                    raw_diags
                        .into_iter()
                        .map(|diagnostic| StyleDiagnostic::from_css(file, diagnostic)),
                );
                continue;
            }
        };
        diagnostics.extend(
            raw_diags
                .into_iter()
                .map(|diagnostic| StyleDiagnostic::from_css(file, diagnostic)),
        );
        let context = PropertyParseContext {
            property: &declaration.name,
            file,
            declaration_span: declaration.span,
            name_span: declaration.name_span,
            value_span: declaration.value_span,
        };
        match parser.parse(&context, &expanded) {
            Ok(parsed) => {
                let mut parsed_resources = Vec::new();
                for resource in parsed.resources {
                    if let Err(message) = resource.validate() {
                        diagnostics.push(StyleDiagnostic::error(
                            file.clone(),
                            StyleDiagnosticCode::Resource,
                            resource.span,
                            message,
                        ));
                    } else {
                        push_unique_resource(&mut parsed_resources, &resource);
                    }
                }
                custom_at.insert(
                    position,
                    (
                        parsed.op,
                        Arc::from(declaration.name.as_str()),
                        declaration.span,
                        parsed_resources,
                    ),
                );
            }
            Err(error) => diagnostics.push(StyleDiagnostic::error(
                file.clone(),
                error.code,
                error.span,
                error.message,
            )),
        }
    }

    let mut motion_ops = BTreeMap::<usize, NanaStyleOp>::new();
    let mut motion_chunk = Vec::new();
    let mut motion_chunk_end = None;
    for position in 0..declarations.len() {
        if let Some(declaration) = standard_motion.remove(&position) {
            motion_chunk.push(declaration);
            motion_chunk_end = Some(position);
        } else if !motion_chunk.is_empty() {
            flush_motion_chunk(
                file,
                &mut motion_chunk,
                motion_chunk_end.take(),
                &mut motion_ops,
                root_vars,
                compile_context,
                &mut diagnostics,
            );
        }
    }
    if !motion_chunk.is_empty() {
        flush_motion_chunk(
            file,
            &mut motion_chunk,
            motion_chunk_end,
            &mut motion_ops,
            root_vars,
            compile_context,
            &mut diagnostics,
        );
    }

    let mut operations = Vec::new();
    let mut nana_gates = Vec::new();
    let mut standard_style_ops = Some(standard_style_ops);
    for position in 0..declarations.len() {
        if first_standard_position == Some(position)
            && let Some(ops) = standard_style_ops.take()
            && !ops.is_empty()
        {
            operations.push(CompiledOp::Standard(ops));
        }
        if let Some((op, property, span, parsed_resources)) = custom_at.remove(&position) {
            for resource in parsed_resources {
                push_unique_resource(&mut resources, &resource);
            }
            let operation_index = operations.len();
            operations.push(CompiledOp::Nana(op));
            nana_gates.push(NanaOperationGate {
                operation_index,
                property,
                span,
            });
        }
        if let Some(op) = motion_ops.remove(&position) {
            operations.push(CompiledOp::Nana(op));
        }
    }
    for resource in &mut resources {
        map.remap_resource(resource);
    }
    let op_count = operations
        .iter()
        .map(|operation| match operation {
            CompiledOp::Standard(ops) => ops.len(),
            CompiledOp::Nana(_) => 1,
        })
        .sum();

    (
        CompiledDeclarationSet {
            operations: operations.into(),
            resources: resources.into(),
            property_spans: property_spans.into(),
            nana_gates: nana_gates.into(),
            op_count,
        },
        diagnostics,
    )
}

fn is_standard_motion_property(property: &str) -> bool {
    property == "transition"
        || property.starts_with("transition-")
        || property == "animation"
        || property.starts_with("animation-")
}

fn nana_property_family(op: &NanaStyleOp) -> Option<(crate::contract::CapabilityGroup, bool)> {
    match op {
        NanaStyleOp::Motion(motion) if motion.preset.is_some() => {
            Some((crate::contract::CapabilityGroup::Motion, true))
        }
        // NanaUI's compiled transition/animation fragments are ordered
        // operations, not one merged custom property. Keep each fragment so
        // transition, animation, and `-nt-motion` can coexist in source order.
        NanaStyleOp::Motion(_) => None,
        other => Some((other.capability_group(), false)),
    }
}

fn nana_property_accumulates_in_rule(op: &NanaStyleOp) -> bool {
    matches!(
        op,
        NanaStyleOp::Decor(_)
            | NanaStyleOp::DecorSpec(_)
            | NanaStyleOp::ClearDecor
            | NanaStyleOp::Shader(_)
    )
}

fn flush_motion_chunk(
    file: &Arc<str>,
    declarations: &mut Vec<Declaration>,
    end_position: Option<usize>,
    out: &mut BTreeMap<usize, NanaStyleOp>,
    root_vars: &VarScope,
    compile_context: &CompileContext,
    diagnostics: &mut Vec<StyleDiagnostic>,
) {
    let Some(end_position) = end_position else {
        declarations.clear();
        return;
    };
    let mut raw_diags = Vec::new();
    let CompiledDecls {
        ops: _,
        transitions,
        animations,
        custom_props: _,
    } = compile_declarations(
        declarations,
        root_vars,
        None,
        compile_context,
        &mut raw_diags,
    );
    diagnostics.extend(
        raw_diags
            .into_iter()
            .map(|diagnostic| StyleDiagnostic::from_css(file, diagnostic)),
    );
    declarations.clear();
    if !transitions.is_empty() || !animations.is_empty() {
        out.insert(
            end_position,
            NanaStyleOp::Motion(MotionStyle {
                transitions,
                animations,
                ..MotionStyle::default()
            }),
        );
    }
}

struct SafetyViolation {
    property: &'static str,
    message: String,
}

fn typed_safety_violation(ops: &[StyleOp], contract: &PartContract) -> Option<SafetyViolation> {
    for (variant, property, label) in [
        (
            matches_pointer_events as fn(&StyleOp) -> bool,
            "pointer-events",
            "pointer-event policy",
        ),
        (matches_hit_test, "hit-test", "native hit testing"),
        (matches_cursor, "cursor", "cursor policy"),
        (matches_user_select, "user-select", "input selection"),
        (matches_inert, "interactivity", "focus and activation"),
    ] {
        if ops.iter().any(variant) {
            return Some(SafetyViolation {
                property,
                message: format!(
                    "`{property}` changes host-owned {label} on `{}`",
                    contract.id
                ),
            });
        }
    }

    let protected = !contract.safety.hideable
        || contract.safety.content
        || contract.safety.interactive
        || contract.safety.protected_region;
    if !protected {
        return None;
    }

    for op in ops {
        match op {
            StyleOp::Hidden(true) | StyleOp::Display(Some(DisplaySpec::None)) => {
                return Some(SafetyViolation {
                    property: "display",
                    message: format!(
                        "protected part `{}` cannot be hidden with `display`",
                        contract.id
                    ),
                });
            }
            StyleOp::Visibility(Some(VisibilitySpec::Hidden)) => {
                return Some(SafetyViolation {
                    property: "visibility",
                    message: format!(
                        "protected part `{}` cannot be hidden with `visibility`",
                        contract.id
                    ),
                });
            }
            StyleOp::Opacity(Some(opacity)) if !opacity.is_finite() || *opacity <= f32::EPSILON => {
                return Some(SafetyViolation {
                    property: "opacity",
                    message: format!(
                        "protected part `{}` cannot have zero effective opacity",
                        contract.id
                    ),
                });
            }
            StyleOp::OutlineWidth(width) if !width.is_finite() || *width <= f32::EPSILON => {
                return Some(SafetyViolation {
                    property: "outline",
                    message: format!(
                        "protected part `{}` cannot declare a zero-width outline",
                        contract.id
                    ),
                });
            }
            StyleOp::OutlineStyle(nana_ui_core::OutlineStyle::None) => {
                return Some(SafetyViolation {
                    property: "outline",
                    message: format!(
                        "protected part `{}` cannot explicitly remove its outline",
                        contract.id
                    ),
                });
            }
            StyleOp::OutlineColor(Some(color)) if paint_color_is_transparent(*color) => {
                return Some(SafetyViolation {
                    property: "outline",
                    message: format!(
                        "protected part `{}` cannot use a transparent outline color",
                        contract.id
                    ),
                });
            }
            StyleOp::Color(Some(color))
                if contract.safety.content && paint_color_is_transparent(*color) =>
            {
                return Some(SafetyViolation {
                    property: "color",
                    message: format!(
                        "content part `{}` cannot use a fully transparent text color",
                        contract.id
                    ),
                });
            }
            StyleOp::ClipPath(Some(_)) | StyleOp::Mask(Some(_)) => {
                return Some(SafetyViolation {
                    property: "clip-path",
                    message: format!(
                        "protected part `{}` cannot be masked or clipped by CSS",
                        contract.id
                    ),
                });
            }
            StyleOp::Transform(Some(transform))
                if transform.a * transform.d - transform.b * transform.c <= f32::EPSILON =>
            {
                return Some(SafetyViolation {
                    property: "transform",
                    message: format!(
                        "protected part `{}` cannot collapse with a singular transform",
                        contract.id
                    ),
                });
            }
            StyleOp::Transform3d(Some(_)) => {
                return Some(SafetyViolation {
                    property: "transform",
                    message: format!("protected part `{}` cannot use 3D transforms", contract.id),
                });
            }
            StyleOp::Filter(Some(filter))
                if !filter.brightness.is_finite()
                    || filter.brightness <= f32::EPSILON
                    || !filter.opacity.is_finite()
                    || filter.opacity <= f32::EPSILON =>
            {
                return Some(SafetyViolation {
                    property: "filter",
                    message: format!(
                        "protected part `{}` cannot erase itself with a zero filter",
                        contract.id
                    ),
                });
            }
            StyleOp::Width(Some(length)) | StyleOp::Height(Some(length))
                if length_erases_axis(*length) =>
            {
                return Some(SafetyViolation {
                    property: "width",
                    message: format!(
                        "protected part `{}` cannot be given zero width or height",
                        contract.id
                    ),
                });
            }
            StyleOp::MaxWidth(Some(length)) | StyleOp::MaxHeight(Some(length))
                if length_erases_axis(*length) =>
            {
                return Some(SafetyViolation {
                    property: "max-width",
                    message: format!(
                        "protected part `{}` cannot cap its width or height at zero",
                        contract.id
                    ),
                });
            }
            StyleOp::OverflowX(overflow) | StyleOp::OverflowY(overflow)
                if *overflow != nana_ui_core::OverflowSpec::Visible =>
            {
                return Some(SafetyViolation {
                    property: "overflow",
                    message: format!(
                        "protected part `{}` cannot clip or scroll its host-owned content",
                        contract.id
                    ),
                });
            }
            StyleOp::FontSize(Some(size))
                if contract.safety.content && (!size.is_finite() || *size <= f32::EPSILON) =>
            {
                return Some(SafetyViolation {
                    property: "font-size",
                    message: format!(
                        "content part `{}` cannot collapse text with zero font size",
                        contract.id
                    ),
                });
            }
            StyleOp::LineHeight(Some(
                nana_ui_core::LineHeightSpec::Relative(value)
                | nana_ui_core::LineHeightSpec::Absolute(value),
            )) if contract.safety.content && (!value.is_finite() || *value <= f32::EPSILON) => {
                return Some(SafetyViolation {
                    property: "line-height",
                    message: format!(
                        "content part `{}` cannot collapse text with zero line height",
                        contract.id
                    ),
                });
            }
            _ => {}
        }
    }
    None
}

fn final_safety_violation(
    layout: &LayoutStyle,
    contract: &PartContract,
    outline_touched: bool,
) -> Option<String> {
    if layout.pointer_events.is_some()
        || layout.hit_test.is_some()
        || layout.cursor.is_some()
        || layout.user_select.is_some()
        || layout.inert
    {
        return Some(format!(
            "resolved protected part `{}` changed host interaction behavior",
            contract.id
        ));
    }
    let protected = !contract.safety.hideable
        || contract.safety.content
        || contract.safety.interactive
        || contract.safety.protected_region;
    if !protected {
        return None;
    }
    if layout.hidden || layout.display == Some(DisplaySpec::None) {
        return Some(format!(
            "resolved protected part `{}` is hidden by the final cascade",
            contract.id
        ));
    }
    if layout.paint.visibility == Some(VisibilitySpec::Hidden) {
        return Some(format!(
            "resolved protected part `{}` is invisible by the final cascade",
            contract.id
        ));
    }
    if layout
        .opacity
        .is_some_and(|opacity| !opacity.is_finite() || opacity <= f32::EPSILON)
    {
        return Some(format!(
            "resolved protected part `{}` has zero opacity in the final cascade",
            contract.id
        ));
    }
    if layout.overflow_x != nana_ui_core::OverflowSpec::Visible
        || layout.overflow_y != nana_ui_core::OverflowSpec::Visible
    {
        return Some(format!(
            "resolved protected part `{}` clips or scrolls host-owned content",
            contract.id
        ));
    }
    if contract.safety.content
        && layout
            .font_size
            .is_some_and(|size| !size.is_finite() || size <= f32::EPSILON)
    {
        return Some(format!(
            "resolved content part `{}` has zero font size",
            contract.id
        ));
    }
    if contract.safety.content
        && layout.line_height.is_some_and(|line| match line {
            nana_ui_core::LineHeightSpec::Relative(value)
            | nana_ui_core::LineHeightSpec::Absolute(value) => {
                !value.is_finite() || value <= f32::EPSILON
            }
        })
    {
        return Some(format!(
            "resolved content part `{}` has zero line height",
            contract.id
        ));
    }
    if contract.safety.content
        && layout
            .paint_colors
            .color
            .is_some_and(paint_color_is_transparent)
    {
        return Some(format!(
            "resolved content part `{}` has a transparent text color",
            contract.id
        ));
    }
    if layout.paint.clip_path.is_some() || layout.paint.mask.is_some() {
        return Some(format!(
            "resolved protected part `{}` is masked or clipped by the final cascade",
            contract.id
        ));
    }
    if layout.paint.filter.is_some() {
        return Some(format!(
            "resolved protected part `{}` uses a filter in the final cascade",
            contract.id
        ));
    }
    if layout.transforms.transform.is_some_and(|transform| {
        transform.a * transform.d - transform.b * transform.c <= f32::EPSILON
    }) || layout.transforms.transform_3d.is_some()
    {
        return Some(format!(
            "resolved protected part `{}` collapses with a transform",
            contract.id
        ));
    }
    if layout
        .width
        .into_iter()
        .chain(layout.height)
        .chain(layout.max_width)
        .chain(layout.max_height)
        .any(length_erases_axis)
    {
        return Some(format!(
            "resolved protected part `{}` has zero width or height",
            contract.id
        ));
    }
    if outline_touched {
        let invisible_color = layout
            .paint_colors
            .outline
            .is_some_and(paint_color_is_transparent);
        if !layout.paint.outline.is_active() || invisible_color {
            return Some(format!(
                "resolved protected part `{}` has no visible outline after cascade",
                contract.id
            ));
        }
    }
    None
}

fn matches_pointer_events(op: &StyleOp) -> bool {
    matches!(op, StyleOp::PointerEvents(_))
}

fn matches_hit_test(op: &StyleOp) -> bool {
    matches!(op, StyleOp::HitTest(_))
}

fn matches_cursor(op: &StyleOp) -> bool {
    matches!(op, StyleOp::Cursor(_))
}

fn matches_user_select(op: &StyleOp) -> bool {
    matches!(op, StyleOp::UserSelect(_))
}

fn matches_inert(op: &StyleOp) -> bool {
    matches!(op, StyleOp::Inert(_))
}

fn paint_color_is_transparent(color: PaintColor) -> bool {
    let rgba = color.to_srgb();
    !rgba[3].is_finite() || rgba[3] <= f32::EPSILON
}

fn length_erases_axis(length: nana_ui_core::LengthSpec) -> bool {
    use nana_ui_core::LengthSpec;
    match length {
        LengthSpec::Px(value)
        | LengthSpec::Percent(value)
        | LengthSpec::Em(value)
        | LengthSpec::Rem(value)
        | LengthSpec::Viewport { value, .. } => !value.is_finite() || value <= f32::EPSILON,
        LengthSpec::PercentOffset { offset_q7, percent } => {
            offset_q7 == 0 && (!percent.is_finite() || percent <= f32::EPSILON)
        }
        LengthSpec::Calc(_) => true,
        LengthSpec::Fill
        | LengthSpec::Shrink
        | LengthSpec::Auto
        | LengthSpec::MinContent
        | LengthSpec::MaxContent
        | LengthSpec::FitContent => false,
    }
}

fn resource_role_for_property(property: &str) -> StyleResourceRole {
    if property.starts_with("background") {
        StyleResourceRole::BackgroundImage
    } else if property.starts_with("border-image") {
        StyleResourceRole::BorderImage
    } else if property == "mask-image" || property == "-webkit-mask-image" {
        StyleResourceRole::MaskImage
    } else {
        StyleResourceRole::Other
    }
}

fn collect_url_resources(
    file: &Arc<str>,
    values: &[ComponentValue],
    kind: StyleResourceKind,
    role: StyleResourceRole,
    property: &str,
    out: &mut Vec<StyleResourceRef>,
    diagnostics: &mut Vec<StyleDiagnostic>,
) {
    for value in values {
        if let Some(url) = value.as_url() {
            match StyleResourceRef::new(file.clone(), kind, role, url, property, value.span()) {
                Ok(resource) => push_unique_resource(out, &resource),
                Err(message) => diagnostics.push(StyleDiagnostic::error(
                    file.clone(),
                    StyleDiagnosticCode::Resource,
                    value.span(),
                    message,
                )),
            }
            continue;
        }
        match value {
            ComponentValue::Function { args, .. } => {
                collect_url_resources(file, args, kind, role, property, out, diagnostics);
            }
            ComponentValue::SimpleBlock { values, .. } => {
                collect_url_resources(file, values, kind, role, property, out, diagnostics);
            }
            ComponentValue::Token(_) => {}
        }
    }
}

fn push_unique_resource(resources: &mut Vec<StyleResourceRef>, resource: &StyleResourceRef) {
    if !resources.iter().any(|existing| {
        existing.kind == resource.kind
            && existing.file == resource.file
            && existing.role == resource.role
            && existing.path == resource.path
    }) {
        resources.push(resource.clone());
    }
}

fn build_candidate_index(
    candidates: &[CompiledCandidate],
    groups: &[CompiledRuleGroup],
) -> BTreeMap<PartId, Vec<usize>> {
    let mut index = BTreeMap::<PartId, Vec<usize>>::new();
    for (candidate_index, candidate) in candidates.iter().enumerate() {
        let target = &groups[candidate.group].target;
        index
            .entry(target.clone())
            .or_default()
            .push(candidate_index);
    }
    for indexes in index.values_mut() {
        indexes.sort_by_key(|index| candidates[*index].key);
        indexes.dedup();
    }
    index
}

fn selector_targets_document_root(selector: &nana_ui_css::ComplexSelector) -> bool {
    if !selector.rest.is_empty() {
        return false;
    }
    let compound = &selector.head;
    if compound.pseudo_element.is_some()
        || compound.id.is_some()
        || !compound.extra_ids.is_empty()
        || !compound.classes.is_empty()
    {
        return false;
    }
    if let Some(type_selector) = &compound.type_sel {
        match type_selector {
            nana_ui_css::TypeSelector::Universal => {}
            nana_ui_css::TypeSelector::Tag(tag)
                if tag.eq_ignore_ascii_case("html") || tag.eq_ignore_ascii_case("body") => {}
            _ => return false,
        }
    }
    if compound
        .pseudos
        .iter()
        .any(|pseudo| !matches!(pseudo, nana_ui_css::PseudoClass::Root))
    {
        return false;
    }
    for attr in &compound.attrs {
        if !attr.name.eq_ignore_ascii_case("data-theme") {
            return false;
        }
        if let Some(operator) = attr.op
            && (operator != nana_ui_css::AttrOperator::Equals || attr.value.is_none())
        {
            return false;
        }
    }
    !compound.is_empty()
}

fn container_matches(query: &ContainerQuery, env: &StyleResolveEnv) -> bool {
    let supports_axis = |context: &ContainerContext| match query.axis {
        nana_ui_css::ContainerAxis::Inline | nana_ui_css::ContainerAxis::Width => {
            context.container_type != ContainerType::Normal
        }
        nana_ui_css::ContainerAxis::Block | nana_ui_css::ContainerAxis::Height => {
            context.container_type == ContainerType::Size
        }
    };
    let mut contexts = env
        .container
        .iter()
        .chain(env.container_ancestors.iter())
        .filter(|context| supports_axis(context));
    let context = match query.name.as_deref() {
        Some(name) => contexts.find(|context| context.name.as_deref() == Some(name)),
        None => contexts.next(),
    };
    let Some(context) = context else {
        return false;
    };
    let extent = match query.axis {
        nana_ui_css::ContainerAxis::Width | nana_ui_css::ContainerAxis::Inline => context.width,
        nana_ui_css::ContainerAxis::Height | nana_ui_css::ContainerAxis::Block => context.height,
    };
    extent.is_finite() && query.holds_at(extent)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contract::{ContractId, PartNode};

    #[test]
    fn standard_properties_flow_to_nanaui_without_local_family_gating() {
        let registry = PartRegistry::builtin();
        CompiledSkinStyle::compile(
            "standard.css",
            r#"nana-card[part="surface"] { font-size: 18px; }"#,
            &registry,
            &PropertyParserRegistry::builtin(),
            StyleCompileOptions::default(),
        )
        .expect("standard typography must flow through NanaUI");

        let errors = CompiledSkinStyle::compile(
            "unknown.css",
            r#"nana-card[part="surface"] { definitely-not-css: 1; }"#,
            &registry,
            &PropertyParserRegistry::builtin(),
            StyleCompileOptions::default(),
        )
        .unwrap_err();
        assert!(errors.iter().any(|error| {
            matches!(
                error.code,
                StyleDiagnosticCode::Css(nana_ui_css::DiagCode::UnknownProperty)
            )
        }));
    }

    #[test]
    fn template_contract_identity_keeps_registered_contracts_distinct() {
        let first = ContractId::template("pkg/one", 1).unwrap();
        let second = ContractId::template("pkg/two", 1).unwrap();
        assert_ne!(first, second);
        assert_eq!(first.tag, second.tag);
        assert_ne!(first.identity, second.identity);
    }

    #[test]
    fn per_part_candidate_index_is_combined_and_pre_sorted() {
        let registry = PartRegistry::builtin();
        let style = CompiledSkinStyle::compile(
            "index.css",
            r#"
            nana-card[part="surface"] { width: 10px; }
            nana-card[data-variant="accent"][part="surface"] { width: 20px; }
            nana-card[part="surface"] { height: 30px !important; }
            "#,
            &registry,
            &PropertyParserRegistry::builtin(),
            StyleCompileOptions::default(),
        )
        .unwrap();
        let contract = registry.contract_id_by_tag("nana-card").unwrap();
        let part = contract.part("surface");
        let indexes = style.index.get(&part).expect("surface candidate index");
        assert_eq!(indexes.len(), 3);
        assert!(
            indexes
                .windows(2)
                .all(|pair| { style.candidates[pair[0]].key <= style.candidates[pair[1]].key })
        );
    }

    #[test]
    fn high_rule_count_same_part_matching_is_linear_and_applies_each_group_once() {
        let registry = PartRegistry::builtin();
        let mut css = String::new();
        for index in 0..256 {
            css.push_str(&format!(
                "nana-card[data-variant=\"v{index}\"][part=\"surface\"], \
                 nana-card[part=\"surface\"] {{ \
                   -nt-decor: url(\"decor.png\"); \
                   width: {}px; \
                 }}\n",
                index + 1
            ));
        }
        let style = CompiledSkinStyle::compile(
            "many-rules.css",
            &css,
            &registry,
            &PropertyParserRegistry::builtin(),
            StyleCompileOptions::default(),
        )
        .unwrap();
        assert_eq!(style.application_count(), 256);
        assert_eq!(style.candidate_count(), 512);

        let contract = registry.contract_id_by_tag("nana-card").unwrap();
        let mut root = PartNode::new(PartId::new(contract.clone(), "root"));
        root.push_child(PartNode::new(PartId::new(contract.clone(), "surface")));
        let tree = PartTree::new(root);

        crate::selector::reset_match_calls();
        let resolved = style
            .resolve_path(&tree, &[0], &StyleResolveEnv::default())
            .unwrap()
            .unwrap();
        assert_eq!(
            crate::selector::match_calls(),
            style.candidate_count(),
            "each candidate selector must be matched exactly once"
        );
        assert_eq!(
            resolved
                .nana_ops
                .iter()
                .filter(|op| matches!(op, NanaStyleOp::Decor(_)))
                .count(),
            1,
            "the last winning declaration of one CSS property must apply once"
        );
        assert_eq!(
            resolved.layout.width,
            Some(nana_ui_core::LengthSpec::Px(256.0))
        );
    }

    #[test]
    fn a_revision_changes_only_with_what_the_rules_look_at() {
        let registry = PartRegistry::builtin();
        let style = CompiledSkinStyle::compile(
            "revision.css",
            "nana-card[data-variant=\"a\"][part=\"surface\"] { width: 1px; } \
             @media (max-width: 400px) { nana-card[part=\"surface\"] { width: 2px; } } \
             @media (max-width: 200px) { nana-panel[part=\"surface\"] { width: 3px; } }",
            &registry,
            &PropertyParserRegistry::builtin(),
            StyleCompileOptions::default(),
        )
        .unwrap();
        let card = registry.contract_id_by_tag("nana-card").unwrap();
        let at = |width: f32, variant: &str, other: &str| {
            let env = StyleResolveEnv {
                media: nana_ui_core::MediaEnv {
                    width,
                    ..Default::default()
                },
                ..Default::default()
            };
            let states = BTreeMap::from([
                ("variant".to_owned(), variant.to_owned()),
                ("other".to_owned(), other.to_owned()),
            ]);
            style.revision(card, &env, &states)
        };
        assert_eq!(at(900.0, "a", "x"), at(500.0, "a", "x"), "no rule between");
        assert_eq!(
            at(900.0, "a", "x"),
            at(900.0, "a", "y"),
            "nothing selects it"
        );
        assert_eq!(
            at(300.0, "a", "x"),
            at(100.0, "a", "x"),
            "another contract's"
        );
        assert_ne!(at(500.0, "a", "x"), at(300.0, "a", "x"));
        assert_ne!(at(500.0, "a", "x"), at(500.0, "b", "x"));
    }

    #[test]
    fn shared_nt_rules_recheck_concrete_template_compatibility_at_resolution() {
        let registry = PartRegistry::builtin();
        let shared = registry.shared_template_contract().unwrap();
        let group = CompiledRuleGroup {
            target: PartId::new(shared.clone(), "title"),
            logical_group: 0,
            selectors: Vec::new(),
            conditions: Arc::new(CompiledConditions {
                media: Vec::new(),
                container: None,
            }),
            operations: vec![CompiledOp::Nana(NanaStyleOp::Material(
                crate::op::MaterialStyle {
                    source: crate::op::StyleSource::Named(Arc::from("paper")),
                },
            ))]
            .into(),
            resources: Vec::new().into(),
        };
        let local = ContractId::template("pkg.example/unregistered", 1).unwrap();
        let node = PartNode::new(local.part("title"));
        assert!(!shared_group_compatible(&registry, &group, &node));
    }
}
