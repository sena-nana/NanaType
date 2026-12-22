//! Static WGSL residency and concrete scene-budget planning.
//!
//! Static planning owns package-wide facts: which programs can be referenced,
//! their ABI texture slots, compile cost, and declared capability layers.
//! Runtime planning evaluates those declarations against a real [`PartTree`]
//! and its cascade environment before counting concrete part instances,
//! per-instance shader layers, and draw passes.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::Arc;

use nanatype_wgsl::{ShaderCostError, ShaderProgram, ShaderProgramId};

use crate::compile::{CompiledSkinStyle, ResolveScratch, StyleResolveEnv};
use crate::contract::{PartId, PartNode, PartTree};
use crate::op::{NanaStyleOp, ShaderTarget, StyleSource};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShaderBudget {
    pub max_layers_per_part: usize,
    pub max_resident_programs: usize,
    pub max_passes: usize,
    pub max_texture_bytes: u64,
    pub max_compile_cost: u64,
    pub max_part_instances: usize,
}

impl Default for ShaderBudget {
    fn default() -> Self {
        Self {
            max_layers_per_part: 4,
            max_resident_programs: 32,
            max_passes: 32,
            max_texture_bytes: 64 * 1024 * 1024,
            max_compile_cost: 1_000_000,
            max_part_instances: 64,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShaderBudgetError {
    Unresolved {
        part: PartId,
        source: String,
    },
    TooManyLayers {
        part: PartId,
        path: Vec<usize>,
        count: usize,
        limit: usize,
    },
    TooManyPrograms {
        count: usize,
        limit: usize,
    },
    TooManyPasses {
        count: usize,
        limit: usize,
    },
    TooManyInstances {
        count: usize,
        limit: usize,
    },
    TextureBudgetExceeded {
        bytes: u64,
        limit: u64,
    },
    CompileBudgetExceeded {
        cost: u64,
        limit: u64,
    },
    SceneResolution {
        path: Vec<usize>,
        message: String,
    },
    CostOverflow(ShaderCostError),
}

impl fmt::Display for ShaderBudgetError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unresolved { part, source } => write!(
                formatter,
                "part `{part}` references undeclared shader/material `{source}`"
            ),
            Self::TooManyLayers {
                part,
                path,
                count,
                limit,
            } => write!(
                formatter,
                "part instance `{part}` at {path:?} requests {count} WGSL layers; the limit is {limit}"
            ),
            Self::TooManyPrograms { count, limit } => write!(
                formatter,
                "scene requests {count} resident WGSL programs; the limit is {limit}"
            ),
            Self::TooManyPasses { count, limit } => write!(
                formatter,
                "scene resolves {count} WGSL draw passes; the limit is {limit}"
            ),
            Self::TooManyInstances { count, limit } => write!(
                formatter,
                "scene resolves {count} shader-capable part instances; the limit is {limit}"
            ),
            Self::TextureBudgetExceeded { bytes, limit } => write!(
                formatter,
                "resident WGSL textures use {bytes} bytes; the limit is {limit}"
            ),
            Self::CompileBudgetExceeded { cost, limit } => write!(
                formatter,
                "resident WGSL compile cost is {cost}; the limit is {limit}"
            ),
            Self::SceneResolution { path, message } => write!(
                formatter,
                "failed to resolve shader budget for part at {path:?}: {message}"
            ),
            Self::CostOverflow(error) => {
                write!(formatter, "WGSL budget arithmetic failed: {error}")
            }
        }
    }
}

impl std::error::Error for ShaderBudgetError {}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
struct StaticShaderUsage {
    shader_declarations: usize,
    material_declarations: usize,
    parts: BTreeSet<PartId>,
    shader_layers: BTreeMap<PartId, BTreeSet<ShaderTarget>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
struct RuntimeShaderUsage {
    part_instances: usize,
    shader_layers: usize,
    material_layers: usize,
    passes: usize,
    max_layers_per_instance: usize,
    instances_by_part: BTreeMap<PartId, usize>,
    passes_by_program: BTreeMap<ShaderProgramId, usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ShaderBinding {
    source: StyleSource,
    material: bool,
    program: ShaderProgramId,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ShaderPlan {
    programs: BTreeMap<ShaderProgramId, u32>,
    /// One GPU texture allocation per `(program, texture slot)`. Program A and
    /// program B never share a resident texture even when their source pixels
    /// came from the same package resource.
    textures: BTreeMap<(ShaderProgramId, usize), u64>,
    compiled_cost: u64,
    texture_bytes: u64,
    static_usage: StaticShaderUsage,
    runtime_usage: Option<RuntimeShaderUsage>,
    bindings: BTreeMap<PartId, Vec<ShaderBinding>>,
}

impl ShaderPlan {
    pub fn programs(&self) -> &BTreeMap<ShaderProgramId, u32> {
        &self.programs
    }
    pub fn admits_program(&self, program: ShaderProgramId) -> bool {
        self.programs.contains_key(&program)
    }

    /// Whether any resolved style binding targets a part in `contract`.
    /// Hosts use this to skip constructing a runtime tree for interfaces that
    /// cannot submit a shader or material pass at all.
    pub fn binds_contract(&self, contract: &crate::contract::ContractId) -> bool {
        self.bindings.keys().any(|part| {
            &part.contract == contract
                || (contract.is_template()
                    && !contract.is_shared_template()
                    && part.contract.is_shared_template())
        })
    }

    pub fn binds_part(&self, part: &PartId) -> bool {
        plan_touches_part(self, part)
    }

    pub fn textures(&self) -> &BTreeMap<(ShaderProgramId, usize), u64> {
        &self.textures
    }

    pub fn compiled_cost(&self) -> u64 {
        self.compiled_cost
    }

    pub fn texture_bytes(&self) -> u64 {
        self.texture_bytes
    }

    /// Number of `-nt-shader` and `-nt-material` declarations in the compiled
    /// stylesheet, before media, state, and cascade selection.
    pub fn static_declaration_count(&self) -> usize {
        self.static_usage.shader_declarations + self.static_usage.material_declarations
    }

    pub fn static_shader_declaration_count(&self) -> usize {
        self.static_usage.shader_declarations
    }

    pub fn static_material_declaration_count(&self) -> usize {
        self.static_usage.material_declarations
    }

    /// Number of distinct part definitions with at least one static shader or
    /// material declaration. This is not a scene instance count.
    pub fn static_part_count(&self) -> usize {
        self.static_usage.parts.len()
    }

    /// Distinct `(part definition, shader target)` layers declared statically.
    pub fn static_shader_layer_count(&self) -> usize {
        self.static_usage
            .shader_layers
            .values()
            .map(BTreeSet::len)
            .sum()
    }

    pub fn static_layers(&self, part: &PartId) -> usize {
        self.static_usage
            .shader_layers
            .get(part)
            .map_or(0, BTreeSet::len)
    }

    pub fn runtime_part_instances(&self) -> Option<usize> {
        self.runtime_usage
            .as_ref()
            .map(|usage| usage.part_instances)
    }

    pub fn runtime_shader_layers(&self) -> Option<usize> {
        self.runtime_usage.as_ref().map(|usage| usage.shader_layers)
    }

    pub fn runtime_material_layers(&self) -> Option<usize> {
        self.runtime_usage
            .as_ref()
            .map(|usage| usage.material_layers)
    }

    /// Effective shader and material draw submissions after concrete cascade
    /// resolution. This is intentionally not the number of resident programs.
    pub fn runtime_passes(&self) -> Option<usize> {
        self.runtime_usage.as_ref().map(|usage| usage.passes)
    }

    pub fn runtime_max_layers_per_instance(&self) -> Option<usize> {
        self.runtime_usage
            .as_ref()
            .map(|usage| usage.max_layers_per_instance)
    }

    pub fn runtime_instances_by_part(&self) -> Option<&BTreeMap<PartId, usize>> {
        self.runtime_usage
            .as_ref()
            .map(|usage| &usage.instances_by_part)
    }

    pub fn runtime_passes_by_program(&self) -> Option<&BTreeMap<ShaderProgramId, usize>> {
        self.runtime_usage
            .as_ref()
            .map(|usage| &usage.passes_by_program)
    }

    /// Resolve a concrete part tree and attach runtime instance, layer, and
    /// pass accounting to this resident plan.
    ///
    /// Call this on a plan returned by [`plan_shader_budget`] for the same
    /// compiled stylesheet. Static declaration and residency limits are
    /// evaluated once by the static planner; this method evaluates the
    /// runtime-only limits after cascade and media resolution.
    pub fn evaluate_runtime_budget(
        mut self,
        style: &CompiledSkinStyle,
        tree: &PartTree,
        env: &StyleResolveEnv,
        budget: ShaderBudget,
    ) -> Result<Self, Vec<ShaderBudgetError>> {
        let mut usage = RuntimeShaderUsage::default();
        let mut errors = Vec::new();
        let mut scratch = ResolveScratch::default();
        let mut worst_layers = None;
        let mut path = Vec::new();

        collect_runtime_usage(
            &self,
            style,
            tree,
            &tree.root,
            env,
            &mut path,
            &mut scratch,
            &mut usage,
            &mut worst_layers,
            &mut errors,
        );

        if let Some((count, path, part)) = worst_layers
            && count > budget.max_layers_per_part
        {
            errors.push(ShaderBudgetError::TooManyLayers {
                part,
                path,
                count,
                limit: budget.max_layers_per_part,
            });
        }
        if usage.part_instances > budget.max_part_instances {
            errors.push(ShaderBudgetError::TooManyInstances {
                count: usage.part_instances,
                limit: budget.max_part_instances,
            });
        }
        if usage.passes > budget.max_passes {
            errors.push(ShaderBudgetError::TooManyPasses {
                count: usage.passes,
                limit: budget.max_passes,
            });
        }

        if errors.is_empty() {
            self.runtime_usage = Some(usage);
            Ok(self)
        } else {
            Err(errors)
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ShaderProgramUse<'a> {
    pub part: &'a PartId,
    pub source: &'a StyleSource,
    pub material: bool,
}

/// Resolve all static shader/material references and build the package-wide
/// residency plan. Runtime budgets are evaluated separately with
/// [`ShaderPlan::evaluate_runtime_budget`].
pub fn plan_shader_budget(
    style: &CompiledSkinStyle,
    budget: ShaderBudget,
    mut resolve: impl FnMut(ShaderProgramUse<'_>) -> Option<Arc<ShaderProgram>>,
) -> Result<ShaderPlan, Vec<ShaderBudgetError>> {
    let mut plan = ShaderPlan::default();
    let mut errors = Vec::new();

    for (part, operation) in style.nana_declarations() {
        visit_program_uses(operation, |source, material, target| {
            if matches!(source, StyleSource::None) {
                return;
            }
            let source_label = source_label(&source);
            let Some(program) = resolve(ShaderProgramUse {
                part,
                source: &source,
                material,
            }) else {
                errors.push(ShaderBudgetError::Unresolved {
                    part: part.clone(),
                    source: source_label,
                });
                return;
            };

            plan.static_usage.parts.insert(part.clone());
            if material {
                plan.static_usage.material_declarations += 1;
            } else {
                plan.static_usage.shader_declarations += 1;
                if let Some(target) = target {
                    plan.static_usage
                        .shader_layers
                        .entry(part.clone())
                        .or_default()
                        .insert(target);
                }
            }

            let program_id = program.id();
            plan.bindings
                .entry(part.clone())
                .or_default()
                .push(ShaderBinding {
                    source,
                    material,
                    program: program_id,
                });
            if let std::collections::btree_map::Entry::Vacant(entry) =
                plan.programs.entry(program_id)
            {
                entry.insert(program.compile_cost().expanded_cost());
                match u64::from(program.compile_cost().expanded_cost())
                    .checked_add(plan.compiled_cost)
                {
                    Some(cost) => plan.compiled_cost = cost,
                    None => errors.push(ShaderBudgetError::CostOverflow(
                        ShaderCostError::ArithmeticOverflow,
                    )),
                }
            }
            // The renderer always allocates both ABI texture slots as RGBA8,
            // including a 1x1 placeholder for an absent source texture.
            for slot in 0..2 {
                let id = (program_id, slot);
                if plan.textures.contains_key(&id) {
                    continue;
                }
                let bytes = match program.textures().get(slot) {
                    Some(texture) => match texture.byte_len() {
                        Ok(bytes) => bytes,
                        Err(error) => {
                            errors.push(ShaderBudgetError::CostOverflow(error));
                            continue;
                        }
                    },
                    None => 4,
                };
                plan.textures.insert(id, bytes);
                match plan.texture_bytes.checked_add(bytes) {
                    Some(total) => plan.texture_bytes = total,
                    None => errors.push(ShaderBudgetError::CostOverflow(
                        ShaderCostError::ArithmeticOverflow,
                    )),
                }
            }
        });
    }

    if plan.programs.len() > budget.max_resident_programs {
        errors.push(ShaderBudgetError::TooManyPrograms {
            count: plan.programs.len(),
            limit: budget.max_resident_programs,
        });
    }
    if plan.texture_bytes > budget.max_texture_bytes {
        errors.push(ShaderBudgetError::TextureBudgetExceeded {
            bytes: plan.texture_bytes,
            limit: budget.max_texture_bytes,
        });
    }
    if plan.compiled_cost > budget.max_compile_cost {
        errors.push(ShaderBudgetError::CompileBudgetExceeded {
            cost: plan.compiled_cost,
            limit: budget.max_compile_cost,
        });
    }

    if errors.is_empty() {
        Ok(plan)
    } else {
        Err(errors)
    }
}

#[allow(clippy::too_many_arguments)]
fn collect_runtime_usage(
    plan: &ShaderPlan,
    style: &CompiledSkinStyle,
    tree: &PartTree,
    node: &PartNode,
    env: &StyleResolveEnv,
    path: &mut Vec<usize>,
    scratch: &mut ResolveScratch,
    usage: &mut RuntimeShaderUsage,
    worst_layers: &mut Option<(usize, Vec<usize>, PartId)>,
    errors: &mut Vec<ShaderBudgetError>,
) {
    if plan_touches_part(plan, &node.part) {
        let resolved = match style.resolve_path_with_scratch(tree, path, env, scratch) {
            Ok(resolved) => resolved,
            Err(error) => {
                errors.push(ShaderBudgetError::SceneResolution {
                    path: path.clone(),
                    message: error.message,
                });
                None
            }
        };
        if let Some(resolved) = resolved {
            record_runtime_instance(plan, resolved, path, usage, worst_layers, errors);
        }
    }

    for (index, child) in node.children.iter().enumerate() {
        path.push(index);
        collect_runtime_usage(
            plan,
            style,
            tree,
            child,
            env,
            path,
            scratch,
            usage,
            worst_layers,
            errors,
        );
        path.pop();
    }
}

fn record_runtime_instance(
    plan: &ShaderPlan,
    resolved: crate::compile::ResolvedPartStyle,
    path: &[usize],
    usage: &mut RuntimeShaderUsage,
    worst_layers: &mut Option<(usize, Vec<usize>, PartId)>,
    errors: &mut Vec<ShaderBudgetError>,
) {
    let ordinary = resolved
        .nana_ops
        .iter()
        .filter(|operation| !matches!(operation, NanaStyleOp::DecorSpec(_)));
    record_runtime_layers(
        plan,
        &resolved.part,
        ordinary,
        path,
        usage,
        worst_layers,
        errors,
    );
    for operation in &resolved.nana_ops {
        if matches!(operation, NanaStyleOp::DecorSpec(_)) {
            record_runtime_layers(
                plan,
                &resolved.part,
                std::iter::once(operation),
                path,
                usage,
                worst_layers,
                errors,
            );
        }
    }
}

fn record_runtime_layers<'a>(
    plan: &ShaderPlan,
    part: &PartId,
    operations: impl Iterator<Item = &'a NanaStyleOp>,
    path: &[usize],
    usage: &mut RuntimeShaderUsage,
    worst_layers: &mut Option<(usize, Vec<usize>, PartId)>,
    errors: &mut Vec<ShaderBudgetError>,
) {
    let mut shader_layers = 0usize;
    let mut material_layers = 0usize;
    let mut programs = Vec::new();
    for operation in operations {
        visit_program_uses(operation, |source, material, _| {
            if matches!(source, StyleSource::None) {
                return;
            }
            if material {
                material_layers += 1;
            } else {
                shader_layers += 1;
            }
            match binding_program(plan, part, &source, material) {
                Some(program) => {
                    programs.push(program);
                }
                None => errors.push(ShaderBudgetError::Unresolved {
                    part: part.clone(),
                    source: source_label(&source),
                }),
            }
        });
    }

    let instance_passes = shader_layers + material_layers;
    if instance_passes > 0 {
        usage.part_instances += 1;
        usage.shader_layers += shader_layers;
        usage.material_layers += material_layers;
        match usage.passes.checked_add(instance_passes) {
            Some(passes) => usage.passes = passes,
            None => errors.push(ShaderBudgetError::CostOverflow(
                ShaderCostError::ArithmeticOverflow,
            )),
        }
        for program in programs {
            *usage.passes_by_program.entry(program).or_default() += 1;
        }
        usage.max_layers_per_instance = usage.max_layers_per_instance.max(shader_layers);
        *usage.instances_by_part.entry(part.clone()).or_default() += 1;
        if worst_layers
            .as_ref()
            .is_none_or(|(count, _, _)| shader_layers > *count)
        {
            *worst_layers = Some((shader_layers, path.to_vec(), part.clone()));
        }
    }
}

fn visit_program_uses(
    operation: &NanaStyleOp,
    mut visit: impl FnMut(StyleSource, bool, Option<ShaderTarget>),
) {
    match operation {
        NanaStyleOp::Shader(shader) => visit(shader.source.clone(), false, Some(shader.target)),
        NanaStyleOp::Material(material) => visit(material.source.clone(), true, None),
        NanaStyleOp::DecorSpec(decor) => {
            if let Some(source) = &decor.shader {
                visit(source.clone(), false, Some(ShaderTarget::Fill));
            }
            if let Some(material) = &decor.material {
                visit(StyleSource::Named(Arc::clone(material)), true, None);
            }
            if let Some(material) = &decor.border_material {
                visit(StyleSource::Named(Arc::clone(material)), true, None);
            }
        }
        _ => {}
    }
}

fn binding_program(
    plan: &ShaderPlan,
    part: &PartId,
    source: &StyleSource,
    material: bool,
) -> Option<ShaderProgramId> {
    if let Some(program) = plan
        .bindings
        .get(part)
        .and_then(|bindings| matching_program(bindings, source, material))
    {
        return Some(program);
    }
    if part.contract.is_template() && !part.contract.is_shared_template() {
        return plan
            .bindings
            .iter()
            .filter(|(binding_part, _)| {
                binding_part.contract.is_shared_template() && binding_part.name == part.name
            })
            .find_map(|(_, bindings)| matching_program(bindings, source, material));
    }
    None
}

fn plan_touches_part(plan: &ShaderPlan, part: &PartId) -> bool {
    plan.bindings.contains_key(part)
        || (part.contract.is_template()
            && !part.contract.is_shared_template()
            && plan.bindings.keys().any(|binding_part| {
                binding_part.contract.is_shared_template() && binding_part.name == part.name
            }))
}

fn matching_program(
    bindings: &[ShaderBinding],
    source: &StyleSource,
    material: bool,
) -> Option<ShaderProgramId> {
    bindings
        .iter()
        .find(|binding| binding.material == material && binding.source == *source)
        .map(|binding| binding.program)
}

fn source_label(source: &StyleSource) -> String {
    match source {
        StyleSource::Named(name) => name.to_string(),
        StyleSource::Resource(resource) => resource.path.to_string(),
        StyleSource::None => "none".to_owned(),
    }
}
