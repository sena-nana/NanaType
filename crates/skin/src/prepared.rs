//! Stage 3 runtime skin representation (`PreparedSkin`), cleanly separating
//! non-serializable runtime/loaded state from pure serializable [`Skin`] data.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::{Deref, DerefMut};
use std::sync::Arc;

use toml::Table;

use crate::lower::SkinLoweringOptions;
use crate::manifest::{FileKind, Skin};
use crate::params::ParamSite;
use crate::pipeline::MaterialBinding;
use crate::responsive::ResolvedDialogue;
use crate::style::{LoadedStyle, StyleInputs};
use nanatype_style::{
    CompiledSkinStyle, NanaStyleOp, PartRegistry, PartTree, ShaderBudgetError, ShaderPlan,
    ShaderProgramUse, ShaderTarget, StyleResolveEnv, StyleSource, plan_shader_budget,
};
use nanatype_template::{DesignSystem, Resolved, TemplateSpec};
use nanatype_wgsl::ShaderProgram;

/// A loaded, lowered, and optionally GPU-prepared skin ready for runtime use.
///
/// Wraps the pure serializable [`Skin`] data and owns all runtime/loaded state
/// (`shader_programs`, `material_programs`, `material_bindings`, `templates`,
/// `param_sites`, `param_values`, and the cached merged `raw_table` used for pure Stage-2 re-lowering and standalone export).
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
    /// `[design_system]` as the manifest authors it, params substituted.
    pub authored_design_system: Option<Arc<Table>>,
    /// Compiled WGSL shader programs.
    pub shader_programs: BTreeMap<String, Arc<ShaderProgram>>,
    /// Compiled WGSL material programs.
    pub material_programs: BTreeMap<String, Arc<ShaderProgram>>,
    /// Data-bound processors per material, prepared with the GPU payload.
    pub material_bindings: BTreeMap<String, Arc<MaterialBinding>>,
    /// Scene templates declared or overridden by this skin (`templates/*.vue`).
    pub templates: BTreeMap<String, TemplateSpec>,
    /// Compiled `.ntcss` closure and its source identities.
    pub style: LoadedStyle,
    /// Typed public part registry used by the compiled style.
    pub part_registry: Arc<PartRegistry>,
    /// Static WGSL residency and scene budget derived from the compiled style.
    pub shader_plan: Option<Arc<ShaderPlan>>,
    /// The user's ornament scale, for ornaments sized from the window (`None` = 1).
    pub decor_scale: Option<f32>,
    /// The user's nameplate scale (`None` = 1).
    pub name_scale: Option<f32>,
    /// The user hid the nameplate: speaker-only ornaments go with it.
    pub speaker_decor_hidden: bool,
    /// The personalization already lowered into this skin, params aside
    /// (those are `param_values`). Lowering again adds to it.
    pub personalization: Arc<SkinLoweringOptions>,
}

impl PartialEq for PreparedSkin {
    fn eq(&self, other: &Self) -> bool {
        self.skin == other.skin
            && self.param_sites == other.param_sites
            && self.param_values == other.param_values
            && self.authored_design_system == other.authored_design_system
            && self.shader_programs == other.shader_programs
            && self.material_programs == other.material_programs
            && self.material_bindings == other.material_bindings
            && self.templates == other.templates
            && self.style == other.style
            && self.personalization == other.personalization
            && self.shader_plan == other.shader_plan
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
        self.authored_design_system.is_some()
    }

    pub fn compiled_style(&self) -> &CompiledSkinStyle {
        &self.style.compiled
    }

    /// Recompile the stylesheet closure after this skin's design tokens,
    /// param values or personalization change, and read the look back out of
    /// it. On errors the previous style stays in place.
    ///
    /// The tokens a manifest leaves out follow the look, and the sheet may use
    /// them in turn; those skins compile a second time, with the tokens their
    /// first look gave.
    pub fn rebuild_style(&mut self) -> Vec<nanatype_pkg::SkinDiagnostic> {
        let mut diagnostics = Vec::new();
        let tokens = |ds: &DesignSystem| (ds.palette.clone(), ds.spacing);
        for _ in 0..2 {
            let compiled = crate::style::compile_style(
                &self.style.sources,
                &StyleInputs {
                    design_system: &self.skin.design_system,
                    params: &self.param_values,
                    user: crate::user_style::user_style(&self.personalization).as_ref(),
                    registry: &self.part_registry,
                    active_package_id: &self.skin.meta.id,
                },
                &mut diagnostics,
            );
            let Some(style) = compiled else {
                return diagnostics;
            };
            self.style = style;
            self.read_look();
            let design_system = crate::lower::design_system_of(
                &self.skin,
                self.authored_design_system.as_deref(),
                &self.personalization,
                &mut Vec::new(),
            );
            let settled = tokens(&design_system) == tokens(&self.skin.design_system);
            self.skin.design_system = Arc::new(design_system);
            if settled {
                break;
            }
            diagnostics.clear();
        }
        if self.shader_plan.is_some() {
            diagnostics.extend(self.rebuild_style_shader_plan());
        }
        diagnostics
    }

    /// Fill in the fields of the skin that the stylesheet decides, for windows
    /// of the skin's own size.
    fn read_look(&mut self) {
        let mut dialogue = self.skin.dialogue.clone();
        crate::look::dress_dialogue(self, &mut dialogue, self.skin.dialogue.region);
        let mut history = self.skin.history.clone();
        crate::look::dress_history(self, &mut history);
        self.skin.dialogue = dialogue;
        self.skin.history = history;
    }

    /// The dialogue in a window of `size`: the manifest's layout for it,
    /// dressed by the stylesheet, with the user's name plate settings.
    pub fn resolve_dialogue(&self, size: (f32, f32)) -> ResolvedDialogue {
        let mut resolved = self.skin.dialogue_layout(size);
        let d = &mut resolved.dialogue;
        crate::look::dress_dialogue(self, d, [size.0, size.1]);
        if let Some(scale) = self.name_scale {
            crate::lower::scale_nameplate(&mut d.nameplate, scale);
        }
        if self.speaker_decor_hidden {
            d.nameplate.visible = false;
        }
        resolved
    }

    /// Resolve every `-nt-shader` / `-nt-material` reference against the
    /// compiled program catalogs and enforce per-part and scene budgets.
    pub fn rebuild_style_shader_plan(&mut self) -> Vec<nanatype_pkg::SkinDiagnostic> {
        self.shader_plan = None;
        let compiled = Arc::clone(&self.style.compiled);
        let skin = &self.skin;
        let shader_programs = &self.shader_programs;
        let material_programs = &self.material_programs;
        let result = plan_shader_budget(
            compiled.as_ref(),
            compiled.shader_budget(),
            |usage: ShaderProgramUse<'_>| {
                let (name, programs) = if usage.material {
                    (
                        declared_name(skin, &skin.materials, |m| &m.source, usage.source),
                        material_programs,
                    )
                } else {
                    (
                        declared_name(skin, &skin.shaders, |s| &s.source, usage.source),
                        shader_programs,
                    )
                };
                name.and_then(|name| programs.get(&name)).cloned()
            },
        );
        match result {
            Ok(plan) => {
                self.shader_plan = Some(Arc::new(plan));
                Vec::new()
            }
            Err(errors) => errors
                .into_iter()
                .map(|error| {
                    nanatype_pkg::SkinDiagnostic::error(
                        "skin.ntcss.shader_budget",
                        error.to_string(),
                    )
                })
                .collect(),
        }
    }

    /// Evaluate the static shader plan against a concrete runtime part tree.
    /// This is the production admission path used before a scene submits GPU
    /// work; it rejects instance, per-instance layer, and aggregate pass limits
    /// after media/state cascade resolution.
    pub fn evaluate_runtime_shader_plan(
        &self,
        tree: &PartTree,
        env: &StyleResolveEnv,
    ) -> Result<Option<ShaderPlan>, Vec<ShaderBudgetError>> {
        let Some(plan) = &self.shader_plan else {
            return Ok(None);
        };
        let style = self.compiled_style();
        plan.as_ref()
            .clone()
            .evaluate_runtime_budget(style, tree, env, style.shader_budget())
            .map(Some)
    }

    pub fn template_override(&self, template_id: &str) -> Option<&TemplateSpec> {
        self.templates.get(template_id).or_else(|| {
            self.templates
                .values()
                .find(|t| t.overrides.as_deref() == Some(template_id))
        })
    }

    /// The NanaType operations the stylesheet declares on parts of the dialogue.
    pub fn dialogue_declarations(&self) -> impl Iterator<Item = &nanatype_style::NanaStyleOp> {
        let contract = self.part_registry.contract_id_by_tag("nana-dialogue");
        self.compiled_style()
            .nana_declarations()
            .filter(move |(part, _)| Some(&part.contract) == contract)
            .map(|(_, op)| op)
    }

    /// The `[shaders]` entry a stylesheet's shader source names.
    pub fn shader_id(&self, source: &StyleSource) -> Option<String> {
        declared_name(&self.skin, &self.skin.shaders, |s| &s.source, source)
    }

    /// The shaders the stylesheet draws as dialogue artwork, in any state.
    pub fn dialogue_artwork_shaders(&self) -> BTreeSet<String> {
        self.dialogue_declarations()
            .filter_map(|op| match op {
                NanaStyleOp::Shader(shader) if shader.target == ShaderTarget::Artwork => {
                    self.shader_id(&shader.source)
                }
                _ => None,
            })
            .collect()
    }

    /// Every material referenced by the manifest and explicit design system.
    pub fn material_references(&self) -> Vec<(&'static str, &str)> {
        let mut out = self
            .skin
            .material_references(self.has_explicit_design_system());
        for (_, op) in self.compiled_style().nana_declarations() {
            if let NanaStyleOp::Material(material) = op
                && let Some(name) = declared_name(
                    &self.skin,
                    &self.materials,
                    |spec| &spec.source,
                    &material.source,
                )
                && let Some((name, _)) = self.materials.get_key_value(&name)
            {
                out.push((crate::SKIN_STYLE_FILE, name.as_str()));
            }
        }
        out
    }

    /// Whether the stylesheet reads the param `id`.
    pub(crate) fn styles_with_param(&self, id: &str) -> bool {
        let name = format!("--param-{id}");
        self.style.sources.iter().any(|sheet| {
            sheet.css.match_indices(&name).any(|(at, _)| {
                !sheet.css[at + name.len()..]
                    .starts_with(|c: char| c.is_alphanumeric() || matches!(c, '-' | '_'))
            })
        })
    }

    /// Every packaged file referenced by the manifest, explicit design system,
    /// stylesheet, and loaded `.vue` templates.
    pub fn referenced_files(&self) -> Vec<(&'static str, &str, FileKind)> {
        let mut out = self
            .skin
            .referenced_files(self.has_explicit_design_system());
        for tmpl in self.templates.values() {
            out.extend(tmpl.referenced_files());
        }
        let refs = self.style.compiled.resource_refs().iter();
        for (resource, path) in refs.zip(self.style.resource_paths.iter()) {
            let kind = match resource.kind {
                nanatype_style::StyleResourceKind::Image => FileKind::Image,
                nanatype_style::StyleResourceKind::Font => FileKind::Font,
                nanatype_style::StyleResourceKind::Shader
                | nanatype_style::StyleResourceKind::Material => FileKind::Shader,
            };
            out.push(("skin.ntcss", path.as_str(), kind));
        }
        for (_, op) in self.compiled_style().nana_declarations() {
            if let NanaStyleOp::Frame(frame) = op
                && let Some(path) = frame
                    .resource
                    .as_ref()
                    .and_then(|resource| self.style.resource_path(resource))
                && let Some(frame) = crate::part_style::nine_slice(frame)
            {
                out.push(("skin.ntcss", path, FileKind::NineSlice(frame.slice)));
            }
        }
        out
    }
}

/// The manifest entry a stylesheet source names: by id, or by the file the
/// entry reads.
pub(crate) fn declared_name<T>(
    skin: &Skin,
    entries: &BTreeMap<String, T>,
    file: impl Fn(&T) -> &String,
    source: &StyleSource,
) -> Option<String> {
    let resource = match source {
        StyleSource::None => return None,
        StyleSource::Named(name) => return Some(name.to_string()),
        StyleSource::Resource(resource) => resource,
    };
    let path = resource.path.as_ref();
    let owner = resource
        .file
        .rsplit_once('/')
        .map_or(skin.meta.id.as_str(), |(owner, _)| owner);
    let qualified = if path.starts_with("pkg:") || owner == skin.meta.id {
        path.to_owned()
    } else {
        format!("pkg:{owner}/{path}")
    };
    entries
        .iter()
        .find(|(_, entry)| file(entry) == path || *file(entry) == qualified)
        .map(|(name, _)| name.clone())
}
