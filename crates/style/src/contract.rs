use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

use crate::selector::PART_ATTRIBUTE;

pub const TEMPLATE_TAG: &str = "template";
pub const SHARED_TEMPLATE_IDENTITY: &str = "nanatype.template.shared";
pub const TEMPLATE_ATTRIBUTE: &str = "data-template";

const DENSITY_VALUES: &[&str] = &["compact", "normal", "roomy"];
const PROGRESS_VARIANT_VALUES: &[&str] = &["bar", "ring"];

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ContractId {
    /// Canonical CSS type selector used by NanaUI's parsed selector AST.
    pub tag: Arc<str>,
    /// Stable contract identity. Registered template identities are canonical
    /// `data-template` values and must be unique.
    pub identity: Arc<str>,
    pub version: u32,
}

impl ContractId {
    pub fn new(tag: impl Into<Arc<str>>, identity: impl Into<Arc<str>>, version: u32) -> Self {
        Self {
            tag: tag.into(),
            identity: identity.into(),
            version,
        }
    }

    pub fn template(template_id: &str, version: u32) -> Result<Self, ContractError> {
        if !valid_template_id(template_id) {
            return Err(ContractError::InvalidTemplateId(template_id.to_owned()));
        }
        Ok(Self::new(TEMPLATE_TAG, template_id, version))
    }

    pub fn is_template(&self) -> bool {
        self.tag.as_ref() == TEMPLATE_TAG
    }

    pub fn is_shared_template(&self) -> bool {
        self.is_template() && self.identity.as_ref() == SHARED_TEMPLATE_IDENTITY
    }

    pub fn part(&self, name: impl Into<Arc<str>>) -> PartId {
        PartId::new(self.clone(), name)
    }
}

impl fmt::Display for ContractId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{} [{}@{}]",
            self.tag, self.identity, self.version
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PartId {
    pub contract: ContractId,
    pub name: Arc<str>,
}

impl PartId {
    pub fn new(contract: ContractId, name: impl Into<Arc<str>>) -> Self {
        Self {
            contract,
            name: name.into(),
        }
    }

    pub fn contract(&self) -> &ContractId {
        &self.contract
    }

    pub fn name(&self) -> &str {
        &self.name
    }
}

impl fmt::Display for PartId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{}[{}={}]",
            self.contract.tag, PART_ATTRIBUTE, self.name
        )
    }
}

/// Capability groups gate NanaType-specific `-nt-*` operations only.
///
/// Standard NanaUI/CSS properties are intentionally not reclassified here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CapabilityGroup {
    Frame,
    Decor,
    Shader,
    Material,
    Motion,
    Contour,
    Motif,
}

/// Part-local compositing layers granted to `-nt-shader` declarations.
///
/// The `Shader` capability alone is not enough: a layout part cannot receive
/// pixels, and text/body parts cannot be replaced as self-drawn artwork.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct ShaderGrants(u8);

impl ShaderGrants {
    pub const NONE: Self = Self(0);
    pub const FILL: Self = Self(1 << 0);
    pub const BORDER: Self = Self(1 << 1);
    pub const OVERLAY: Self = Self(1 << 2);
    pub const MASK: Self = Self(1 << 3);
    pub const ARTWORK: Self = Self(1 << 4);
    pub const ALL: Self =
        Self(Self::FILL.0 | Self::BORDER.0 | Self::OVERLAY.0 | Self::MASK.0 | Self::ARTWORK.0);

    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    pub const fn grants(self, target: crate::op::ShaderTarget) -> bool {
        let bit = match target {
            crate::op::ShaderTarget::Fill => Self::FILL,
            crate::op::ShaderTarget::Border => Self::BORDER,
            crate::op::ShaderTarget::Overlay => Self::OVERLAY,
            crate::op::ShaderTarget::Mask => Self::MASK,
            crate::op::ShaderTarget::Artwork => Self::ARTWORK,
        };
        self.contains(bit)
    }
}

impl CapabilityGroup {
    pub const ALL: [Self; 7] = [
        Self::Frame,
        Self::Decor,
        Self::Shader,
        Self::Material,
        Self::Motion,
        Self::Contour,
        Self::Motif,
    ];

    const fn bit(self) -> u16 {
        1_u16 << (self as u16)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Capabilities(u16);

impl Capabilities {
    pub const NONE: Self = Self(0);

    pub const fn empty() -> Self {
        Self::NONE
    }

    pub const fn all() -> Self {
        Self((1_u16 << CapabilityGroup::ALL.len()) - 1)
    }

    pub const fn with(self, group: CapabilityGroup) -> Self {
        Self(self.0 | group.bit())
    }

    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    pub const fn contains(self, group: CapabilityGroup) -> bool {
        self.0 & group.bit() != 0
    }

    pub fn insert(&mut self, group: CapabilityGroup) {
        self.0 |= group.bit();
    }

    pub fn groups(self) -> impl Iterator<Item = CapabilityGroup> {
        CapabilityGroup::ALL
            .into_iter()
            .filter(move |group| self.contains(*group))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PartRole {
    Root,
    Surface,
    Header,
    Body,
    Text,
    Media,
    Track,
    Fill,
    Decoration,
    Control,
    Item,
    Slot,
}

impl PartRole {
    pub const fn default_capabilities(self) -> Capabilities {
        use CapabilityGroup::*;
        match self {
            Self::Root => Capabilities::empty().with(Motion),
            Self::Surface => Capabilities::empty()
                .with(Frame)
                .with(Decor)
                .with(Shader)
                .with(Material)
                .with(Motion)
                .with(Contour)
                .with(Motif),
            Self::Header | Self::Body | Self::Item | Self::Slot => Capabilities::empty()
                .with(Shader)
                .with(Material)
                .with(Motion),
            Self::Text => Capabilities::empty()
                .with(Shader)
                .with(Material)
                .with(Motion),
            Self::Media => Capabilities::empty()
                .with(Frame)
                .with(Shader)
                .with(Material)
                .with(Motion)
                .with(Contour),
            Self::Track | Self::Fill => Capabilities::empty()
                .with(Shader)
                .with(Material)
                .with(Motion)
                .with(Contour)
                .with(Motif),
            Self::Decoration => Capabilities::empty()
                .with(Frame)
                .with(Decor)
                .with(Shader)
                .with(Material)
                .with(Motion)
                .with(Contour)
                .with(Motif),
            Self::Control => Capabilities::empty()
                .with(Frame)
                .with(Shader)
                .with(Material)
                .with(Motion),
        }
    }

    const fn default_accepts_nested_contracts(self) -> bool {
        matches!(
            self,
            Self::Root | Self::Surface | Self::Header | Self::Body | Self::Item | Self::Track
        )
    }
}

/// Semantic safety metadata used by the compiler to reject declarations that
/// would alter host-owned interaction, hide protected content, or make
/// protected regions transparent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PartSafety {
    /// The part carries host-visible textual or otherwise semantic content.
    pub content: bool,
    /// The part owns input, focus, or activation behavior.
    pub interactive: bool,
    /// Styles may suppress this part when it is purely decorative.
    pub hideable: bool,
    /// The part is a required visual/structural region that cannot be removed.
    pub protected_region: bool,
}

impl PartSafety {
    pub const fn new(
        content: bool,
        interactive: bool,
        hideable: bool,
        protected_region: bool,
    ) -> Self {
        Self {
            content,
            interactive,
            hideable,
            protected_region,
        }
    }

    pub const fn protected() -> Self {
        Self::new(false, false, false, true)
    }

    pub const fn content() -> Self {
        Self::new(true, false, false, true)
    }

    pub const fn interactive() -> Self {
        Self::new(true, true, false, true)
    }

    pub const fn hideable_decoration() -> Self {
        Self::new(false, false, true, false)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PartPresence {
    Required,
    Conditional,
    Optional,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PartAvailability {
    pub presence: PartPresence,
    pub repeatable: bool,
}

impl PartAvailability {
    pub const REQUIRED: Self = Self {
        presence: PartPresence::Required,
        repeatable: false,
    };
    pub const CONDITIONAL: Self = Self {
        presence: PartPresence::Conditional,
        repeatable: false,
    };
    pub const OPTIONAL: Self = Self {
        presence: PartPresence::Optional,
        repeatable: false,
    };
    pub const REPEATABLE: Self = Self {
        presence: PartPresence::Optional,
        repeatable: true,
    };
    pub const REQUIRED_REPEATABLE: Self = Self {
        presence: PartPresence::Required,
        repeatable: true,
    };

    pub const fn repeatable(presence: PartPresence) -> Self {
        Self {
            presence,
            repeatable: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParentRule {
    /// This part is the contract root and cannot be nested within the contract.
    Root,
    /// The part may appear below any other part in the same contract.
    Any,
    /// The immediate same-contract parent must be one of these part names.
    OneOf(Arc<[Arc<str>]>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StateKind {
    RoleId,
    Choice(Arc<[Arc<str>]>),
    Bool,
    TokenList,
}

impl StateKind {
    fn accepts_scalar(&self, value: &str) -> bool {
        match self {
            Self::RoleId | Self::TokenList => valid_role_id(value),
            Self::Choice(values) => values.iter().any(|candidate| candidate.as_ref() == value),
            Self::Bool => matches!(value, "true" | "false" | "1" | "0"),
        }
    }

    fn accepts_value(&self, value: &str) -> bool {
        match self {
            Self::RoleId | Self::Choice(_) | Self::Bool => self.accepts_scalar(value),
            Self::TokenList => {
                !value.is_empty()
                    && value
                        .split_whitespace()
                        .all(|token| self.accepts_scalar(token))
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StateContract {
    pub name: Arc<str>,
    pub kind: StateKind,
}

impl StateContract {
    fn new(name: &str, kind: StateKind) -> Self {
        Self {
            name: Arc::from(name),
            kind,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PartContract {
    pub id: PartId,
    pub role: PartRole,
    pub availability: PartAvailability,
    pub capabilities: Capabilities,
    /// Exact part-local WGSL layers permitted by this contract.
    pub shader_grants: ShaderGrants,
    pub parent: ParentRule,
    pub accepts_nested_contracts: bool,
    pub states: Arc<[StateContract]>,
    pub safety: PartSafety,
    /// Explicit public attributes other than the universal `part` attribute.
    /// Template contracts automatically declare `data-template`.
    pub public_attributes: Arc<[Arc<str>]>,
}

impl PartContract {
    pub fn new(id: PartId, role: PartRole, availability: PartAvailability) -> Self {
        let hideable =
            role == PartRole::Decoration && availability.presence != PartPresence::Required;
        let safety = if hideable {
            PartSafety::hideable_decoration()
        } else if role == PartRole::Control {
            PartSafety::interactive()
        } else if matches!(role, PartRole::Text | PartRole::Body | PartRole::Item) {
            PartSafety::content()
        } else {
            PartSafety::protected()
        };
        let template_attributes: Arc<[Arc<str>]> = if id.contract.is_template() {
            Arc::from([Arc::<str>::from(TEMPLATE_ATTRIBUTE)])
        } else {
            Arc::from([])
        };
        let capabilities = role.default_capabilities();
        let shader_grants = default_shader_grants(id.name(), role, capabilities);
        let states: Arc<[StateContract]> = if id.contract.is_template() {
            Arc::from(common_states())
        } else {
            Arc::from([])
        };
        Self {
            id,
            role,
            availability,
            capabilities,
            shader_grants,
            parent: ParentRule::Any,
            accepts_nested_contracts: role.default_accepts_nested_contracts(),
            states,
            safety,
            public_attributes: template_attributes,
        }
    }

    pub fn as_root(mut self) -> Self {
        self.parent = ParentRule::Root;
        self
    }

    pub fn with_parent(mut self, parent: impl Into<Arc<str>>) -> Self {
        self.parent = ParentRule::OneOf(Arc::from([parent.into()]));
        self
    }

    pub fn with_parents<I, S>(mut self, parents: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<Arc<str>>,
    {
        self.parent = ParentRule::OneOf(
            parents
                .into_iter()
                .map(Into::into)
                .collect::<Vec<_>>()
                .into(),
        );
        self
    }

    pub fn with_any_parent(mut self) -> Self {
        self.parent = ParentRule::Any;
        self
    }

    pub fn with_capabilities(mut self, capabilities: Capabilities) -> Self {
        self.capabilities = capabilities;
        if !capabilities.contains(CapabilityGroup::Shader) {
            self.shader_grants = ShaderGrants::NONE;
        }
        self
    }

    pub fn with_shader_grants(mut self, grants: ShaderGrants) -> Self {
        self.shader_grants = if self.capabilities.contains(CapabilityGroup::Shader) {
            grants
        } else {
            ShaderGrants::NONE
        };
        self
    }

    pub fn with_nested_contracts(mut self, accepts: bool) -> Self {
        self.accepts_nested_contracts = accepts;
        self
    }

    pub fn with_states(mut self, states: Arc<[StateContract]>) -> Self {
        self.states = states;
        self
    }

    pub fn with_safety(mut self, safety: PartSafety) -> Self {
        self.safety = safety;
        self
    }

    pub fn with_public_attribute(mut self, attribute: impl Into<Arc<str>>) -> Self {
        let attribute = attribute.into();
        if !self
            .public_attributes
            .iter()
            .any(|existing| existing.as_ref() == attribute.as_ref())
        {
            let mut attributes = self.public_attributes.to_vec();
            attributes.push(attribute);
            self.public_attributes = attributes.into();
        }
        self
    }

    pub fn supports(&self, group: CapabilityGroup) -> bool {
        self.capabilities.contains(group)
    }

    pub fn supports_shader_layer(&self, target: crate::op::ShaderTarget) -> bool {
        self.shader_grants.grants(target)
    }

    pub fn is_compatible_with(&self, other: &Self) -> bool {
        self.id.name == other.id.name
            && self.role == other.role
            && self.availability == other.availability
            && self.capabilities == other.capabilities
            && self.shader_grants == other.shader_grants
            && self.parent == other.parent
            && self.accepts_nested_contracts == other.accepts_nested_contracts
            && self.states == other.states
            && self.safety == other.safety
            && self.public_attributes == other.public_attributes
    }

    pub fn is_public_attribute(&self, name: &str) -> bool {
        self.public_attributes
            .iter()
            .any(|attribute| attribute.eq_ignore_ascii_case(name))
    }

    pub fn state(&self, name: &str) -> Option<&StateContract> {
        self.states.iter().find(|state| state.name.as_ref() == name)
    }
}

fn default_shader_grants(
    part_name: &str,
    role: PartRole,
    capabilities: Capabilities,
) -> ShaderGrants {
    if !capabilities.contains(CapabilityGroup::Shader) {
        return ShaderGrants::NONE;
    }
    use ShaderGrants as G;
    match part_name {
        "decor" => G::ALL,
        "backdrop" | "reply-rule" | "separator" => G::FILL.union(G::OVERLAY).union(G::MASK),
        "box" | "panel" | "bubble" | "nameplate-surface" | "search-field" | "search-toggle"
        | "event-badge" => G::FILL.union(G::BORDER).union(G::OVERLAY).union(G::MASK),
        "tail" => G::FILL.union(G::BORDER).union(G::OVERLAY).union(G::MASK),
        "portrait" | "reply-avatar" | "avatar" => {
            G::FILL.union(G::BORDER).union(G::OVERLAY).union(G::MASK)
        }
        "continue" => G::OVERLAY,
        "body" | "reply-name" | "reply-text" | "nameplate-text" | "title-text" | "name-text"
        | "event-icon" | "continue-mark" => G::OVERLAY.union(G::MASK),
        _ => match role {
            PartRole::Surface
            | PartRole::Media
            | PartRole::Track
            | PartRole::Fill
            | PartRole::Decoration => G::FILL.union(G::OVERLAY).union(G::MASK),
            PartRole::Text
            | PartRole::Header
            | PartRole::Body
            | PartRole::Item
            | PartRole::Slot
            | PartRole::Control => G::OVERLAY.union(G::MASK),
            PartRole::Root => G::NONE,
        },
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PartNode {
    pub part: PartId,
    pub states: BTreeMap<String, String>,
    pub attrs: BTreeMap<String, String>,
    pub children: Vec<PartNode>,
}

impl PartNode {
    pub fn new(part: PartId) -> Self {
        Self {
            part,
            states: BTreeMap::new(),
            attrs: BTreeMap::new(),
            children: Vec::new(),
        }
    }

    pub fn with_state(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.states.insert(name.into(), value.into());
        self
    }

    pub fn with_attr(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.attrs.insert(name.into(), value.into());
        self
    }

    pub fn with_states(mut self, states: BTreeMap<String, String>) -> Self {
        self.states = states;
        self
    }

    pub fn with_children(mut self, children: impl IntoIterator<Item = PartNode>) -> Self {
        self.children.extend(children);
        self
    }

    pub fn push_child(&mut self, child: PartNode) {
        self.children.push(child);
    }

    pub fn attribute(&self, name: &str) -> Option<&str> {
        if name.eq_ignore_ascii_case(PART_ATTRIBUTE) {
            return Some(self.part.name());
        }
        if name.eq_ignore_ascii_case(TEMPLATE_ATTRIBUTE) && self.part.contract.is_template() {
            return Some(self.part.contract.identity.as_ref());
        }
        if let Some(value) = self.attrs.get(name) {
            return Some(value);
        }
        name.strip_prefix("data-")
            .and_then(|state| self.states.get(state))
            .map(String::as_str)
    }

    pub fn state_is_enabled(&self, name: &str) -> bool {
        self.states.get(name).is_some_and(|value| {
            !matches!(
                value.trim().to_ascii_lowercase().as_str(),
                "" | "false" | "0" | "off" | "none"
            )
        })
    }

    pub(crate) fn class_tokens(&self) -> impl Iterator<Item = &str> {
        self.attrs
            .get("class")
            .into_iter()
            .flat_map(|classes| classes.split_whitespace())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PartTree {
    pub root: PartNode,
}

impl PartTree {
    pub fn new(root: PartNode) -> Self {
        Self { root }
    }

    /// Each of `nodes` inside the one before, and the path of the innermost.
    pub fn chain(nodes: impl IntoIterator<Item = PartNode>) -> Option<(Self, Vec<usize>)> {
        let mut nodes = nodes.into_iter();
        let mut tree = Self::new(nodes.next()?);
        let mut path = Vec::new();
        let mut cursor = &mut tree.root;
        for node in nodes {
            path.push(cursor.children.len());
            cursor.children.push(node);
            cursor = cursor.children.last_mut().expect("just pushed");
        }
        Some((tree, path))
    }

    pub fn node_at(&self, path: &[usize]) -> Option<&PartNode> {
        let mut node = &self.root;
        for &index in path {
            node = node.children.get(index)?;
        }
        Some(node)
    }

    pub fn parent_and_index<'a>(&'a self, path: &[usize]) -> Option<(&'a PartNode, usize)> {
        let (&child_index, parent_path) = path.split_last()?;
        Some((self.node_at(parent_path)?, child_index))
    }

    pub fn paths_to_part(&self, part: &PartId) -> Vec<Vec<usize>> {
        let mut paths = Vec::new();
        collect_paths(&self.root, part, &mut Vec::new(), &mut paths);
        paths
    }
}

fn collect_paths(
    node: &PartNode,
    wanted: &PartId,
    path: &mut Vec<usize>,
    out: &mut Vec<Vec<usize>>,
) {
    if &node.part == wanted {
        out.push(path.clone());
    }
    for (index, child) in node.children.iter().enumerate() {
        path.push(index);
        collect_paths(child, wanted, path, out);
        path.pop();
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ContractError {
    InvalidTag(String),
    InvalidIdentity,
    InvalidTemplateId(String),
    DuplicateTag(String),
    DuplicateIdentity(String, u32),
    EmptyContract,
    PartContractMismatch(PartId),
    DuplicatePart(Arc<str>),
    MissingRoot,
    MultipleRoots,
    InvalidRoot(PartId),
    MissingParent { part: Arc<str>, parent: Arc<str> },
    ParentCycle(Arc<str>),
    IncompatibleSharedPart { template: Arc<str>, part: Arc<str> },
}

impl fmt::Display for ContractError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidTag(tag) => write!(formatter, "invalid canonical contract tag `{tag}`"),
            Self::InvalidIdentity => formatter.write_str("contract identity is empty"),
            Self::InvalidTemplateId(id) => {
                write!(formatter, "invalid template contract identity `{id}`")
            }
            Self::DuplicateTag(tag) => {
                write!(formatter, "contract tag `{tag}` is already registered")
            }
            Self::DuplicateIdentity(identity, version) => write!(
                formatter,
                "contract identity `{identity}` version {version} is already registered"
            ),
            Self::EmptyContract => formatter.write_str("contract must declare at least one part"),
            Self::PartContractMismatch(part) => {
                write!(formatter, "part `{part}` belongs to a different contract")
            }
            Self::DuplicatePart(name) => write!(formatter, "duplicate part `{name}`"),
            Self::MissingRoot => formatter.write_str("contract has no root part"),
            Self::MultipleRoots => formatter.write_str("contract has more than one root part"),
            Self::InvalidRoot(part) => {
                write!(
                    formatter,
                    "root part `{}` must be named `root`, required, and non-repeatable",
                    part.name()
                )
            }
            Self::MissingParent { part, parent } => {
                write!(formatter, "part `{part}` names missing parent `{parent}`")
            }
            Self::ParentCycle(name) => {
                write!(formatter, "part `{name}` is in a parent cycle")
            }
            Self::IncompatibleSharedPart { template, part } => write!(
                formatter,
                "template `{template}` part `{part}` is incompatible with the shared template vocabulary"
            ),
        }
    }
}

impl std::error::Error for ContractError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidationError {
    pub contract: ContractId,
    pub path: Vec<usize>,
    pub message: String,
}

impl fmt::Display for ValidationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{} at {:?}: {}",
            self.contract, self.path, self.message
        )
    }
}

#[derive(Debug, Clone)]
struct ContractEntry {
    parts: BTreeMap<Arc<str>, PartContract>,
    order: Vec<Arc<str>>,
}

#[derive(Debug, Clone)]
pub struct PartRegistry {
    contracts: BTreeMap<ContractId, ContractEntry>,
    by_tag: BTreeMap<Arc<str>, Vec<ContractId>>,
    by_identity: BTreeMap<(Arc<str>, Arc<str>), ContractId>,
}

impl Default for PartRegistry {
    fn default() -> Self {
        Self::builtin()
    }
}

impl PartRegistry {
    pub fn empty() -> Self {
        Self {
            contracts: BTreeMap::new(),
            by_tag: BTreeMap::new(),
            by_identity: BTreeMap::new(),
        }
    }

    pub fn builtin() -> Self {
        let mut registry = Self::empty();
        let common = Arc::<[StateContract]>::from(common_states());
        let list_item = Arc::<[StateContract]>::from(list_item_states());
        let progress = Arc::<[StateContract]>::from(progress_states());

        register_builtin(
            &mut registry,
            "nana-frame",
            "nanatype.skin-kit.frame",
            &common,
            &[
                bp_root(),
                bp_under(
                    "surface",
                    PartRole::Surface,
                    PartAvailability::REQUIRED,
                    "root",
                ),
                bp_under(
                    "content",
                    PartRole::Body,
                    PartAvailability::CONDITIONAL,
                    "surface",
                ),
                bp_under(
                    "decor",
                    PartRole::Decoration,
                    PartAvailability::CONDITIONAL,
                    "surface",
                ),
            ],
        );
        register_builtin(
            &mut registry,
            "nana-panel",
            "nanatype.skin-kit.panel",
            &common,
            &[
                bp_root(),
                bp_under(
                    "surface",
                    PartRole::Surface,
                    PartAvailability::REQUIRED,
                    "root",
                ),
                bp_under(
                    "header",
                    PartRole::Header,
                    PartAvailability::CONDITIONAL,
                    "surface",
                ),
                bp_under(
                    "title",
                    PartRole::Text,
                    PartAvailability::CONDITIONAL,
                    "header",
                ),
                bp_under(
                    "body",
                    PartRole::Body,
                    PartAvailability::CONDITIONAL,
                    "surface",
                ),
                bp_under(
                    "footer",
                    PartRole::Body,
                    PartAvailability::CONDITIONAL,
                    "surface",
                ),
                bp_under(
                    "decor",
                    PartRole::Decoration,
                    PartAvailability::CONDITIONAL,
                    "surface",
                ),
            ],
        );
        register_builtin(
            &mut registry,
            "nana-card",
            "nanatype.skin-kit.card",
            &common,
            &[
                bp_root(),
                bp_under(
                    "surface",
                    PartRole::Surface,
                    PartAvailability::REQUIRED,
                    "root",
                ),
                bp_under(
                    "header",
                    PartRole::Header,
                    PartAvailability::CONDITIONAL,
                    "surface",
                ),
                bp_under(
                    "leading",
                    PartRole::Media,
                    PartAvailability::CONDITIONAL,
                    "header",
                ),
                bp_under(
                    "title",
                    PartRole::Text,
                    PartAvailability::CONDITIONAL,
                    "header",
                ),
                bp_under(
                    "trailing",
                    PartRole::Slot,
                    PartAvailability::CONDITIONAL,
                    "header",
                ),
                bp_under(
                    "body",
                    PartRole::Body,
                    PartAvailability::CONDITIONAL,
                    "surface",
                ),
                bp_under(
                    "footer",
                    PartRole::Body,
                    PartAvailability::CONDITIONAL,
                    "surface",
                ),
                bp_under(
                    "decor",
                    PartRole::Decoration,
                    PartAvailability::CONDITIONAL,
                    "surface",
                ),
            ],
        );
        register_builtin(
            &mut registry,
            "nana-badge",
            "nanatype.skin-kit.badge",
            &common,
            &[
                bp_root(),
                bp_under(
                    "surface",
                    PartRole::Surface,
                    PartAvailability::REQUIRED,
                    "root",
                ),
                bp_under(
                    "leading",
                    PartRole::Media,
                    PartAvailability::CONDITIONAL,
                    "surface",
                ),
                bp_under(
                    "label",
                    PartRole::Text,
                    PartAvailability::CONDITIONAL,
                    "surface",
                ),
                bp_under(
                    "decor",
                    PartRole::Decoration,
                    PartAvailability::CONDITIONAL,
                    "surface",
                ),
            ],
        );
        register_builtin(
            &mut registry,
            "nana-progress",
            "nanatype.skin-kit.progress",
            &progress,
            &[
                bp_root(),
                bp_under(
                    "surface",
                    PartRole::Surface,
                    PartAvailability::REQUIRED,
                    "root",
                ),
                bp_under(
                    "track",
                    PartRole::Track,
                    PartAvailability::CONDITIONAL,
                    "surface",
                ),
                bp_under(
                    "fill",
                    PartRole::Fill,
                    PartAvailability::CONDITIONAL,
                    "track",
                ),
                bp_under(
                    "ring",
                    PartRole::Track,
                    PartAvailability::CONDITIONAL,
                    "surface",
                ),
                bp_under(
                    "decor",
                    PartRole::Decoration,
                    PartAvailability::CONDITIONAL,
                    "surface",
                ),
            ],
        );
        register_builtin(
            &mut registry,
            "nana-divider",
            "nanatype.skin-kit.divider",
            &common,
            &[
                bp_root(),
                bp_under(
                    "surface",
                    PartRole::Surface,
                    PartAvailability::REQUIRED,
                    "root",
                ),
                bp_under(
                    "decor",
                    PartRole::Decoration,
                    PartAvailability::CONDITIONAL,
                    "surface",
                ),
            ],
        );
        register_builtin(
            &mut registry,
            "nana-avatar",
            "nanatype.skin-kit.avatar",
            &common,
            &[
                bp_root(),
                bp_under(
                    "surface",
                    PartRole::Surface,
                    PartAvailability::REQUIRED,
                    "root",
                ),
                bp_under(
                    "picture",
                    PartRole::Media,
                    PartAvailability::CONDITIONAL,
                    "surface",
                ),
                bp_under(
                    "fallback",
                    PartRole::Text,
                    PartAvailability::CONDITIONAL,
                    "surface",
                ),
                bp_under(
                    "ring",
                    PartRole::Track,
                    PartAvailability::CONDITIONAL,
                    "surface",
                ),
                bp_under(
                    "decor",
                    PartRole::Decoration,
                    PartAvailability::CONDITIONAL,
                    "surface",
                ),
            ],
        );
        register_builtin(
            &mut registry,
            "nana-header",
            "nanatype.skin-kit.header",
            &common,
            &[
                bp_root(),
                bp_under(
                    "surface",
                    PartRole::Surface,
                    PartAvailability::REQUIRED,
                    "root",
                ),
                bp_under(
                    "leading",
                    PartRole::Media,
                    PartAvailability::CONDITIONAL,
                    "surface",
                ),
                bp_under(
                    "titles",
                    PartRole::Body,
                    PartAvailability::CONDITIONAL,
                    "surface",
                ),
                bp_under(
                    "title",
                    PartRole::Text,
                    PartAvailability::CONDITIONAL,
                    "titles",
                ),
                bp_under(
                    "subtitle",
                    PartRole::Text,
                    PartAvailability::CONDITIONAL,
                    "titles",
                ),
                bp_under(
                    "trailing",
                    PartRole::Slot,
                    PartAvailability::CONDITIONAL,
                    "surface",
                ),
                bp_under(
                    "body",
                    PartRole::Body,
                    PartAvailability::CONDITIONAL,
                    "surface",
                ),
                bp_under(
                    "decor",
                    PartRole::Decoration,
                    PartAvailability::CONDITIONAL,
                    "surface",
                ),
            ],
        );
        register_builtin(
            &mut registry,
            "nana-list-item",
            "nanatype.skin-kit.list-item",
            &list_item,
            &[
                bp_root(),
                bp_under(
                    "surface",
                    PartRole::Surface,
                    PartAvailability::REQUIRED,
                    "root",
                ),
                bp_under(
                    "leading",
                    PartRole::Media,
                    PartAvailability::CONDITIONAL,
                    "surface",
                ),
                bp_under(
                    "content",
                    PartRole::Body,
                    PartAvailability::CONDITIONAL,
                    "surface",
                ),
                bp_under(
                    "title",
                    PartRole::Text,
                    PartAvailability::CONDITIONAL,
                    "content",
                ),
                bp_under(
                    "subtitle",
                    PartRole::Text,
                    PartAvailability::CONDITIONAL,
                    "content",
                ),
                bp_under(
                    "body",
                    PartRole::Text,
                    PartAvailability::CONDITIONAL,
                    "content",
                ),
                bp_under(
                    "trailing",
                    PartRole::Slot,
                    PartAvailability::CONDITIONAL,
                    "surface",
                ),
                bp_under(
                    "decor",
                    PartRole::Decoration,
                    PartAvailability::CONDITIONAL,
                    "surface",
                ),
            ],
        );
        register_builtin(
            &mut registry,
            "nana-alert",
            "nanatype.skin-kit.alert",
            &common,
            &[
                bp_root(),
                bp_under(
                    "surface",
                    PartRole::Surface,
                    PartAvailability::REQUIRED,
                    "root",
                ),
                bp_under(
                    "stripe",
                    PartRole::Fill,
                    PartAvailability::CONDITIONAL,
                    "surface",
                ),
                bp_under(
                    "leading",
                    PartRole::Media,
                    PartAvailability::CONDITIONAL,
                    "surface",
                ),
                bp_under(
                    "content",
                    PartRole::Body,
                    PartAvailability::CONDITIONAL,
                    "surface",
                ),
                bp_under(
                    "title",
                    PartRole::Text,
                    PartAvailability::CONDITIONAL,
                    "content",
                ),
                bp_under(
                    "body",
                    PartRole::Text,
                    PartAvailability::CONDITIONAL,
                    "content",
                ),
                bp_under(
                    "trailing",
                    PartRole::Slot,
                    PartAvailability::CONDITIONAL,
                    "surface",
                ),
                bp_under(
                    "decor",
                    PartRole::Decoration,
                    PartAvailability::CONDITIONAL,
                    "surface",
                ),
            ],
        );
        register_builtin(
            &mut registry,
            "nana-stat",
            "nanatype.skin-kit.stat",
            &common,
            &[
                bp_root(),
                bp_under(
                    "surface",
                    PartRole::Surface,
                    PartAvailability::REQUIRED,
                    "root",
                ),
                bp_under(
                    "label",
                    PartRole::Text,
                    PartAvailability::CONDITIONAL,
                    "surface",
                ),
                bp_under(
                    "value",
                    PartRole::Text,
                    PartAvailability::CONDITIONAL,
                    "surface",
                ),
                bp_under(
                    "delta",
                    PartRole::Text,
                    PartAvailability::CONDITIONAL,
                    "surface",
                ),
                bp_under(
                    "trailing",
                    PartRole::Slot,
                    PartAvailability::CONDITIONAL,
                    "surface",
                ),
                bp_under(
                    "body",
                    PartRole::Body,
                    PartAvailability::CONDITIONAL,
                    "surface",
                ),
                bp_under(
                    "decor",
                    PartRole::Decoration,
                    PartAvailability::CONDITIONAL,
                    "surface",
                ),
            ],
        );
        register_builtin(
            &mut registry,
            "nana-canvas",
            "nanatype.skin-kit.canvas",
            &common,
            &[
                bp_root(),
                bp_under(
                    "surface",
                    PartRole::Surface,
                    PartAvailability::REQUIRED,
                    "root",
                ),
                bp_under(
                    "canvas",
                    PartRole::Media,
                    PartAvailability::CONDITIONAL,
                    "surface",
                ),
                bp_under(
                    "decor",
                    PartRole::Decoration,
                    PartAvailability::CONDITIONAL,
                    "surface",
                ),
            ],
        );

        register_dialogue(&mut registry);
        register_history(&mut registry);
        register_shared_template(&mut registry);
        registry
    }

    pub fn register_contract<I>(
        &mut self,
        contract: ContractId,
        parts: I,
    ) -> Result<(), ContractError>
    where
        I: IntoIterator<Item = PartContract>,
    {
        if !valid_tag(&contract.tag) {
            return Err(ContractError::InvalidTag(contract.tag.to_string()));
        }
        if contract.identity.is_empty() {
            return Err(ContractError::InvalidIdentity);
        }
        if !contract.is_template() && self.by_tag.contains_key(&contract.tag) {
            return Err(ContractError::DuplicateTag(contract.tag.to_string()));
        }
        if let Some(existing) = self
            .by_identity
            .get(&(contract.tag.clone(), contract.identity.clone()))
        {
            return Err(ContractError::DuplicateIdentity(
                contract.identity.to_string(),
                existing.version,
            ));
        }

        let mut by_name = BTreeMap::new();
        let mut order = Vec::new();
        for part in parts {
            if part.id.contract != contract {
                return Err(ContractError::PartContractMismatch(part.id));
            }
            let name = Arc::clone(&part.id.name);
            if by_name.insert(name.clone(), part).is_some() {
                return Err(ContractError::DuplicatePart(name));
            }
            order.push(name);
        }
        if by_name.is_empty() {
            return Err(ContractError::EmptyContract);
        }

        let roots: Vec<_> = by_name
            .values()
            .filter(|part| part.parent == ParentRule::Root)
            .collect();
        if roots.is_empty() {
            return Err(ContractError::MissingRoot);
        }
        if roots.len() != 1 {
            return Err(ContractError::MultipleRoots);
        }
        let root = roots[0];
        if root.id.name.as_ref() != "root"
            || root.role != PartRole::Root
            || root.availability != PartAvailability::REQUIRED
        {
            return Err(ContractError::InvalidRoot(root.id.clone()));
        }
        for part in by_name.values() {
            if let ParentRule::OneOf(parents) = &part.parent {
                if parents.is_empty() {
                    return Err(ContractError::MissingParent {
                        part: Arc::clone(&part.id.name),
                        parent: Arc::from("<empty>"),
                    });
                }
                for parent in parents.iter() {
                    if !by_name.contains_key(parent) {
                        return Err(ContractError::MissingParent {
                            part: Arc::clone(&part.id.name),
                            parent: Arc::clone(parent),
                        });
                    }
                    if parent == &part.id.name {
                        return Err(ContractError::ParentCycle(Arc::clone(&part.id.name)));
                    }
                }
            }
            if has_parent_cycle(&part.id.name, &by_name) {
                return Err(ContractError::ParentCycle(Arc::clone(&part.id.name)));
            }
        }

        if contract.is_shared_template() {
            for (existing_id, entry) in &self.contracts {
                if !existing_id.is_template() || existing_id.is_shared_template() {
                    continue;
                }
                for part in entry.parts.values() {
                    if let Some(shared_part) = by_name.get(&part.id.name)
                        && !shared_part.is_compatible_with(part)
                    {
                        return Err(ContractError::IncompatibleSharedPart {
                            template: Arc::clone(&existing_id.identity),
                            part: Arc::clone(&part.id.name),
                        });
                    }
                }
            }
        } else if contract.is_template()
            && !contract.is_shared_template()
            && let Some(shared_id) = self.shared_template_contract().cloned()
            && let Some(shared) = self.contracts.get(&shared_id)
        {
            for part in by_name.values() {
                if let Some(shared_part) = shared.parts.get(&part.id.name)
                    && !shared_part.is_compatible_with(part)
                {
                    return Err(ContractError::IncompatibleSharedPart {
                        template: Arc::clone(&contract.identity),
                        part: Arc::clone(&part.id.name),
                    });
                }
            }
        }

        self.by_tag
            .entry(contract.tag.clone())
            .or_default()
            .push(contract.clone());
        self.by_identity.insert(
            (contract.tag.clone(), contract.identity.clone()),
            contract.clone(),
        );
        self.contracts.insert(
            contract,
            ContractEntry {
                parts: by_name,
                order,
            },
        );
        Ok(())
    }

    pub fn contract_id_by_tag(&self, tag: &str) -> Option<&ContractId> {
        let ids = self.by_tag.get(tag)?;
        (ids.len() == 1).then(|| &ids[0])
    }

    pub fn contracts_for_tag(&self, tag: &str) -> impl Iterator<Item = &ContractId> {
        self.by_tag.get(tag).into_iter().flat_map(|ids| ids.iter())
    }

    pub fn contract_id_by_identity(&self, identity: &str) -> Option<&ContractId> {
        self.by_identity
            .get(&(Arc::from(TEMPLATE_TAG), Arc::from(identity)))
            .or_else(|| {
                self.by_identity
                    .iter()
                    .find(|((_, id), _)| id.as_ref() == identity)
                    .map(|(_, contract)| contract)
            })
    }

    pub fn shared_template_contract(&self) -> Option<&ContractId> {
        self.by_identity
            .get(&(Arc::from(TEMPLATE_TAG), Arc::from(SHARED_TEMPLATE_IDENTITY)))
    }

    pub fn template_contract(&self, template_id: &str) -> Option<&ContractId> {
        self.by_identity
            .get(&(Arc::from(TEMPLATE_TAG), Arc::from(template_id)))
            .filter(|contract| contract.is_template())
    }

    pub fn template_contracts(&self) -> impl Iterator<Item = &ContractId> {
        self.by_tag
            .get(TEMPLATE_TAG)
            .into_iter()
            .flat_map(|ids| ids.iter())
            .filter(|contract| !contract.is_shared_template())
    }

    pub fn part(&self, part: &PartId) -> Option<&PartContract> {
        self.contracts
            .get(&part.contract)
            .and_then(|entry| entry.parts.get(&part.name))
    }

    pub fn part_by_name(&self, contract: &ContractId, name: &str) -> Option<&PartContract> {
        self.contracts
            .get(contract)
            .and_then(|entry| entry.parts.get(name))
    }

    pub fn has_part(&self, contract: &ContractId, name: &str) -> bool {
        self.part_by_name(contract, name).is_some()
    }

    /// The parts from the contract's root down to `name`, both included.
    /// This is the one place that says where a host part stands; empty when
    /// the contract has no such part.
    pub fn lineage(&self, contract: &ContractId, name: &str) -> Vec<PartId> {
        let mut lineage = Vec::new();
        let mut next = self.part_by_name(contract, name);
        // The registry refuses cycles, so this ends at the root.
        while let Some(part) = next {
            lineage.push(part.id.clone());
            next = match &part.parent {
                ParentRule::Root => None,
                ParentRule::Any => self.parts(contract).find(|p| p.parent == ParentRule::Root),
                ParentRule::OneOf(parents) => parents
                    .first()
                    .and_then(|parent| self.part_by_name(contract, parent)),
            };
        }
        lineage.reverse();
        lineage
    }

    /// One node for every part of `contract` that is `present`, each under
    /// the parent its contract names, all in `states`.
    pub fn skeleton(
        &self,
        contract: &ContractId,
        states: &BTreeMap<String, String>,
        present: impl Fn(&str) -> bool,
    ) -> Option<PartNode> {
        let parts: Vec<_> = self
            .parts(contract)
            .filter(|part| part.parent == ParentRule::Root || present(part.id.name()))
            .collect();
        let is_present = |name: &str| parts.iter().any(|part| part.id.name() == name);
        let root = parts.iter().find(|part| part.parent == ParentRule::Root)?;
        let parent_of = |part: &PartContract| match &part.parent {
            ParentRule::Root => None,
            ParentRule::Any => Some(root.id.name().to_owned()),
            ParentRule::OneOf(parents) => parents
                .iter()
                .find(|parent| is_present(parent))
                .map(|parent| parent.to_string()),
        };
        fn build(
            part: &PartContract,
            parts: &[&PartContract],
            states: &BTreeMap<String, String>,
            parent_of: &dyn Fn(&PartContract) -> Option<String>,
        ) -> PartNode {
            PartNode::new(part.id.clone())
                .with_states(states.clone())
                .with_children(
                    parts
                        .iter()
                        .filter(|child| parent_of(child).as_deref() == Some(part.id.name()))
                        .map(|child| build(child, parts, states, parent_of)),
                )
        }
        Some(build(root, &parts, states, &parent_of))
    }

    pub fn parts<'a>(
        &'a self,
        contract: &'a ContractId,
    ) -> impl Iterator<Item = &'a PartContract> + 'a {
        self.contracts
            .get(contract)
            .into_iter()
            .flat_map(|entry| entry.order.iter())
            .filter_map(|name| {
                self.contracts
                    .get(contract)
                    .and_then(|entry| entry.parts.get(name))
            })
    }

    pub fn contract_tags(&self) -> impl Iterator<Item = &str> {
        self.by_tag.keys().map(Arc::as_ref)
    }

    pub fn validate_tree(&self, tree: &PartTree) -> Result<(), Vec<ValidationError>> {
        let mut errors = Vec::new();
        self.validate_instance(&tree.root, &mut Vec::new(), &mut errors);
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }

    fn validate_instance(
        &self,
        root: &PartNode,
        path: &mut Vec<usize>,
        errors: &mut Vec<ValidationError>,
    ) {
        let contract = root.part.contract.clone();
        let Some(root_contract_part) = self.part(&root.part) else {
            errors.push(ValidationError {
                contract: contract.clone(),
                path: path.clone(),
                message: format!("unknown part `{}`", root.part),
            });
            return;
        };
        if root_contract_part.parent != ParentRule::Root {
            errors.push(ValidationError {
                contract: contract.clone(),
                path: path.clone(),
                message: format!(
                    "contract instance must start at root part, found `{}`",
                    root.part.name()
                ),
            });
        }

        let mut counts = BTreeMap::<Arc<str>, usize>::new();
        self.walk_contract_nodes(root, path, &contract, &mut counts, errors);
        let Some(entry) = self.contracts.get(&contract) else {
            return;
        };
        for part in entry.parts.values() {
            let count = counts.get(&part.id.name).copied().unwrap_or(0);
            if part.parent == ParentRule::Root
                && part.availability.presence == PartPresence::Required
                && count == 0
            {
                errors.push(ValidationError {
                    contract: contract.clone(),
                    path: Vec::new(),
                    message: format!("required part `{}` is absent", part.id.name),
                });
            }
            if matches!(part.parent, ParentRule::Any)
                && part.availability.presence == PartPresence::Required
                && count == 0
            {
                errors.push(ValidationError {
                    contract: contract.clone(),
                    path: Vec::new(),
                    message: format!("required part `{}` is absent", part.id.name),
                });
            }
            if matches!(part.parent, ParentRule::Any) && !part.availability.repeatable && count > 1
            {
                errors.push(ValidationError {
                    contract: contract.clone(),
                    path: Vec::new(),
                    message: format!(
                        "non-repeatable part `{}` occurs {count} times",
                        part.id.name
                    ),
                });
            }
        }
    }

    fn walk_contract_nodes(
        &self,
        node: &PartNode,
        path: &mut Vec<usize>,
        contract: &ContractId,
        counts: &mut BTreeMap<Arc<str>, usize>,
        errors: &mut Vec<ValidationError>,
    ) {
        let Some(part) = self.part(&node.part) else {
            errors.push(ValidationError {
                contract: contract.clone(),
                path: path.clone(),
                message: format!("unknown part `{}`", node.part),
            });
            return;
        };
        *counts.entry(Arc::clone(&node.part.name)).or_default() += 1;
        self.validate_node_metadata(node, part, path, errors);

        if let Some(entry) = self.contracts.get(contract) {
            let mut local_child_counts = BTreeMap::<&str, usize>::new();
            for child in &node.children {
                if &child.part.contract == contract {
                    *local_child_counts
                        .entry(child.part.name.as_ref())
                        .or_default() += 1;
                }
            }
            for child_contract in entry.parts.values() {
                let ParentRule::OneOf(parents) = &child_contract.parent else {
                    continue;
                };
                if !parents
                    .iter()
                    .any(|candidate| candidate.as_ref() == node.part.name())
                {
                    continue;
                }
                let count = local_child_counts
                    .get(child_contract.id.name.as_ref())
                    .copied()
                    .unwrap_or(0);
                if child_contract.availability.presence == PartPresence::Required && count == 0 {
                    errors.push(ValidationError {
                        contract: contract.clone(),
                        path: path.clone(),
                        message: format!(
                            "required child part `{}` is absent under `{}`",
                            child_contract.id.name,
                            node.part.name()
                        ),
                    });
                }
                if !child_contract.availability.repeatable && count > 1 {
                    errors.push(ValidationError {
                        contract: contract.clone(),
                        path: path.clone(),
                        message: format!(
                            "non-repeatable child part `{}` occurs {count} times under `{}`",
                            child_contract.id.name,
                            node.part.name()
                        ),
                    });
                }
            }
        }

        for (index, child) in node.children.iter().enumerate() {
            path.push(index);
            let child_part = self.part(&child.part);
            let child_is_contract_root =
                child_part.is_some_and(|child_part| child_part.parent == ParentRule::Root);
            if child_is_contract_root {
                if !part.accepts_nested_contracts {
                    errors.push(ValidationError {
                        contract: contract.clone(),
                        path: path.clone(),
                        message: format!(
                            "part `{}` does not accept nested contract `{}`",
                            node.part.name(),
                            child.part.contract
                        ),
                    });
                }
                self.validate_instance(child, path, errors);
            } else if &child.part.contract == contract {
                if let Some(child_part) = child_part {
                    if !parent_rule_allows(&child_part.parent, node.part.name()) {
                        errors.push(ValidationError {
                            contract: contract.clone(),
                            path: path.clone(),
                            message: format!(
                                "part `{}` is not allowed under `{}`",
                                child.part.name(),
                                node.part.name()
                            ),
                        });
                    }
                    self.walk_contract_nodes(child, path, contract, counts, errors);
                } else {
                    errors.push(ValidationError {
                        contract: contract.clone(),
                        path: path.clone(),
                        message: format!("unknown child part `{}`", child.part),
                    });
                }
            } else {
                if !part.accepts_nested_contracts {
                    errors.push(ValidationError {
                        contract: contract.clone(),
                        path: path.clone(),
                        message: format!(
                            "part `{}` does not accept nested contract `{}`",
                            node.part.name(),
                            child.part.contract
                        ),
                    });
                }
                self.validate_instance(child, path, errors);
            }
            path.pop();
        }
    }

    fn validate_node_metadata(
        &self,
        node: &PartNode,
        part: &PartContract,
        path: &[usize],
        errors: &mut Vec<ValidationError>,
    ) {
        for (name, value) in &node.states {
            let Some(state) = part.state(name) else {
                errors.push(ValidationError {
                    contract: node.part.contract.clone(),
                    path: path.to_vec(),
                    message: format!("state `data-{name}` is not declared by `{}`", node.part),
                });
                continue;
            };
            if !state.kind.accepts_value(value) {
                errors.push(ValidationError {
                    contract: node.part.contract.clone(),
                    path: path.to_vec(),
                    message: format!(
                        "invalid value `{value}` for state `data-{name}` on `{}`",
                        node.part
                    ),
                });
            }
        }
        if let Some(value) = node.attrs.get(PART_ATTRIBUTE)
            && value != node.part.name()
        {
            errors.push(ValidationError {
                contract: node.part.contract.clone(),
                path: path.to_vec(),
                message: format!(
                    "`{PART_ATTRIBUTE}` attribute `{value}` conflicts with `{}`",
                    node.part.name()
                ),
            });
        }
        if node.part.contract.is_template()
            && let Some(value) = node.attrs.get(TEMPLATE_ATTRIBUTE)
            && value.as_str() != node.part.contract.identity.as_ref()
        {
            errors.push(ValidationError {
                contract: node.part.contract.clone(),
                path: path.to_vec(),
                message: format!(
                    "`{TEMPLATE_ATTRIBUTE}` attribute `{value}` conflicts with `{}`",
                    node.part.contract.identity
                ),
            });
        }
    }
}

fn parent_rule_allows(rule: &ParentRule, parent: &str) -> bool {
    match rule {
        ParentRule::Root => false,
        ParentRule::Any => true,
        ParentRule::OneOf(parents) => parents.iter().any(|candidate| candidate.as_ref() == parent),
    }
}

fn has_parent_cycle(name: &str, parts: &BTreeMap<Arc<str>, PartContract>) -> bool {
    fn visit(
        name: &str,
        parts: &BTreeMap<Arc<str>, PartContract>,
        visiting: &mut Vec<String>,
        visited: &mut Vec<String>,
    ) -> bool {
        if visiting.iter().any(|item| item == name) {
            return true;
        }
        if visited.iter().any(|item| item == name) {
            return false;
        }
        visiting.push(name.to_owned());
        if let Some(part) = parts.get(name)
            && let ParentRule::OneOf(parents) = &part.parent
        {
            for parent in parents.iter() {
                if visit(parent, parts, visiting, visited) {
                    return true;
                }
            }
        }
        visiting.pop();
        visited.push(name.to_owned());
        false
    }

    visit(name, parts, &mut Vec::new(), &mut Vec::new())
}

#[derive(Clone, Copy)]
enum BuiltinParent {
    Root,
    Any,
    One(&'static str),
    Many(&'static [&'static str]),
}

#[derive(Clone, Copy)]
struct BuiltinPart {
    name: &'static str,
    role: PartRole,
    availability: PartAvailability,
    parent: BuiltinParent,
    capabilities: Option<Capabilities>,
    safety: Option<PartSafety>,
}

impl BuiltinPart {
    const fn new(
        name: &'static str,
        role: PartRole,
        availability: PartAvailability,
        parent: BuiltinParent,
    ) -> Self {
        Self {
            name,
            role,
            availability,
            parent,
            capabilities: None,
            safety: None,
        }
    }

    const fn caps(mut self, capabilities: Capabilities) -> Self {
        self.capabilities = Some(capabilities);
        self
    }

    const fn safety(mut self, safety: PartSafety) -> Self {
        self.safety = Some(safety);
        self
    }
}

const fn bp_root() -> BuiltinPart {
    BuiltinPart::new(
        "root",
        PartRole::Root,
        PartAvailability::REQUIRED,
        BuiltinParent::Root,
    )
}

const fn bp_under(
    name: &'static str,
    role: PartRole,
    availability: PartAvailability,
    parent: &'static str,
) -> BuiltinPart {
    BuiltinPart::new(name, role, availability, BuiltinParent::One(parent))
}

fn register_builtin(
    registry: &mut PartRegistry,
    tag: &str,
    identity: &str,
    states: &Arc<[StateContract]>,
    specs: &[BuiltinPart],
) {
    let id = ContractId::new(tag, identity, 1);
    let parts: Vec<_> = specs
        .iter()
        .map(|spec| builtin_part(&id, states, *spec))
        .collect();
    registry
        .register_contract(id, parts)
        .expect("builtin contracts are internally consistent");
}

fn builtin_part(id: &ContractId, states: &Arc<[StateContract]>, spec: BuiltinPart) -> PartContract {
    let mut part = PartContract::new(id.part(spec.name), spec.role, spec.availability)
        .with_states(Arc::clone(states));
    part.parent = match spec.parent {
        BuiltinParent::Root => ParentRule::Root,
        BuiltinParent::Any => ParentRule::Any,
        BuiltinParent::One(parent) => ParentRule::OneOf(Arc::from([Arc::<str>::from(parent)])),
        BuiltinParent::Many(parents) => ParentRule::OneOf(
            parents
                .iter()
                .map(|parent| Arc::<str>::from(*parent))
                .collect::<Vec<_>>()
                .into(),
        ),
    };
    if let Some(capabilities) = spec.capabilities {
        part.capabilities = capabilities;
    }
    if let Some(safety) = spec.safety {
        part.safety = safety;
    }
    part
}

fn register_dialogue(registry: &mut PartRegistry) {
    let states = Arc::<[StateContract]>::from(dialogue_states());
    const FMS: Capabilities = Capabilities::empty()
        .with(CapabilityGroup::Frame)
        .with(CapabilityGroup::Material)
        .with(CapabilityGroup::Shader);
    const MS: Capabilities = Capabilities::empty()
        .with(CapabilityGroup::Material)
        .with(CapabilityGroup::Shader);
    const FDMS: Capabilities = Capabilities::empty()
        .with(CapabilityGroup::Frame)
        .with(CapabilityGroup::Decor)
        .with(CapabilityGroup::Material)
        .with(CapabilityGroup::Shader);
    let specs = [
        bp_root().caps(Capabilities::empty().with(CapabilityGroup::Decor)),
        BuiltinPart::new(
            "backdrop",
            PartRole::Fill,
            PartAvailability::CONDITIONAL,
            BuiltinParent::One("root"),
        )
        .caps(
            FMS.with(CapabilityGroup::Contour)
                .with(CapabilityGroup::Motif),
        )
        .safety(PartSafety::hideable_decoration()),
        BuiltinPart::new(
            "box",
            PartRole::Surface,
            PartAvailability::REQUIRED,
            BuiltinParent::One("root"),
        )
        .caps(
            FDMS.with(CapabilityGroup::Contour)
                .with(CapabilityGroup::Motif),
        ),
        BuiltinPart::new(
            "decor",
            PartRole::Decoration,
            PartAvailability::REPEATABLE,
            BuiltinParent::Many(&["root", "box"]),
        )
        .caps(
            FMS.with(CapabilityGroup::Decor)
                .with(CapabilityGroup::Motion)
                .with(CapabilityGroup::Contour)
                .with(CapabilityGroup::Motif),
        )
        .safety(PartSafety::hideable_decoration()),
        BuiltinPart::new(
            "content",
            PartRole::Body,
            PartAvailability::REQUIRED,
            BuiltinParent::One("box"),
        )
        .caps(Capabilities::empty()),
        BuiltinPart::new(
            "reply",
            PartRole::Body,
            PartAvailability::CONDITIONAL,
            BuiltinParent::One("content"),
        )
        .caps(Capabilities::empty()),
        BuiltinPart::new(
            "reply-rule",
            PartRole::Fill,
            PartAvailability::CONDITIONAL,
            BuiltinParent::One("reply"),
        )
        .caps(
            MS.with(CapabilityGroup::Contour)
                .with(CapabilityGroup::Motif),
        )
        .safety(PartSafety::hideable_decoration()),
        BuiltinPart::new(
            "reply-avatar",
            PartRole::Media,
            PartAvailability::CONDITIONAL,
            BuiltinParent::One("reply"),
        )
        .caps(
            FMS.with(CapabilityGroup::Contour)
                .with(CapabilityGroup::Motif),
        ),
        BuiltinPart::new(
            "reply-name",
            PartRole::Text,
            PartAvailability::CONDITIONAL,
            BuiltinParent::One("reply"),
        )
        .caps(MS),
        BuiltinPart::new(
            "reply-text",
            PartRole::Text,
            PartAvailability::CONDITIONAL,
            BuiltinParent::One("reply"),
        )
        .caps(MS),
        BuiltinPart::new(
            "body",
            PartRole::Text,
            PartAvailability::REQUIRED,
            BuiltinParent::One("content"),
        )
        .caps(MS),
        BuiltinPart::new(
            "nameplate",
            PartRole::Slot,
            PartAvailability::CONDITIONAL,
            BuiltinParent::One("root"),
        )
        .caps(Capabilities::empty().with(CapabilityGroup::Decor)),
        BuiltinPart::new(
            "nameplate-surface",
            PartRole::Surface,
            PartAvailability::CONDITIONAL,
            BuiltinParent::One("nameplate"),
        )
        .caps(
            FMS.with(CapabilityGroup::Contour)
                .with(CapabilityGroup::Motif),
        ),
        BuiltinPart::new(
            "nameplate-text",
            PartRole::Text,
            PartAvailability::CONDITIONAL,
            BuiltinParent::One("nameplate"),
        )
        .caps(MS),
        BuiltinPart::new(
            "portrait",
            PartRole::Media,
            PartAvailability::CONDITIONAL,
            BuiltinParent::One("root"),
        )
        .caps(
            FDMS.with(CapabilityGroup::Contour)
                .with(CapabilityGroup::Motif),
        )
        .safety(PartSafety::hideable_decoration()),
        BuiltinPart::new(
            "tail",
            PartRole::Media,
            PartAvailability::CONDITIONAL,
            BuiltinParent::One("root"),
        )
        .caps(
            MS.with(CapabilityGroup::Contour)
                .with(CapabilityGroup::Motif),
        )
        .safety(PartSafety::hideable_decoration()),
        BuiltinPart::new(
            "continue",
            PartRole::Control,
            PartAvailability::CONDITIONAL,
            BuiltinParent::One("root"),
        )
        .caps(MS.with(CapabilityGroup::Motion))
        .safety(PartSafety::interactive()),
        BuiltinPart::new(
            "continue-mark",
            PartRole::Text,
            PartAvailability::CONDITIONAL,
            BuiltinParent::One("continue"),
        )
        .caps(MS),
    ];
    register_builtin(
        registry,
        "nana-dialogue",
        "nanatype.dialogue",
        &states,
        &specs,
    );
}

fn register_history(registry: &mut PartRegistry) {
    let states = Arc::<[StateContract]>::from(history_states());
    const FMS: Capabilities = Capabilities::empty()
        .with(CapabilityGroup::Frame)
        .with(CapabilityGroup::Material)
        .with(CapabilityGroup::Shader);
    const MS: Capabilities = Capabilities::empty()
        .with(CapabilityGroup::Material)
        .with(CapabilityGroup::Shader);
    const FDMS: Capabilities = Capabilities::empty()
        .with(CapabilityGroup::Frame)
        .with(CapabilityGroup::Decor)
        .with(CapabilityGroup::Material)
        .with(CapabilityGroup::Shader);
    let specs = [
        bp_root().caps(Capabilities::empty().with(CapabilityGroup::Decor)),
        BuiltinPart::new(
            "panel",
            PartRole::Surface,
            PartAvailability::REQUIRED,
            BuiltinParent::One("root"),
        )
        .caps(
            FDMS.with(CapabilityGroup::Contour)
                .with(CapabilityGroup::Motif),
        ),
        BuiltinPart::new(
            "title",
            PartRole::Header,
            PartAvailability::CONDITIONAL,
            BuiltinParent::One("panel"),
        )
        .caps(Capabilities::empty()),
        BuiltinPart::new(
            "title-text",
            PartRole::Text,
            PartAvailability::CONDITIONAL,
            BuiltinParent::One("title"),
        )
        .caps(MS),
        BuiltinPart::new(
            "list",
            PartRole::Body,
            PartAvailability::REQUIRED,
            BuiltinParent::One("panel"),
        )
        .caps(Capabilities::empty()),
        BuiltinPart::new(
            "row",
            PartRole::Item,
            PartAvailability::REPEATABLE,
            BuiltinParent::One("list"),
        )
        .caps(
            Capabilities::empty()
                .with(CapabilityGroup::Decor)
                .with(CapabilityGroup::Motion),
        ),
        BuiltinPart::new(
            "avatar",
            PartRole::Media,
            PartAvailability::CONDITIONAL,
            BuiltinParent::One("row"),
        )
        .caps(
            FMS.with(CapabilityGroup::Contour)
                .with(CapabilityGroup::Motif),
        )
        .safety(PartSafety::hideable_decoration()),
        BuiltinPart::new(
            "header",
            PartRole::Header,
            PartAvailability::CONDITIONAL,
            BuiltinParent::One("row"),
        )
        .caps(Capabilities::empty()),
        BuiltinPart::new(
            "name",
            PartRole::Slot,
            PartAvailability::CONDITIONAL,
            BuiltinParent::One("header"),
        )
        .caps(Capabilities::empty()),
        BuiltinPart::new(
            "name-surface",
            PartRole::Surface,
            PartAvailability::CONDITIONAL,
            BuiltinParent::One("name"),
        )
        .caps(
            FMS.with(CapabilityGroup::Contour)
                .with(CapabilityGroup::Motif),
        ),
        BuiltinPart::new(
            "name-text",
            PartRole::Text,
            PartAvailability::CONDITIONAL,
            BuiltinParent::One("name"),
        )
        .caps(MS),
        BuiltinPart::new(
            "role",
            PartRole::Text,
            PartAvailability::CONDITIONAL,
            BuiltinParent::One("header"),
        )
        .caps(MS),
        BuiltinPart::new(
            "time",
            PartRole::Text,
            PartAvailability::CONDITIONAL,
            BuiltinParent::One("header"),
        )
        .caps(MS),
        BuiltinPart::new(
            "reply",
            PartRole::Body,
            PartAvailability::CONDITIONAL,
            BuiltinParent::One("row"),
        )
        .caps(Capabilities::empty()),
        BuiltinPart::new(
            "reply-rule",
            PartRole::Fill,
            PartAvailability::CONDITIONAL,
            BuiltinParent::One("reply"),
        )
        .caps(
            MS.with(CapabilityGroup::Contour)
                .with(CapabilityGroup::Motif),
        )
        .safety(PartSafety::hideable_decoration()),
        BuiltinPart::new(
            "reply-avatar",
            PartRole::Media,
            PartAvailability::CONDITIONAL,
            BuiltinParent::One("reply"),
        )
        .caps(
            FMS.with(CapabilityGroup::Contour)
                .with(CapabilityGroup::Motif),
        )
        .safety(PartSafety::hideable_decoration()),
        BuiltinPart::new(
            "reply-name",
            PartRole::Text,
            PartAvailability::CONDITIONAL,
            BuiltinParent::One("reply"),
        )
        .caps(MS),
        BuiltinPart::new(
            "reply-text",
            PartRole::Text,
            PartAvailability::CONDITIONAL,
            BuiltinParent::One("reply"),
        )
        .caps(MS),
        BuiltinPart::new(
            "bubble",
            PartRole::Surface,
            PartAvailability::REQUIRED,
            BuiltinParent::One("row"),
        )
        .caps(
            FDMS.with(CapabilityGroup::Contour)
                .with(CapabilityGroup::Motif),
        ),
        BuiltinPart::new(
            "event-icon",
            PartRole::Text,
            PartAvailability::CONDITIONAL,
            BuiltinParent::One("bubble"),
        )
        .caps(MS)
        .safety(PartSafety::hideable_decoration()),
        BuiltinPart::new(
            "event-badge",
            PartRole::Fill,
            PartAvailability::CONDITIONAL,
            BuiltinParent::One("bubble"),
        )
        .caps(
            FMS.with(CapabilityGroup::Contour)
                .with(CapabilityGroup::Motif),
        ),
        BuiltinPart::new(
            "body",
            PartRole::Text,
            PartAvailability::CONDITIONAL,
            BuiltinParent::One("bubble"),
        )
        .caps(MS),
        BuiltinPart::new(
            "separator",
            PartRole::Fill,
            PartAvailability::CONDITIONAL,
            BuiltinParent::One("row"),
        )
        .caps(
            MS.with(CapabilityGroup::Contour)
                .with(CapabilityGroup::Motif),
        )
        .safety(PartSafety::hideable_decoration()),
        BuiltinPart::new(
            "search",
            PartRole::Slot,
            PartAvailability::CONDITIONAL,
            BuiltinParent::One("root"),
        )
        .caps(Capabilities::empty()),
        BuiltinPart::new(
            "search-field",
            PartRole::Control,
            PartAvailability::CONDITIONAL,
            BuiltinParent::One("search"),
        )
        .caps(
            FMS.with(CapabilityGroup::Contour)
                .with(CapabilityGroup::Motif),
        )
        .safety(PartSafety::interactive()),
        BuiltinPart::new(
            "search-toggle",
            PartRole::Control,
            PartAvailability::CONDITIONAL,
            BuiltinParent::One("search"),
        )
        .caps(
            FMS.with(CapabilityGroup::Contour)
                .with(CapabilityGroup::Motif),
        )
        .safety(PartSafety::interactive()),
        BuiltinPart::new(
            "decor",
            PartRole::Decoration,
            PartAvailability::REPEATABLE,
            BuiltinParent::One("panel"),
        )
        .caps(
            FMS.with(CapabilityGroup::Decor)
                .with(CapabilityGroup::Motion)
                .with(CapabilityGroup::Contour)
                .with(CapabilityGroup::Motif),
        )
        .safety(PartSafety::hideable_decoration()),
    ];
    register_builtin(
        registry,
        "nana-history",
        "nanatype.history",
        &states,
        &specs,
    );
}

fn register_shared_template(registry: &mut PartRegistry) {
    let states = Arc::<[StateContract]>::from(common_states());
    let specs = [
        bp_root(),
        BuiltinPart::new(
            "surface",
            PartRole::Surface,
            PartAvailability::CONDITIONAL,
            BuiltinParent::Any,
        ),
        BuiltinPart::new(
            "content",
            PartRole::Body,
            PartAvailability::CONDITIONAL,
            BuiltinParent::Any,
        ),
        BuiltinPart::new(
            "item",
            PartRole::Item,
            PartAvailability::REPEATABLE,
            BuiltinParent::Any,
        ),
        BuiltinPart::new(
            "title",
            PartRole::Text,
            PartAvailability::CONDITIONAL,
            BuiltinParent::Any,
        ),
        BuiltinPart::new(
            "subtitle",
            PartRole::Text,
            PartAvailability::CONDITIONAL,
            BuiltinParent::Any,
        ),
        BuiltinPart::new(
            "body",
            PartRole::Text,
            PartAvailability::CONDITIONAL,
            BuiltinParent::Any,
        ),
        BuiltinPart::new(
            "meta",
            PartRole::Text,
            PartAvailability::CONDITIONAL,
            BuiltinParent::Any,
        ),
        BuiltinPart::new(
            "media",
            PartRole::Media,
            PartAvailability::CONDITIONAL,
            BuiltinParent::Any,
        ),
        BuiltinPart::new(
            "actions",
            PartRole::Slot,
            PartAvailability::CONDITIONAL,
            BuiltinParent::Any,
        ),
        BuiltinPart::new(
            "decor",
            PartRole::Decoration,
            PartAvailability::REPEATABLE,
            BuiltinParent::Any,
        ),
    ];
    register_builtin(
        registry,
        TEMPLATE_TAG,
        SHARED_TEMPLATE_IDENTITY,
        &states,
        &specs,
    );
}

fn common_states() -> Vec<StateContract> {
    vec![
        StateContract::new("variant", StateKind::RoleId),
        StateContract::new("density", state_choice(DENSITY_VALUES)),
        StateContract::new("state", StateKind::TokenList),
        StateContract::new("reduced-motion", StateKind::Bool),
        StateContract::new("visible", StateKind::Bool),
        StateContract::new("width-class", state_choice(&["narrow", "regular", "wide"])),
        StateContract::new("height-class", state_choice(&["short", "regular", "tall"])),
        StateContract::new("hover", StateKind::Bool),
        StateContract::new("active", StateKind::Bool),
        StateContract::new("focus", StateKind::Bool),
        StateContract::new("focus-visible", StateKind::Bool),
        StateContract::new("focus-within", StateKind::Bool),
        StateContract::new("selected", StateKind::Bool),
    ]
}

fn list_item_states() -> Vec<StateContract> {
    common_states()
}

fn progress_states() -> Vec<StateContract> {
    let mut states = common_states();
    states.push(StateContract::new(
        "progress-variant",
        state_choice(PROGRESS_VARIANT_VALUES),
    ));
    states.push(StateContract::new("complete", StateKind::Bool));
    states
}

fn dialogue_states() -> Vec<StateContract> {
    let mut states = common_states();
    states.extend([
        StateContract::new("source", state_choice(&["display", "preview"])),
        StateContract::new(
            "overflow",
            state_choice(&["clip", "scroll", "page", "ticker"]),
        ),
        StateContract::new("overflowing", StateKind::Bool),
        StateContract::new("single-line", StateKind::Bool),
        StateContract::new("writing", state_choice(&["horizontal", "vertical"])),
        StateContract::new(
            "orientation",
            state_choice(&["landscape", "portrait", "square"]),
        ),
        StateContract::new(
            "presence",
            state_choice(&["hidden", "entering", "shown", "leaving"]),
        ),
        StateContract::new("phase", state_choice(&["typing", "settled", "exiting"])),
        StateContract::new(
            "entrance",
            state_choice(&["none", "fade", "pop", "slide_up"]),
        ),
        StateContract::new("exit", state_choice(&["none", "fade", "presentation"])),
        StateContract::new("name-side", state_choice(&["left", "right"])),
        StateContract::new(
            "placement",
            state_choice(&["anchored", "column_start", "column_end"]),
        ),
        StateContract::new(
            "anchor",
            state_choice(&[
                "top_left",
                "top",
                "top_right",
                "left",
                "center",
                "right",
                "bottom_left",
                "bottom",
                "bottom_right",
            ]),
        ),
        StateContract::new("speaker-color", StateKind::Bool),
        StateContract::new("side", state_choice(&["left", "right"])),
        StateContract::new("edge", state_choice(&["top", "right", "bottom", "left"])),
        StateContract::new("flow", state_choice(&["row", "column"])),
        StateContract::new(
            "motion",
            state_choice(&["none", "bob", "blink", "pulse", "float", "breathe"]),
        ),
        StateContract::new("layer", state_choice(&["below", "above"])),
        StateContract::new("when", state_choice(&["always", "speaker", "display"])),
    ]);
    states
}

fn history_states() -> Vec<StateContract> {
    let mut states = common_states();
    states.extend([
        StateContract::new("layer", state_choice(&["below", "above"])),
        StateContract::new(
            "direction",
            state_choice(&["top_to_bottom", "bottom_to_top"]),
        ),
        StateContract::new("filtering", StateKind::Bool),
        StateContract::new("open", StateKind::Bool),
        StateContract::new("searchable", StateKind::Bool),
        StateContract::new(
            "orientation",
            state_choice(&["landscape", "portrait", "square"]),
        ),
        StateContract::new(
            "entrance",
            state_choice(&[
                "none",
                "slide_up",
                "fade",
                "slide_left",
                "slide_right",
                "drop",
                "pop",
                "stamp",
                "unfold",
                "tilt",
            ]),
        ),
        StateContract::new("source", state_choice(&["typewriter", "chat", "event"])),
        StateContract::new(
            "event",
            state_choice(&["none", "gift", "super_chat", "member", "notice"]),
        ),
        StateContract::new("follows", StateKind::Bool),
        StateContract::new("centered", StateKind::Bool),
        StateContract::new("has-avatar", StateKind::Bool),
        StateContract::new("has-name", StateKind::Bool),
        StateContract::new("has-reply", StateKind::Bool),
        StateContract::new("has-body", StateKind::Bool),
        StateContract::new("has-time", StateKind::Bool),
        StateContract::new("shape", state_choice(&["circle", "square", "none"])),
        StateContract::new("has-image", StateKind::Bool),
    ]);
    states
}

fn state_choice(values: &[&str]) -> StateKind {
    StateKind::Choice(
        values
            .iter()
            .copied()
            .map(Arc::<str>::from)
            .collect::<Vec<_>>()
            .into(),
    )
}

pub(crate) fn valid_template_id(identity: &str) -> bool {
    !identity.is_empty()
        && identity.len() <= 128
        && identity.chars().all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '/' | '.' | '_' | '-')
        })
}

fn valid_tag(tag: &str) -> bool {
    let mut bytes = tag.bytes();
    let Some(first) = bytes.next() else {
        return false;
    };
    first.is_ascii_lowercase()
        && bytes.all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

pub fn valid_role_id(id: &str) -> bool {
    (1..=32).contains(&id.len())
        && id.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_' || byte == b'-'
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_registry_has_dialogue_history_skin_kit_and_shared_template() {
        let registry = PartRegistry::builtin();
        let tags: Vec<_> = registry.contract_tags().collect();
        assert_eq!(tags.len(), 15);
        for tag in [
            "nana-frame",
            "nana-panel",
            "nana-card",
            "nana-badge",
            "nana-progress",
            "nana-divider",
            "nana-avatar",
            "nana-header",
            "nana-list-item",
            "nana-alert",
            "nana-stat",
            "nana-canvas",
            "nana-dialogue",
            "nana-history",
            "template",
        ] {
            assert!(registry.contract_id_by_tag(tag).is_some(), "{tag}");
        }
        assert!(registry.has_part(registry.contract_id_by_tag("nana-dialogue").unwrap(), "box"));
        assert!(registry.has_part(
            registry.contract_id_by_tag("nana-history").unwrap(),
            "bubble"
        ));
        assert!(registry.shared_template_contract().is_some());
    }

    #[test]
    fn template_contract_identity_is_the_canonical_data_template_value() {
        let first = ContractId::template("pkg.example/counter", 1).unwrap();
        assert!(first.is_template());
        assert_eq!(first.identity.as_ref(), "pkg.example/counter");
        assert!(ContractId::template("", 1).is_err());
    }
}
