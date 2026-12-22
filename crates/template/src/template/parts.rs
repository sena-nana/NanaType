//! Explicit template part exports and their `nanatype-style` contracts.
//!
//! A template node declares a public styling hook with a static `part="name"`
//! attribute. The compiler records where that hook lives, while this module
//! turns the declarations into a template contract keyed by the canonical
//! template ID. The shared template vocabulary remains owned by
//! `nanatype-style`; no component or skin is referenced here.

use std::fmt;
use std::sync::OnceLock;

use nanatype_style::{
    Capabilities, CapabilityGroup, ContractError, ContractId, ParentRule, PartAvailability,
    PartContract, PartRegistry, PartRole,
};
use serde::{Deserialize, Serialize};

use crate::template_params::NodeStep;

use super::{MAX_TEMPLATE_NODES, TemplateNode, TemplateNodeKind, TemplateSpec};

pub const MAX_TEMPLATE_PARTS: usize = MAX_TEMPLATE_NODES;
pub const TEMPLATE_PART_NAME_MAX_LEN: usize = 32;
pub const TEMPLATE_PART_CONTRACT_VERSION: u32 = 1;

/// The template primitive kind that owns an explicit part export.
///
/// This is intentionally narrower than [`PartRole`]: it describes compiler
/// syntax, not a skin-facing semantic role. Mapping to `PartRole` happens when
/// the template contract is built, after consulting NanaType's shared template
/// vocabulary in `nanatype-style`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TemplatePartKind {
    Layout,
    Surface,
    Text,
    Media,
    ComponentRoot,
    HostRoot,
}

/// Whether an exported part is guaranteed for every rendered template.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TemplatePartPresence {
    Required,
    Conditional,
    Optional,
}

/// One IR node that realizes a template part export.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemplatePartBinding {
    /// Path from the template root to the owning node, in the same typed
    /// addressing model used by template parameter patching.
    pub path: Vec<NodeStep>,
    pub kind: TemplatePartKind,
}

/// Public part exported by a template.
///
/// Alternative `v-if` branches that export the same name are merged into one
/// export with multiple bindings. A repeated node contributes one binding and
/// sets `repeatable`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemplatePartExport {
    pub name: String,
    pub presence: TemplatePartPresence,
    pub repeatable: bool,
    pub bindings: Vec<TemplatePartBinding>,
}

/// Generated `nanatype-style` contract ready for registration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemplatePartContract {
    pub contract: ContractId,
    pub parts: Vec<PartContract>,
}

impl TemplatePartContract {
    pub fn register(self, registry: &mut PartRegistry) -> Result<ContractId, ContractError> {
        let id = self.contract;
        registry.register_contract(id.clone(), self.parts)?;
        Ok(id)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TemplatePartContractError {
    MissingTemplateId,
    InvalidPartName {
        part: String,
    },
    ReservedRootPart,
    EmptyBindings {
        part: String,
    },
    HostRootNotExportable {
        part: String,
        kind: TemplatePartKind,
    },
    IncompatibleWithSharedVocabulary {
        part: String,
        kind: TemplatePartKind,
        role: PartRole,
    },
    ConflictingBindingKinds {
        part: String,
    },
    DuplicatePart {
        part: String,
    },
    InvalidBinding {
        part: String,
        binding: usize,
        message: String,
    },
    TooManyParts {
        count: usize,
    },
    InvalidContract(ContractError),
}

impl fmt::Display for TemplatePartContractError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingTemplateId => {
                formatter.write_str("template id is required to build a part contract")
            }
            Self::InvalidPartName { part } => write!(
                formatter,
                "invalid template part `{part}`; expected [a-z][a-z0-9-]{{0,31}}"
            ),
            Self::ReservedRootPart => {
                formatter.write_str("part `root` is implicit and cannot be redeclared")
            }
            Self::EmptyBindings { part } => {
                write!(formatter, "template part `{part}` has no node bindings")
            }
            Self::HostRootNotExportable { part, kind } => write!(
                formatter,
                "`{part}` cannot be exported from {kind:?}; host roots expose their own component contract"
            ),
            Self::IncompatibleWithSharedVocabulary { part, kind, role } => write!(
                formatter,
                "template part `{part}` on {kind:?} is incompatible with shared vocabulary role {role:?}"
            ),
            Self::ConflictingBindingKinds { part } => write!(
                formatter,
                "template part `{part}` binds incompatible node kinds across branches"
            ),
            Self::DuplicatePart { part } => {
                write!(
                    formatter,
                    "template contract declares duplicate part `{part}`"
                )
            }
            Self::InvalidBinding {
                part,
                binding,
                message,
            } => write!(
                formatter,
                "template part `{part}` binding {binding} is invalid: {message}"
            ),
            Self::TooManyParts { count } => write!(
                formatter,
                "template declares {count} parts, exceeding {MAX_TEMPLATE_PARTS}"
            ),
            Self::InvalidContract(error) => error.fmt(formatter),
        }
    }
}

impl std::error::Error for TemplatePartContractError {}

impl From<ContractError> for TemplatePartContractError {
    fn from(error: ContractError) -> Self {
        Self::InvalidContract(error)
    }
}

/// Validate a literal template part name.
///
/// The public grammar is lowercase kebab-case, 1-32 bytes:
/// `[a-z][a-z0-9-]{0,31}`. `root` is reserved for the implicit template root.
pub fn valid_template_part_name(name: &str) -> bool {
    if name == "root" {
        return false;
    }
    let bytes = name.as_bytes();
    let Some(first) = bytes.first() else {
        return false;
    };
    first.is_ascii_lowercase()
        && bytes.len() <= TEMPLATE_PART_NAME_MAX_LEN
        && bytes[1..]
            .iter()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'-')
}

pub(crate) fn validate_template_part_name(name: &str) -> Result<(), TemplatePartContractError> {
    if name == "root" {
        return Err(TemplatePartContractError::ReservedRootPart);
    }
    if !valid_template_part_name(name) {
        return Err(TemplatePartContractError::InvalidPartName {
            part: name.to_owned(),
        });
    }
    Ok(())
}

impl TemplateSpec {
    /// Build this template's version-1 contract using its canonical ID.
    pub fn template_part_contract(
        &self,
    ) -> Result<TemplatePartContract, TemplatePartContractError> {
        if self.id.is_empty() {
            return Err(TemplatePartContractError::MissingTemplateId);
        }
        self.template_part_contract_for_id(&self.id)
    }

    /// Build this template's contract under an already-resolved canonical ID.
    ///
    /// Overrides keep the target template ID, so callers that resolve an
    /// override should pass that resolved ID instead of relying on the
    /// package-local `spec.id`.
    pub fn template_part_contract_for_id(
        &self,
        template_id: &str,
    ) -> Result<TemplatePartContract, TemplatePartContractError> {
        build_template_part_contract(template_id, &self.root, &self.parts)
    }

    /// Register this template's part contract into a style registry.
    pub fn register_template_parts(
        &self,
        registry: &mut PartRegistry,
    ) -> Result<ContractId, TemplatePartContractError> {
        let contract = self.template_part_contract()?;
        contract.register(registry).map_err(Into::into)
    }

    /// Register this template's contract under an already-resolved ID.
    pub fn register_template_parts_for_id(
        &self,
        template_id: &str,
        registry: &mut PartRegistry,
    ) -> Result<ContractId, TemplatePartContractError> {
        let contract = self.template_part_contract_for_id(template_id)?;
        contract.register(registry).map_err(Into::into)
    }
}

pub(crate) fn build_template_part_contract(
    template_id: &str,
    root: &TemplateNode,
    exports: &[TemplatePartExport],
) -> Result<TemplatePartContract, TemplatePartContractError> {
    let contract = ContractId::template(template_id, TEMPLATE_PART_CONTRACT_VERSION)?;
    let builtin = builtin_registry();
    let shared_id = builtin
        .shared_template_contract()
        .expect("nanatype-style builtin registry must contain the shared template contract");
    let shared_root = builtin
        .part_by_name(shared_id, "root")
        .expect("shared template contract must contain root");

    let mut parts = Vec::with_capacity(exports.len() + 1);
    parts.push(clone_shared_semantics(contract.part("root"), shared_root).as_root());

    if exports.len() > MAX_TEMPLATE_PARTS {
        return Err(TemplatePartContractError::TooManyParts {
            count: exports.len(),
        });
    }

    let mut seen = std::collections::BTreeSet::new();
    for export in exports {
        validate_template_part_name(&export.name)?;
        if !seen.insert(export.name.as_str()) {
            return Err(TemplatePartContractError::DuplicatePart {
                part: export.name.clone(),
            });
        }
        if export.bindings.is_empty() {
            return Err(TemplatePartContractError::EmptyBindings {
                part: export.name.clone(),
            });
        }
        for (index, binding) in export.bindings.iter().enumerate() {
            let node = resolve_binding_node(root, &binding.path).map_err(|message| {
                TemplatePartContractError::InvalidBinding {
                    part: export.name.clone(),
                    binding: index,
                    message,
                }
            })?;
            if !binding_kind_matches_node(binding.kind, node) {
                return Err(TemplatePartContractError::InvalidBinding {
                    part: export.name.clone(),
                    binding: index,
                    message: format!(
                        "declared kind {:?} does not match node kind {}",
                        binding.kind,
                        node_kind_name(node)
                    ),
                });
            }
        }

        let shared = builtin.part_by_name(shared_id, &export.name);
        if let Some(shared) = shared {
            for binding in &export.bindings {
                validate_binding_kind(&export.name, binding.kind, Some(shared))?;
            }
            parts.push(clone_shared_semantics(
                contract.part(export.name.clone()),
                shared,
            ));
            continue;
        }

        let mut role = None;
        let kind = export.bindings[0].kind;
        for binding in &export.bindings {
            if binding.kind != kind {
                return Err(TemplatePartContractError::ConflictingBindingKinds {
                    part: export.name.clone(),
                });
            }
            let binding_role = validate_binding_kind(&export.name, binding.kind, None)?;
            if role.is_some_and(|role| role != binding_role) {
                return Err(TemplatePartContractError::ConflictingBindingKinds {
                    part: export.name.clone(),
                });
            }
            role = Some(binding_role);
        }

        let role = role.expect("non-empty bindings checked above");
        let availability = export_availability(export);
        let mut part = PartContract::new(contract.part(export.name.clone()), role, availability)
            .with_capabilities(template_kind_capabilities(kind))
            .with_states(shared_root.states.clone());
        part.parent = ParentRule::Any;
        parts.push(part);
    }

    Ok(TemplatePartContract { contract, parts })
}

fn export_availability(export: &TemplatePartExport) -> PartAvailability {
    if export.repeatable {
        return PartAvailability::REPEATABLE;
    }
    match export.presence {
        TemplatePartPresence::Required => PartAvailability::REQUIRED,
        TemplatePartPresence::Conditional => PartAvailability::CONDITIONAL,
        TemplatePartPresence::Optional => PartAvailability::OPTIONAL,
    }
}

fn resolve_binding_node<'a>(
    root: &'a TemplateNode,
    path: &[NodeStep],
) -> Result<&'a TemplateNode, String> {
    let Some((NodeStep::Root, rest)) = path.split_first() else {
        return Err("path must start with NodeStep::Root".into());
    };
    let mut node = root;
    for (index, step) in rest.iter().enumerate() {
        let next = match step {
            NodeStep::Root => {
                return Err(format!("unexpected NodeStep::Root at step {}", index + 1));
            }
            NodeStep::Child(child) => match &node.kind {
                TemplateNodeKind::Box { children, .. }
                | TemplateNodeKind::Row { children, .. }
                | TemplateNodeKind::Column { children, .. }
                | TemplateNodeKind::Marquee { children, .. }
                | TemplateNodeKind::DisplayTrack { children, .. }
                | TemplateNodeKind::LogFeed { children, .. } => children.get(*child),
                _ => None,
            },
            NodeStep::ListItem => match &node.kind {
                TemplateNodeKind::List { item, .. } => Some(item.as_ref()),
                _ => None,
            },
            NodeStep::KitSlot { slot, index } => match &node.kind {
                TemplateNodeKind::KitComponent { slots, .. } => {
                    slots.get(slot).and_then(|children| children.get(*index))
                }
                _ => None,
            },
        };
        node = next
            .ok_or_else(|| format!("step {step:?} at path index {} does not resolve", index + 1))?;
    }
    Ok(node)
}

fn binding_kind_matches_node(kind: TemplatePartKind, node: &TemplateNode) -> bool {
    match kind {
        TemplatePartKind::Layout => {
            matches!(
                &node.kind,
                TemplateNodeKind::Row { .. }
                    | TemplateNodeKind::Column { .. }
                    | TemplateNodeKind::Marquee { .. }
            ) || matches!(
                &node.kind,
                TemplateNodeKind::Box {
                    surface: crate::design_system::SurfaceRole::Transparent,
                    ..
                }
            )
        }
        TemplatePartKind::Surface => matches!(&node.kind, TemplateNodeKind::Box { .. }),
        TemplatePartKind::Text => matches!(
            &node.kind,
            TemplateNodeKind::Text { .. }
                | TemplateNodeKind::RichText { .. }
                | TemplateNodeKind::RichTextReveal { .. }
        ),
        TemplatePartKind::Media => matches!(&node.kind, TemplateNodeKind::Image { .. }),
        TemplatePartKind::ComponentRoot => {
            matches!(&node.kind, TemplateNodeKind::KitComponent { .. })
        }
        TemplatePartKind::HostRoot => matches!(
            &node.kind,
            TemplateNodeKind::DisplayTrack { .. } | TemplateNodeKind::LogFeed { .. }
        ),
    }
}

fn node_kind_name(node: &TemplateNode) -> &'static str {
    match &node.kind {
        TemplateNodeKind::Box { .. } => "Box",
        TemplateNodeKind::Row { .. } => "Row",
        TemplateNodeKind::Column { .. } => "Column",
        TemplateNodeKind::Marquee { .. } => "Marquee",
        TemplateNodeKind::Text { .. } => "Text",
        TemplateNodeKind::RichText { .. } => "RichText",
        TemplateNodeKind::Image { .. } => "Image",
        TemplateNodeKind::List { .. } => "List",
        TemplateNodeKind::KitComponent { .. } => "KitComponent",
        TemplateNodeKind::RichTextReveal { .. } => "RichTextReveal",
        TemplateNodeKind::DisplayTrack { .. } => "DisplayTrack",
        TemplateNodeKind::LogFeed { .. } => "LogFeed",
    }
}

fn clone_shared_semantics(id: nanatype_style::PartId, shared: &PartContract) -> PartContract {
    // Shared-name exports must remain fully compatible with the builtin
    // vocabulary, including availability, states, attributes, and shader
    // grants. Only the owning template contract ID changes.
    let mut contract = shared.clone();
    contract.id = id;
    contract
}

fn validate_binding_kind(
    part: &str,
    kind: TemplatePartKind,
    shared: Option<&PartContract>,
) -> Result<PartRole, TemplatePartContractError> {
    if kind == TemplatePartKind::HostRoot {
        return Err(TemplatePartContractError::HostRootNotExportable {
            part: part.to_owned(),
            kind,
        });
    }
    if let Some(shared) = shared {
        if !kind_supports_role(kind, shared.role) {
            return Err(
                TemplatePartContractError::IncompatibleWithSharedVocabulary {
                    part: part.to_owned(),
                    kind,
                    role: shared.role,
                },
            );
        }
        return Ok(shared.role);
    }
    Ok(role_for_kind(kind))
}

fn role_for_kind(kind: TemplatePartKind) -> PartRole {
    match kind {
        TemplatePartKind::Layout | TemplatePartKind::ComponentRoot => PartRole::Slot,
        TemplatePartKind::Surface => PartRole::Surface,
        TemplatePartKind::Text => PartRole::Text,
        TemplatePartKind::Media => PartRole::Media,
        TemplatePartKind::HostRoot => PartRole::Root,
    }
}

fn kind_supports_role(kind: TemplatePartKind, role: PartRole) -> bool {
    match role {
        PartRole::Root | PartRole::Control => false,
        PartRole::Surface => kind == TemplatePartKind::Surface,
        PartRole::Header | PartRole::Body | PartRole::Item | PartRole::Slot => {
            matches!(
                kind,
                TemplatePartKind::Layout | TemplatePartKind::ComponentRoot
            )
        }
        PartRole::Text => kind == TemplatePartKind::Text,
        PartRole::Media => kind == TemplatePartKind::Media,
        PartRole::Track | PartRole::Fill => kind == TemplatePartKind::Surface,
        PartRole::Decoration => {
            matches!(kind, TemplatePartKind::Surface | TemplatePartKind::Media)
        }
    }
}

fn template_kind_capabilities(kind: TemplatePartKind) -> Capabilities {
    match kind {
        TemplatePartKind::Layout => Capabilities::empty().with(CapabilityGroup::Motion),
        TemplatePartKind::Surface => Capabilities::empty()
            .with(CapabilityGroup::Frame)
            .with(CapabilityGroup::Shader)
            .with(CapabilityGroup::Material),
        TemplatePartKind::Text => Capabilities::empty()
            .with(CapabilityGroup::Material)
            .with(CapabilityGroup::Shader),
        TemplatePartKind::Media => Capabilities::empty()
            .with(CapabilityGroup::Frame)
            .with(CapabilityGroup::Material)
            .with(CapabilityGroup::Shader),
        TemplatePartKind::ComponentRoot => Capabilities::empty(),
        TemplatePartKind::HostRoot => Capabilities::empty(),
    }
}

fn builtin_registry() -> &'static PartRegistry {
    static BUILTIN: OnceLock<PartRegistry> = OnceLock::new();
    BUILTIN.get_or_init(PartRegistry::builtin)
}

pub(crate) fn shared_template_part(name: &str) -> Option<&'static PartContract> {
    let builtin = builtin_registry();
    let shared_id = builtin.shared_template_contract()?;
    builtin.part_by_name(shared_id, name)
}

pub(crate) fn shared_part_is_repeatable(name: &str) -> bool {
    shared_template_part(name).is_some_and(|part| part.availability.repeatable)
}

pub(crate) fn roles_for_kind(
    name: &str,
    kind: TemplatePartKind,
) -> Result<PartRole, TemplatePartContractError> {
    let shared = shared_template_part(name);
    validate_binding_kind(name, kind, shared)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn part_name_grammar_is_lowercase_kebab_and_bounded() {
        assert!(valid_template_part_name("value"));
        assert!(valid_template_part_name("media-2"));
        assert!(valid_template_part_name(&format!("a{}", "b".repeat(31))));
        for invalid in [
            "",
            "Value",
            "media_name",
            "-media",
            "1media",
            "media/part",
            "root",
            &format!("a{}", "b".repeat(32)),
        ] {
            assert!(!valid_template_part_name(invalid), "{invalid}");
        }
    }
}
