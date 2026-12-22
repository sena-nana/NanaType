//! Adapter from NanaUI's parsed selector AST to NanaType's semantic part tree.
//!
//! NanaUI e85ee26 exposes selector parsing and specificity but no runtime
//! matcher. This module walks only that parsed AST; it does not tokenize,
//! parse, or expand CSS. Contract v1 exposes only registered contract tags,
//! `[part]`, `[data-template]`, declared states, and declared public
//! attributes. Classes, ids, universal selectors, arbitrary private
//! attributes, and pseudo-elements are rejected.

use std::collections::BTreeSet;
use std::sync::Arc;

#[cfg(test)]
use std::cell::Cell;

use nana_ui_css::syntax::selector::{
    AttrCase, AttrOperator, AttrSelector, Combinator, ComplexSelector, CompoundSelector,
    PseudoClass, TypeSelector,
};

use crate::contract::{
    PartContract, PartId, PartNode, PartRegistry, PartTree, StateKind, TEMPLATE_ATTRIBUTE,
    TEMPLATE_TAG,
};
use crate::diagnostic::{StyleDiagnostic, StyleDiagnosticCode};

pub const PART_ATTRIBUTE: &str = "part";

/// Extension seam for mapping NanaUI's parsed selector AST onto semantic parts.
///
/// NanaUI e85ee26 does not parse `::part(name)`: after `::` its selector parser
/// requires an identifier, while `part(...)` is tokenized as a function. This
/// adapter therefore uses the ordinary CSS attribute selector
/// `[part="name"]` and never re-tokenizes or re-parses CSS. If a later
/// NanaUI revision adds a `::part()` AST node, only this seam needs changing.
pub trait PartSelectorAdapter: std::fmt::Debug + Send + Sync {
    /// Bind one selector compound to its public contract part.
    ///
    /// A compound may structurally name a template contract that has not been
    /// registered yet. That is not an error: the compiled style keeps the
    /// selector pending and binds it when the contract arrives.
    fn bind_compound(
        &self,
        compound: &CompoundSelector,
        registry: &PartRegistry,
    ) -> Result<CompoundBinding, String>;

    /// Match the semantic component/root/part portion of a compound selector.
    /// Ordinary classes, attributes, and pseudo-classes are matched by the
    /// shared matcher below.
    fn matches_scope(&self, compound: &CompoundSelector, node: &PartNode) -> bool;
}

/// Result of binding one selector compound against a registry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CompoundBinding {
    /// The compound resolves to one registered public part.
    Bound(PartId),
    /// The compound explicitly names an unregistered template contract.
    PendingTemplate(Arc<str>),
}

/// Result of validating and binding a full complex selector.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SelectorBinding {
    Bound(PartId),
    /// Every referenced template contract must register before this selector
    /// can be validated and indexed.
    PendingTemplate(Vec<Arc<str>>),
}

#[derive(Debug, Clone, Copy, Default)]
pub struct AttributePartSelector;

impl PartSelectorAdapter for AttributePartSelector {
    fn bind_compound(
        &self,
        compound: &CompoundSelector,
        registry: &PartRegistry,
    ) -> Result<CompoundBinding, String> {
        let Some(TypeSelector::Tag(tag)) = &compound.type_sel else {
            return Err(
                "every selector compound must begin with a registered contract tag".to_owned(),
            );
        };
        if tag == TEMPLATE_TAG {
            if let Some(template_attr) = template_attribute(compound) {
                validate_public_attribute_shape(template_attr, TEMPLATE_ATTRIBUTE)?;
                let template_id = template_attr
                    .value
                    .as_deref()
                    .expect("exact data-template shape always has a value");
                if let Some(contract) = registry.template_contract(template_id).cloned() {
                    return bind_registered_compound(compound, contract, registry);
                }
                if !crate::contract::valid_template_id(template_id) {
                    return Err(format!(
                        "`{TEMPLATE_ATTRIBUTE}` value `{template_id}` is not a valid template id"
                    ));
                }
                validate_pending_template_compound(compound)?;
                return Ok(CompoundBinding::PendingTemplate(Arc::from(template_id)));
            }
            let contract = registry
                .shared_template_contract()
                .cloned()
                .ok_or_else(|| "shared template contract is not registered".to_owned())?;
            return bind_registered_compound(compound, contract, registry);
        }
        let contract = registry
            .contract_id_by_tag(tag)
            .cloned()
            .ok_or_else(|| format!("unknown NanaType contract tag `{tag}`"))?;
        bind_registered_compound(compound, contract, registry)
    }

    fn matches_scope(&self, compound: &CompoundSelector, node: &PartNode) -> bool {
        let explicit_part = part_attribute_value(compound);
        if let Some(TypeSelector::Tag(component)) = &compound.type_sel {
            if node.part.contract.tag.as_ref() != component.as_str() {
                return false;
            }
            if explicit_part.is_none() && node.part.name.as_ref() != "root" {
                return false;
            }
        }
        if let Some(part) = explicit_part
            && node.part.name.as_ref() != part
        {
            return false;
        }
        true
    }
}

fn bind_registered_compound(
    compound: &CompoundSelector,
    contract: crate::contract::ContractId,
    registry: &PartRegistry,
) -> Result<CompoundBinding, String> {
    let part_name = part_attribute_value(compound).unwrap_or("root");
    let Some(part) = registry.part_by_name(&contract, part_name) else {
        return Err(format!(
            "contract `{contract}` has no public part `{part_name}`"
        ));
    };
    for attr in &compound.attrs {
        if attr.name.eq_ignore_ascii_case(PART_ATTRIBUTE) {
            let selected = exact_attribute_value(attr, PART_ATTRIBUTE)?;
            if !registry.has_part(&contract, selected) {
                return Err(format!(
                    "contract `{contract}` has no public part `{selected}`"
                ));
            }
            validate_public_attribute_shape(attr, PART_ATTRIBUTE)?;
        } else if attr.name.eq_ignore_ascii_case(TEMPLATE_ATTRIBUTE) {
            if !contract.is_template() {
                return Err(format!(
                    "`{TEMPLATE_ATTRIBUTE}` is only public on `template` contracts"
                ));
            }
            validate_public_attribute_shape(attr, TEMPLATE_ATTRIBUTE)?;
            if compound.type_sel.as_ref() != Some(&TypeSelector::Tag(TEMPLATE_TAG.to_owned())) {
                return Err(format!(
                    "`{TEMPLATE_ATTRIBUTE}` requires the `{TEMPLATE_TAG}` type selector"
                ));
            }
        } else if part.is_public_attribute(&attr.name) {
            validate_public_attribute_shape(attr, &attr.name)?;
        } else if let Some(state_name) = attr.name.strip_prefix("data-") {
            let state = part.state(state_name).ok_or_else(|| {
                format!(
                    "state attribute `{}` is not declared by `{}`",
                    attr.name, part.id
                )
            })?;
            validate_state_selector(attr, state_name, &state.kind)?;
        } else {
            return Err(format!(
                "attribute `{}` is not part of the public contract surface",
                attr.name
            ));
        }
    }
    Ok(CompoundBinding::Bound(PartId::new(contract, part_name)))
}

/// Validate the registry-independent shape of a compound that names an
/// unregistered template contract. Attributes and states whose validity
/// depends on the contract are checked when the contract registers.
fn validate_pending_template_compound(compound: &CompoundSelector) -> Result<(), String> {
    for attr in &compound.attrs {
        if attr.name.eq_ignore_ascii_case(PART_ATTRIBUTE) {
            exact_attribute_value(attr, PART_ATTRIBUTE)?;
            validate_public_attribute_shape(attr, PART_ATTRIBUTE)?;
        } else if attr.name.eq_ignore_ascii_case(TEMPLATE_ATTRIBUTE) {
            validate_public_attribute_shape(attr, TEMPLATE_ATTRIBUTE)?;
        }
    }
    Ok(())
}

fn template_attribute(compound: &CompoundSelector) -> Option<&AttrSelector> {
    compound
        .attrs
        .iter()
        .find(|attr| attr.name.eq_ignore_ascii_case(TEMPLATE_ATTRIBUTE))
}

fn validate_public_attribute_shape(attr: &AttrSelector, name: &str) -> Result<(), String> {
    if attr.op != Some(AttrOperator::Equals) || attr.value.is_none() {
        return Err(format!(
            "public attribute `{name}` requires an exact `=` selector"
        ));
    }
    if attr.case_sensitivity == Some(AttrCase::Insensitive) {
        return Err(format!("public attribute `{name}` is case-sensitive"));
    }
    Ok(())
}

fn validate_state_selector(
    attr: &AttrSelector,
    state_name: &str,
    kind: &StateKind,
) -> Result<(), String> {
    if attr.case_sensitivity == Some(AttrCase::Insensitive) {
        return Err(format!(
            "state attribute `data-{state_name}` is case-sensitive"
        ));
    }
    match attr.op {
        None => Ok(()),
        Some(AttrOperator::Equals) if attr.value.is_some() => Ok(()),
        Some(AttrOperator::Includes)
            if matches!(kind, StateKind::TokenList) && attr.value.is_some() =>
        {
            Ok(())
        }
        Some(AttrOperator::Equals | AttrOperator::Includes) => Err(format!(
            "state attribute `data-{state_name}` requires a value"
        )),
        _ => Err(format!(
            "unsupported operator on state attribute `data-{state_name}`"
        )),
    }
}

fn exact_attribute_value<'a>(attr: &'a AttrSelector, name: &str) -> Result<&'a str, String> {
    if attr.op != Some(AttrOperator::Equals) {
        return Err(format!("`{name}` requires an exact `=` attribute selector"));
    }
    attr.value
        .as_deref()
        .ok_or_else(|| format!("`{name}` requires an attribute value"))
}

fn part_attribute_value(compound: &CompoundSelector) -> Option<&str> {
    compound
        .attrs
        .iter()
        .find(|attr| attr.name.eq_ignore_ascii_case(PART_ATTRIBUTE))
        .and_then(|attr| attr.value.as_deref())
}

pub(crate) fn validate_selector(
    selector: &ComplexSelector,
    registry: &PartRegistry,
    adapter: &dyn PartSelectorAdapter,
    file: &Arc<str>,
) -> Result<SelectorBinding, Vec<StyleDiagnostic>> {
    let mut diagnostics = Vec::new();
    let mut pending_templates: Vec<Arc<str>> = Vec::new();
    let mut subject_binding: Option<CompoundBinding> = None;
    let compound_count = selector.rest.len() + 1;
    let compounds =
        std::iter::once(&selector.head).chain(selector.rest.iter().map(|(_, compound)| compound));
    for (index, compound) in compounds.enumerate() {
        let is_subject = index + 1 == compound_count;
        validate_compound(
            compound,
            registry,
            adapter,
            file,
            &mut diagnostics,
            &mut pending_templates,
            is_subject.then_some(&mut subject_binding),
        );
    }
    if !diagnostics.is_empty() {
        return Err(diagnostics);
    }
    if !pending_templates.is_empty() {
        return Ok(SelectorBinding::PendingTemplate(pending_templates));
    }
    match subject_binding {
        Some(CompoundBinding::Bound(part)) => Ok(SelectorBinding::Bound(part)),
        _ => Err(vec![StyleDiagnostic::error(
            file.clone(),
            StyleDiagnosticCode::InvalidPart,
            selector.subject().span,
            "selector subject did not resolve to a registered contract part",
        )]),
    }
}

#[allow(clippy::too_many_arguments)]
fn validate_compound(
    compound: &CompoundSelector,
    registry: &PartRegistry,
    adapter: &dyn PartSelectorAdapter,
    file: &Arc<str>,
    diagnostics: &mut Vec<StyleDiagnostic>,
    pending_templates: &mut Vec<Arc<str>>,
    subject_binding: Option<&mut Option<CompoundBinding>>,
) {
    if compound.nesting {
        diagnostics.push(StyleDiagnostic::error(
            file.clone(),
            StyleDiagnosticCode::UnsupportedSelector,
            compound.span,
            "unresolved `&` selector after NanaUI nesting expansion",
        ));
    }
    if compound.id.is_some() || !compound.extra_ids.is_empty() {
        diagnostics.push(StyleDiagnostic::error(
            file.clone(),
            StyleDiagnosticCode::UnsupportedSelector,
            compound.span,
            "ID selectors are private and not part of the public contract surface",
        ));
    }
    if !compound.classes.is_empty() {
        diagnostics.push(StyleDiagnostic::error(
            file.clone(),
            StyleDiagnosticCode::UnsupportedSelector,
            compound.span,
            "class selectors are private and not part of the public contract surface",
        ));
    }
    if matches!(compound.type_sel, Some(TypeSelector::Universal)) {
        diagnostics.push(StyleDiagnostic::error(
            file.clone(),
            StyleDiagnosticCode::UnsupportedSelector,
            compound.span,
            "universal selectors are not part of the public contract surface",
        ));
    }
    if compound.pseudo_element.is_some() {
        diagnostics.push(StyleDiagnostic::error(
            file.clone(),
            StyleDiagnosticCode::UnsupportedSelector,
            compound.span,
            "pseudo-elements are rejected in contract v1",
        ));
    }
    match adapter.bind_compound(compound, registry) {
        Ok(binding) => {
            match &binding {
                CompoundBinding::Bound(part_id) => {
                    if let Some(contract) = registry.part(part_id) {
                        for pseudo in &compound.pseudos {
                            validate_pseudo(pseudo, contract, compound.span, file, diagnostics);
                        }
                    }
                }
                CompoundBinding::PendingTemplate(template_id) => {
                    if !pending_templates.contains(template_id) {
                        pending_templates.push(Arc::clone(template_id));
                    }
                }
            }
            if let Some(subject_binding) = subject_binding {
                *subject_binding = Some(binding);
            }
        }
        Err(message) => {
            diagnostics.push(StyleDiagnostic::error(
                file.clone(),
                StyleDiagnosticCode::InvalidPart,
                compound.span,
                message,
            ));
        }
    }
}

fn validate_pseudo(
    pseudo: &PseudoClass,
    contract: &PartContract,
    span: nana_ui_css::Span,
    file: &Arc<str>,
    diagnostics: &mut Vec<StyleDiagnostic>,
) {
    let state = match pseudo {
        PseudoClass::Hover => Some("hover"),
        PseudoClass::Active => Some("active"),
        PseudoClass::Focus => Some("focus"),
        PseudoClass::FocusVisible => Some("focus-visible"),
        PseudoClass::FocusWithin => Some("focus-within"),
        PseudoClass::Selected => Some("selected"),
        PseudoClass::Disabled => Some("disabled"),
        PseudoClass::Enabled => Some("enabled"),
        PseudoClass::Checked => Some("checked"),
        _ => None,
    };
    let Some(state) = state else {
        diagnostics.push(StyleDiagnostic::error(
            file.clone(),
            StyleDiagnosticCode::UnsupportedSelector,
            span,
            "only interaction pseudo-classes backed by declared state contracts are public",
        ));
        return;
    };
    if contract.state(state).is_none() {
        diagnostics.push(StyleDiagnostic::error(
            file.clone(),
            StyleDiagnosticCode::UnsupportedSelector,
            span,
            format!(
                "pseudo-class `:{state}` is not backed by a declared state on `{}`",
                contract.id
            ),
        ));
    }
}

/// Collect the `data-*` states `selector` depends on, `:is()`, `:where()` and
/// `:not()` arguments included.
pub(crate) fn collect_states<'a>(selector: &'a ComplexSelector, out: &mut BTreeSet<&'a str>) {
    let compounds =
        std::iter::once(&selector.head).chain(selector.rest.iter().map(|(_, compound)| compound));
    for compound in compounds {
        out.extend(
            compound
                .attrs
                .iter()
                .filter_map(|attr| attr.name.strip_prefix("data-")),
        );
        for pseudo in &compound.pseudos {
            if let PseudoClass::Is(list) | PseudoClass::Where(list) | PseudoClass::Not(list) =
                pseudo
            {
                for nested in &list.0 {
                    collect_states(nested, out);
                }
            }
        }
    }
}

pub(crate) fn selector_matches(
    selector: &ComplexSelector,
    tree: &PartTree,
    path: &[usize],
    adapter: &dyn PartSelectorAdapter,
) -> bool {
    #[cfg(test)]
    MATCH_CALLS.with(|calls| calls.set(calls.get() + 1));
    let compound_count = selector.rest.len() + 1;
    matches_from(selector, compound_count - 1, tree, path, adapter)
}

#[cfg(test)]
thread_local! {
    static MATCH_CALLS: Cell<usize> = const { Cell::new(0) };
}

#[cfg(test)]
pub(crate) fn reset_match_calls() {
    MATCH_CALLS.with(|calls| calls.set(0));
}

#[cfg(test)]
pub(crate) fn match_calls() -> usize {
    MATCH_CALLS.with(Cell::get)
}

fn matches_from(
    selector: &ComplexSelector,
    index: usize,
    tree: &PartTree,
    path: &[usize],
    adapter: &dyn PartSelectorAdapter,
) -> bool {
    let Some(node) = tree.node_at(path) else {
        return false;
    };
    let compound = if index == 0 {
        &selector.head
    } else {
        &selector.rest[index - 1].1
    };
    if !matches_compound(compound, node, tree, path, adapter) {
        return false;
    }
    if index == 0 {
        return true;
    }
    let combinator = selector.rest[index - 1].0;
    match combinator {
        Combinator::Child => {
            if path.is_empty() {
                return false;
            }
            matches_from(selector, index - 1, tree, &path[..path.len() - 1], adapter)
        }
        Combinator::Descendant => {
            for length in (0..path.len()).rev() {
                if matches_from(selector, index - 1, tree, &path[..length], adapter) {
                    return true;
                }
            }
            false
        }
        Combinator::NextSibling => {
            let Some(sibling) = previous_sibling_path(tree, path) else {
                return false;
            };
            matches_from(selector, index - 1, tree, &sibling, adapter)
        }
        Combinator::SubsequentSibling => {
            let Some((parent, sibling_index)) = tree.parent_and_index(path) else {
                return false;
            };
            let parent_path = &path[..path.len() - 1];
            for candidate in (0..sibling_index).rev() {
                if parent.children.get(candidate).is_some() {
                    let mut sibling = parent_path.to_vec();
                    sibling.push(candidate);
                    if matches_from(selector, index - 1, tree, &sibling, adapter) {
                        return true;
                    }
                }
            }
            false
        }
    }
}

fn previous_sibling_path(tree: &PartTree, path: &[usize]) -> Option<Vec<usize>> {
    let (_, index) = tree.parent_and_index(path)?;
    let previous = index.checked_sub(1)?;
    let mut sibling = path[..path.len() - 1].to_vec();
    sibling.push(previous);
    Some(sibling)
}

fn matches_compound(
    compound: &CompoundSelector,
    node: &PartNode,
    tree: &PartTree,
    path: &[usize],
    adapter: &dyn PartSelectorAdapter,
) -> bool {
    if !adapter.matches_scope(compound, node) {
        return false;
    }
    for class in &compound.classes {
        if !node.class_tokens().any(|candidate| candidate == class) {
            return false;
        }
    }
    for attr in &compound.attrs {
        if !matches_attr(attr, node, tree, path) {
            return false;
        }
    }
    for pseudo in &compound.pseudos {
        if !matches_pseudo(pseudo, node, tree, path, adapter) {
            return false;
        }
    }
    true
}

fn matches_attr(attr: &AttrSelector, node: &PartNode, tree: &PartTree, path: &[usize]) -> bool {
    let value = if attr.name.eq_ignore_ascii_case(PART_ATTRIBUTE) {
        node.attribute(&attr.name)
    } else if let Some(value) = node.attrs.get(&attr.name) {
        Some(value.as_str())
    } else if attr.name.eq_ignore_ascii_case(TEMPLATE_ATTRIBUTE) {
        node.attribute(&attr.name)
    } else if let Some(state) = attr.name.strip_prefix("data-") {
        effective_state(tree, path, state)
    } else {
        node.attribute(&attr.name)
    };
    let Some(value) = value else {
        return false;
    };
    let Some(operator) = attr.op else {
        return true;
    };
    let Some(expected) = attr.value.as_deref() else {
        return false;
    };
    let insensitive = attr.case_sensitivity == Some(AttrCase::Insensitive);
    let equals = |left: &str, right: &str| {
        if insensitive {
            left.eq_ignore_ascii_case(right)
        } else {
            left == right
        }
    };
    match operator {
        AttrOperator::Equals => equals(value, expected),
        AttrOperator::Includes => {
            !expected.is_empty()
                && value
                    .split_whitespace()
                    .any(|token| equals(token, expected))
        }
        AttrOperator::DashMatch => {
            equals(value, expected)
                || (value.len() > expected.len()
                    && value.as_bytes().get(expected.len()) == Some(&b'-')
                    && equals(&value[..expected.len()], expected))
        }
        AttrOperator::Prefix => {
            !expected.is_empty()
                && value
                    .get(..expected.len())
                    .is_some_and(|prefix| equals(prefix, expected))
        }
        AttrOperator::Suffix => {
            !expected.is_empty()
                && value
                    .get(value.len().saturating_sub(expected.len())..)
                    .is_some_and(|suffix| equals(suffix, expected))
        }
        AttrOperator::Substring => {
            !expected.is_empty()
                && if insensitive {
                    value
                        .to_ascii_lowercase()
                        .contains(&expected.to_ascii_lowercase())
                } else {
                    value.contains(expected)
                }
        }
    }
}

fn matches_pseudo(
    pseudo: &PseudoClass,
    _node: &PartNode,
    tree: &PartTree,
    path: &[usize],
    _adapter: &dyn PartSelectorAdapter,
) -> bool {
    match pseudo {
        PseudoClass::Hover => effective_state_enabled(tree, path, "hover"),
        PseudoClass::Active => effective_state_enabled(tree, path, "active"),
        PseudoClass::Focus => effective_state_enabled(tree, path, "focus"),
        PseudoClass::FocusVisible => effective_state_enabled(tree, path, "focus-visible"),
        PseudoClass::FocusWithin => effective_state_enabled(tree, path, "focus-within"),
        PseudoClass::Selected => effective_state_enabled(tree, path, "selected"),
        PseudoClass::Disabled => effective_state_enabled(tree, path, "disabled"),
        PseudoClass::Enabled => effective_state_enabled(tree, path, "enabled"),
        PseudoClass::Checked => effective_state_enabled(tree, path, "checked"),
        PseudoClass::Root
        | PseudoClass::Empty
        | PseudoClass::FirstChild
        | PseudoClass::LastChild
        | PseudoClass::OnlyChild
        | PseudoClass::FirstOfType
        | PseudoClass::LastOfType
        | PseudoClass::NthChild(_)
        | PseudoClass::NthLastChild(_)
        | PseudoClass::Not(_)
        | PseudoClass::Is(_)
        | PseudoClass::Where(_)
        | PseudoClass::Lang(_)
        | PseudoClass::Unknown { .. } => false,
    }
}

fn effective_state<'a>(tree: &'a PartTree, path: &[usize], name: &str) -> Option<&'a str> {
    let node = tree.node_at(path)?;
    for length in (0..=path.len()).rev() {
        let candidate = tree.node_at(&path[..length])?;
        if candidate.part.contract != node.part.contract {
            break;
        }
        if let Some(value) = candidate.states.get(name) {
            return Some(value.as_str());
        }
        if candidate.part.name.as_ref() == "root" {
            break;
        }
    }
    None
}

fn effective_state_enabled(tree: &PartTree, path: &[usize], name: &str) -> bool {
    effective_state(tree, path, name).is_some_and(|value| {
        !matches!(
            value.trim().to_ascii_lowercase().as_str(),
            "" | "false" | "0" | "off" | "none"
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contract::PartId;
    use nana_ui_css::parse_stylesheet;

    #[test]
    fn nanaui_rejects_part_pseudo_element_but_accepts_the_attribute_strategy() {
        let pseudo = parse_stylesheet(r#"nana-card::part(surface) { color: #111111; }"#);
        assert!(
            pseudo
                .diags
                .iter()
                .any(|diagnostic| diagnostic.code == nana_ui_css::DiagCode::InvalidSelector),
            "NanaUI must reject ::part(...), so this strategy cannot be replaced silently: {:#?}",
            pseudo.diags
        );

        let attribute = parse_stylesheet(r#"nana-card[part="surface"] { color: #111111; }"#);
        assert!(
            attribute.diags.is_empty(),
            "standard attribute selectors are parsed by NanaUI: {:#?}",
            attribute.diags
        );
    }

    #[test]
    fn attribute_adapter_matches_root_and_parts() {
        let parsed = parse_stylesheet(
            r#"
                nana-card { width: 10px; }
                nana-card[part="surface"] { width: 20px; }
            "#,
        );
        let registry = PartRegistry::builtin();
        let contract = registry.contract_id_by_tag("nana-card").unwrap();
        let adapter = AttributePartSelector;
        let root = PartNode::new(PartId::new(contract.clone(), "root"));
        let surface = PartNode::new(PartId::new(contract.clone(), "surface"));
        assert_eq!(
            adapter
                .bind_compound(parsed.rules[0].selectors.0[0].subject(), &registry)
                .unwrap(),
            CompoundBinding::Bound(root.part.clone())
        );
        assert_eq!(
            adapter
                .bind_compound(parsed.rules[1].selectors.0[0].subject(), &registry)
                .unwrap(),
            CompoundBinding::Bound(surface.part.clone())
        );
        assert!(adapter.matches_scope(parsed.rules[0].selectors.0[0].subject(), &root));
        assert!(!adapter.matches_scope(parsed.rules[0].selectors.0[0].subject(), &surface));
        assert!(adapter.matches_scope(parsed.rules[1].selectors.0[0].subject(), &surface));
        assert!(!adapter.matches_scope(parsed.rules[1].selectors.0[0].subject(), &root));
    }

    #[test]
    fn unregistered_explicit_template_is_pending_until_registered() {
        let registry = PartRegistry::builtin();
        let parsed = parse_stylesheet(
            r#"template[data-template="pkg.example/late"][part="title"] { width: 10px; }"#,
        );
        let adapter = AttributePartSelector;
        assert_eq!(
            adapter
                .bind_compound(parsed.rules[0].selectors.0[0].subject(), &registry)
                .unwrap(),
            CompoundBinding::PendingTemplate(Arc::from("pkg.example/late"))
        );

        let invalid_shape = parse_stylesheet(
            r#"template[data-template^="pkg.example/late"][part="title"] { width: 10px; }"#,
        );
        assert!(
            adapter
                .bind_compound(invalid_shape.rules[0].selectors.0[0].subject(), &registry)
                .is_err()
        );
    }
}
