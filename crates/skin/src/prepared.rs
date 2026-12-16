//! Stage 3 runtime skin representation (`PreparedSkin`), cleanly separating
//! non-serializable runtime/loaded state from pure serializable [`Skin`] data.

use std::collections::BTreeMap;
use std::ops::{Deref, DerefMut};
use std::sync::Arc;

use toml::Table;

use crate::manifest::{FileKind, Skin};
use crate::params::ParamSite;
use crate::pipeline::MaterialBinding;
use crate::responsive::ResolvedDialogue;
use nanatype_template::{KitComponent, KitComponentStyle, Resolved, TemplateSpec};
use nanatype_wgsl::ShaderProgram;

/// A loaded, lowered, and optionally GPU-prepared skin ready for runtime use.
///
/// Wraps the pure serializable [`Skin`] data and owns all runtime/loaded state
/// (`shader_programs`, `material_programs`, `material_bindings`, `templates`,
/// `provided_components`, `param_sites`, `param_values`, and the cached merged
/// `raw_table` used for pure Stage-2 re-lowering and standalone export).
#[derive(Debug, Clone, Default)]
pub struct PreparedSkin {
    /// Pure serializable manifest data.
    pub skin: Skin,
    /// Cached merged raw TOML table (post base-chain merge, pre param substitution)
    /// retained for pure Stage-2 re-lowering and standalone manifest export.
    pub raw_table: Option<Arc<Table>>,
    /// Compiled `{ param = ... }` sites in `raw_table`.
    pub param_sites: Arc<[ParamSite]>,
    /// Active resolved parameter values (defaults after load).
    pub param_values: Arc<BTreeMap<String, Resolved>>,
    /// True when `[design_system]` was explicitly authored in the manifest.
    pub has_explicit_design_system: bool,
    /// Compiled WGSL shader programs.
    pub shader_programs: BTreeMap<String, Arc<ShaderProgram>>,
    /// Compiled WGSL material programs.
    pub material_programs: BTreeMap<String, Arc<ShaderProgram>>,
    /// Data-bound processors per material, prepared with the GPU payload.
    pub material_bindings: BTreeMap<String, Arc<MaterialBinding>>,
    /// Scene templates declared or overridden by this skin (`templates/*.vue`).
    pub templates: BTreeMap<String, TemplateSpec>,
    /// Resolved Skin Kit components (strictly imported, overridden, or inherited).
    pub provided_components: Arc<BTreeMap<KitComponent, KitComponentStyle>>,
    /// External Skin Kit components imported via `import_from = "<skin_id>"`.
    pub external_kit_imports: Arc<BTreeMap<KitComponent, KitComponentStyle>>,
    /// Ancestor `[skin.kit].import` components inherited from `meta.base` chain.
    pub inherited_kit_imports: Arc<[KitComponent]>,
    /// Original declaration indices after responsive visibility filtering.
    pub decor_indices: Vec<usize>,
    /// The user's ornament scale, for ornaments sized from the window (`None` = 1).
    pub decor_scale: Option<f32>,
    /// The user's nameplate scale (`None` = 1).
    pub name_scale: Option<f32>,
    /// The user hid the nameplate: speaker-only ornaments go with it.
    pub speaker_decor_hidden: bool,
}

impl PartialEq for PreparedSkin {
    fn eq(&self, other: &Self) -> bool {
        self.skin == other.skin
            && self.param_sites == other.param_sites
            && self.param_values == other.param_values
            && self.has_explicit_design_system == other.has_explicit_design_system
            && self.shader_programs == other.shader_programs
            && self.material_programs == other.material_programs
            && self.material_bindings == other.material_bindings
            && self.templates == other.templates
            && self.provided_components == other.provided_components
            && self.decor_indices == other.decor_indices
            && self.decor_scale == other.decor_scale
            && self.name_scale == other.name_scale
            && self.speaker_decor_hidden == other.speaker_decor_hidden
    }
}

impl From<Skin> for PreparedSkin {
    fn from(skin: Skin) -> Self {
        Self {
            skin,
            ..Self::default()
        }
    }
}

impl Deref for PreparedSkin {
    type Target = Skin;

    fn deref(&self) -> &Self::Target {
        &self.skin
    }
}

impl DerefMut for PreparedSkin {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.skin
    }
}

impl PreparedSkin {
    pub fn has_explicit_design_system(&self) -> bool {
        self.has_explicit_design_system
    }

    pub fn kit_component(&self, component: KitComponent) -> Option<&KitComponentStyle> {
        self.provided_components.get(&component)
    }

    pub fn has_kit_component(&self, component: KitComponent) -> bool {
        self.provided_components.contains_key(&component)
    }

    pub fn provided_kit_components(&self) -> &BTreeMap<KitComponent, KitComponentStyle> {
        &self.provided_components
    }

    pub fn template_override(&self, template_id: &str) -> Option<&TemplateSpec> {
        self.templates.get(template_id).or_else(|| {
            self.templates
                .values()
                .find(|t| t.overrides.as_deref() == Some(template_id))
        })
    }

    /// Resolve dialogue layout and responsive ornaments for `size`, applying this
    /// prepared skin's `decor_scale`.
    pub fn resolve_dialogue(&self, size: (f32, f32)) -> ResolvedDialogue {
        self.skin
            .resolve_dialogue_with_scale(size, self.decor_scale)
    }

    /// Every material referenced by the manifest, explicit design system, and provided components.
    pub fn material_references(&self) -> Vec<(&'static str, &str)> {
        let mut refs = self
            .skin
            .material_references(self.has_explicit_design_system);
        for (comp, style) in self.provided_components.iter() {
            if !self.skin.components.contains_key(comp) {
                refs.extend(style.material_references());
            }
        }
        refs
    }

    /// Every packaged file referenced by the manifest, explicit design system,
    /// provided components, and loaded `.vue` templates.
    pub fn referenced_files(&self) -> Vec<(&'static str, &str, FileKind)> {
        let mut out = self.skin.referenced_files(self.has_explicit_design_system);
        for tmpl in self.templates.values() {
            out.extend(tmpl.referenced_files());
        }
        for (comp, style) in self.provided_components.iter() {
            if !self.skin.components.contains_key(comp) {
                out.extend(style.referenced_files());
            }
        }
        out
    }
}
