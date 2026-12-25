//! Skin-owned pixel functions, rendered beneath dialogue text. The host owns
//! bindings, targets, masks, clocks, error handling and every resource budget.
mod compiler;
mod policy;
mod renderer;

use super::effects::{CustomGpuHandle, custom_gpu_view};
use super::{Stage, dialogue::Source, surface::Surface};
use crate::windows::OverlayId;
use nana_ui::runtime::view::{AnyView, IntoView, Signal, dynamic, signal, widget};
use nanatype_core::DisplayView;
use nanatype_pkg::ShaderTarget;
use nanatype_skin::{PreparedSkin, check_skin_template_compat};
use nanatype_style::{PartTree, StyleResolveEnv};
use nanatype_template::{TemplateNode, TemplateSpec};
use nanatype_wgsl::{ShaderActive, ShaderProgram, ShaderProgramId, ShaderSpec};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::{
    Arc, LazyLock, Mutex, Weak,
    atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
};

#[cfg(test)]
pub(in crate::ui) use policy::disable_for_test;
pub use policy::{
    close_guard, flush_guard, guard_material, has_notices, init_guard, policy_epoch,
    retry_disabled, set_cost_budget, take_notices,
};
pub use renderer::{cache_stats, collect_garbage, kept_versions, register, set_rest_frames};

use policy::{stopped, throttled};

pub(super) const RENDERER: &str = "nanatype.skin-shader-v1";
pub(super) const SLOT_FLOATS: usize = nanatype_wgsl::MAX_SHADER_SLOTS * 4;
pub(super) const SLOT_BYTES: usize = SLOT_FLOATS * 4;
/// Events of a program at rest: settled, fully revealed, no continue mark.
pub(super) const REST_EVENTS: [f32; 4] = [2., 2., 1., 0.];
/// The input box holds a shown line; no typing events.
/// Stillness values when idle (`idle_age`, `prev_idle_age`, `activity_age`; the last
/// slot carries the meter's progress, filled in with the uniforms).
pub(super) const REST_IDLE: [f32; 4] = [0., 0., 10., 0.];

pub(super) static MATERIALS: LazyLock<super::effects::Registry<Material>> =
    LazyLock::new(Default::default);
static WARMING_COUNT: AtomicUsize = AtomicUsize::new(0);

/// Runtime shader admission snapshot. `Unmanaged` keeps the legacy behavior
/// for skins without a compiled CSS shader plan; `Programs` is the subset
/// admitted after evaluating real part instances and passes; `Denied` fails
/// closed when that evaluation rejects the scene.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum RuntimeShaderDecision {
    Unmanaged,
    Programs(Arc<[ShaderProgramId]>),
    Denied,
}

impl RuntimeShaderDecision {
    pub(crate) fn from_part_tree(
        skin: &PreparedSkin,
        tree: &PartTree,
        env: &StyleResolveEnv,
    ) -> Result<Self, Vec<nanatype_style::ShaderBudgetError>> {
        match skin.evaluate_runtime_shader_plan(tree, env)? {
            Some(plan) => {
                if plan.runtime_part_instances().unwrap_or(0) == 0 {
                    return Ok(Self::Programs(Arc::<[ShaderProgramId]>::from([])));
                }
                Ok(Self::Programs(
                    plan.programs().keys().copied().collect::<Vec<_>>().into(),
                ))
            }
            None => Ok(Self::Unmanaged),
        }
    }

    pub(crate) fn admits(&self, skin: &PreparedSkin, shader: &str) -> bool {
        let Some(program) = skin.shader_programs.get(shader) else {
            return false;
        };
        match self {
            Self::Unmanaged => skin
                .shader_plan
                .as_ref()
                .is_none_or(|plan| plan.admits_program(program.id())),
            Self::Programs(programs) => programs.binary_search(&program.id()).is_ok(),
            Self::Denied => false,
        }
    }

    pub(super) fn admits_program_id(&self, program: ShaderProgramId) -> bool {
        match self {
            Self::Unmanaged => true,
            Self::Programs(programs) => programs.binary_search(&program).is_ok(),
            Self::Denied => false,
        }
    }

    pub(crate) fn report_denied(skin: &PreparedSkin, errors: &[nanatype_style::ShaderBudgetError]) {
        nanatype_diag::report!(
            crate::diag::SKIN_STYLE_SHADER_BUDGET;
            "skin={} scene shader budget: {}",
            skin.meta.id,
            errors
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join("; ")
        );
    }
}

/// Runtime shader admission for one concrete scene build. `Dynamic` lets a
/// scene re-admit the same retained view tree when concrete instance counts,
/// conditions, or viewport constraints change. Every shader/material layer
/// watches that decision independently, so changing admission never rebuilds
/// component slots or unrelated content.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum RuntimeShaderAdmission {
    Unmanaged,
    Programs(Arc<[ShaderProgramId]>),
    Denied,
    Dynamic(Signal<RuntimeShaderDecision>),
}

impl RuntimeShaderAdmission {
    pub(crate) fn unmanaged() -> Self {
        Self::Unmanaged
    }

    pub(crate) fn dynamic() -> (Self, Signal<RuntimeShaderDecision>) {
        let decision = signal(RuntimeShaderDecision::Denied);
        (Self::Dynamic(decision), decision)
    }

    pub(crate) fn from_part_tree(
        skin: &PreparedSkin,
        tree: &PartTree,
        env: &StyleResolveEnv,
    ) -> Self {
        match RuntimeShaderDecision::from_part_tree(skin, tree, env) {
            Ok(decision) => decision.into(),
            Err(errors) => {
                RuntimeShaderDecision::report_denied(skin, &errors);
                Self::Denied
            }
        }
    }

    pub(crate) fn admits(&self, skin: &PreparedSkin, shader: &str) -> bool {
        match self {
            Self::Unmanaged => RuntimeShaderDecision::Unmanaged.admits(skin, shader),
            Self::Programs(programs) => {
                RuntimeShaderDecision::Programs(Arc::clone(programs)).admits(skin, shader)
            }
            Self::Denied => false,
            Self::Dynamic(decision) => decision.get_untracked().admits(skin, shader),
        }
    }

    fn admits_program(&self, skin: &PreparedSkin, program: ShaderProgramId) -> bool {
        match self {
            Self::Unmanaged => skin
                .shader_plan
                .as_ref()
                .is_none_or(|plan| plan.admits_program(program)),
            Self::Programs(programs) => programs.binary_search(&program).is_ok(),
            Self::Denied => false,
            Self::Dynamic(decision) => decision.get().admits_program_id(program),
        }
    }

    fn may_be_admitted(&self, skin: &PreparedSkin, shader: &str) -> bool {
        let Some(program) = skin.shader_programs.get(shader) else {
            return false;
        };
        match self {
            Self::Unmanaged => skin
                .shader_plan
                .as_ref()
                .is_none_or(|plan| plan.admits_program(program.id())),
            Self::Programs(programs) => programs.binary_search(&program.id()).is_ok(),
            Self::Denied => false,
            // The concrete decision may currently be `Denied`; keeping the
            // reactive wrapper alive is what lets a later below-budget state
            // mount the GPU view without rebuilding the host component.
            Self::Dynamic(_) => skin
                .shader_plan
                .as_ref()
                .is_some_and(|plan| plan.admits_program(program.id())),
        }
    }
}

impl From<RuntimeShaderDecision> for RuntimeShaderAdmission {
    fn from(decision: RuntimeShaderDecision) -> Self {
        match decision {
            RuntimeShaderDecision::Unmanaged => Self::Unmanaged,
            RuntimeShaderDecision::Programs(programs) => Self::Programs(programs),
            RuntimeShaderDecision::Denied => Self::Denied,
        }
    }
}

thread_local! {
    static ACTIVE_SCENE_ADMISSION: RefCell<Vec<RuntimeShaderAdmission>> =
        const { RefCell::new(Vec::new()) };
}

pub(crate) struct SceneShaderAdmissionGuard {
    active: bool,
}

impl Drop for SceneShaderAdmissionGuard {
    fn drop(&mut self) {
        if self.active {
            ACTIVE_SCENE_ADMISSION.with(|stack| {
                stack.borrow_mut().pop();
            });
        }
    }
}

pub(crate) fn enter_scene_shader_admission(
    admission: RuntimeShaderAdmission,
) -> SceneShaderAdmissionGuard {
    ACTIVE_SCENE_ADMISSION.with(|stack| stack.borrow_mut().push(admission));
    SceneShaderAdmissionGuard { active: true }
}

fn active_scene_admission() -> Option<RuntimeShaderAdmission> {
    ACTIVE_SCENE_ADMISSION.with(|stack| stack.borrow().last().cloned())
}

pub(crate) fn admission_allows_material(skin: &PreparedSkin, name: &str) -> bool {
    let Some(program) = skin.material_programs.get(name) else {
        return false;
    };
    match active_scene_admission() {
        Some(admission) => admission.admits_program(skin, program.id()),
        None => skin
            .shader_plan
            .as_ref()
            .is_none_or(|plan| plan.admits_program(program.id())),
    }
}

pub(crate) fn admits_shader(
    skin: &PreparedSkin,
    shader: &str,
    admission: Option<&RuntimeShaderAdmission>,
) -> bool {
    let active = admission.cloned().or_else(active_scene_admission);
    match active {
        Some(admission) => admission.may_be_admitted(skin, shader),
        None => {
            let Some(program) = skin.shader_programs.get(shader) else {
                return false;
            };
            skin.shader_plan
                .as_ref()
                .is_none_or(|plan| plan.admits_program(program.id()))
        }
    }
}

fn runnable(skin: &PreparedSkin, id: &str) -> bool {
    skin.shaders
        .get(id)
        .is_some_and(|s| s.intensity > 0. && s.animated)
        && skin
            .shader_programs
            .get(id)
            .is_some_and(|p| !stopped(p.hash()))
}

/// Skin backgrounds may move: skin motion is on and reduced motion is off.
/// Off, each program is drawn once at rest and reused.
pub fn motion(ui: Stage) -> bool {
    !ui.chrome.reduced_motion.get_untracked()
        && ui.chrome.settings.with_untracked(|s| s.skin.motion)
}

pub fn enabled(ui: Stage) -> bool {
    motion(ui)
        && ui
            .chrome
            .settings
            .with_untracked(|s| s.skin.advanced_effects)
}

pub fn animating(ui: Stage) -> bool {
    wake(ui) != Wake::Idle
}

/// When a program's picture next changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wake {
    /// It holds still until something else redraws it.
    Idle,
    /// The next step of a stepped animation, in session milliseconds.
    At(u64),
    Continuous,
}

impl Wake {
    /// The sooner of two.
    pub fn or(self, other: Self) -> Self {
        match (self, other) {
            (Self::Continuous, _) | (_, Self::Continuous) => Self::Continuous,
            (Self::At(a), Self::At(b)) => Self::At(a.min(b)),
            (Self::At(at), Self::Idle) | (Self::Idle, Self::At(at)) => Self::At(at),
            (Self::Idle, Self::Idle) => Self::Idle,
        }
    }
}

/// Whether `spec` moves whatever the line does.
fn always(spec: &ShaderSpec) -> bool {
    spec.active.is_empty() || spec.active.contains(&ShaderActive::Always)
}

/// Whether `spec` declares itself moving for `events` (see [`event_values`]).
fn active(spec: &ShaderSpec, events: [f32; 4]) -> bool {
    always(spec)
        || spec.active.iter().any(|a| match *a {
            ShaderActive::Always => true,
            ShaderActive::Typing => events[2] < 1.,
            ShaderActive::Waiting => events[3] > 0.5,
            ShaderActive::Line(s) => events[0] < s,
            ShaderActive::Speaker(s) => events[1] < s,
        })
}

/// The frame a moving `spec` needs after `now`.
fn next_frame(spec: &ShaderSpec, now: u64) -> Wake {
    if spec.cadence > 0. {
        let steps = (now as f64 * f64::from(spec.cadence) / 1000.).floor();
        Wake::At(((steps + 1.) * 1000. / f64::from(spec.cadence)).ceil() as u64)
    } else {
        Wake::Continuous
    }
}

/// The loop clock `spec` shows at `now`: held at the start of its step,
/// rounded up so a program reads the step it is in, not the one before.
pub(super) fn stepped(spec: &ShaderSpec, now: u64) -> u64 {
    if spec.cadence > 0. {
        let steps = (now as f64 * f64::from(spec.cadence) / 1000.).floor();
        (steps * 1000. / f64::from(spec.cadence)).ceil() as u64
    } else {
        now
    }
}

/// When the display's programs next change.
pub fn wake(ui: Stage) -> Wake {
    // A renderer can discover a compiler failure after Host::finish. Keep one
    // callback alive so its notice reaches the operator before the track sleeps.
    if policy::has_notices() {
        return Wake::Continuous;
    }
    if warming(ui, Source::Display) {
        return Wake::Continuous;
    }
    if !enabled(ui) {
        return Wake::Idle;
    }
    let now = crate::clock::frame_ms();
    let settings = ui.chrome.settings.get_untracked();
    let external = ui.scene.external_templates.get_untracked();
    let overlay_id = ui.display.overlay_id();
    let (primary_skin, _) = ui.scene.effective_skin_and_urls_untracked(
        &overlay_id,
        &ui.display.skin.get_untracked(),
        &ui.display.asset_urls.get_untracked(),
    );

    let mut wake = {
        let size = ui.display.canvas_size(ui.scene, ui.chrome, &primary_skin);
        let display_empty = ui.display.display.with_untracked(|d| d.empty);
        let force_universal = overlay_id
            .overlay_settings(&settings)
            .is_some_and(|o| o.force_universal_template);
        let meta = ui
            .scene
            .resolve_overlay_meta_untracked(ui.chrome, &overlay_id, &primary_skin);
        let key = ShaderCacheQuery {
            scope: overlay_id.clone(),
            skin: &primary_skin,
            external: &external,
            template_id: meta.as_ref().map(|m| m.id.as_str()),
            force_universal,
            size,
        };
        cached_overlay_shaders(
            key,
            || {
                meta.as_ref().map_or_else(
                    || (Vec::new(), Vec::new()),
                    |m| resolve_template_shaders(&primary_skin, &m.spec, size, force_universal),
                )
            },
            |dialogue_ids, kit_ids| {
                wake_for_resolved_ids(ui, &primary_skin, dialogue_ids, kit_ids, display_empty, now)
            },
        )
    };

    if matches!(overlay_id, OverlayId::Display | OverlayId::Lyrics)
        && !settings.overlays.custom.is_empty()
    {
        for cfg in &settings.overlays.custom {
            let active = cfg.overlay.visible
                || settings
                    .output
                    .custom
                    .get(&cfg.id)
                    .is_some_and(|o| o.enabled);
            if !active {
                continue;
            }
            wake = wake.or(custom_wake(ui, cfg, now, |lyrics| {
                overlay_id != OverlayId::Lyrics || lyrics
            }));
        }
    }

    wake
}

/// When the programs on one component window next change. `wanted` takes
/// whether the window follows the lyrics.
fn custom_wake(
    ui: Stage,
    cfg: &nanatype_settings::SceneOverlayConfig,
    now: u64,
    wanted: impl FnOnce(bool) -> bool,
) -> Wake {
    let settings_external = ui.scene.external_templates.get_untracked();
    let custom_id = OverlayId::Custom(cfg.id.clone());
    let (custom_skin, _) = ui.scene.effective_skin_and_urls_untracked(
        &custom_id,
        &ui.display.skin.get_untracked(),
        &ui.display.asset_urls.get_untracked(),
    );
    let Some(meta) = ui
        .scene
        .resolve_overlay_meta_untracked(ui.chrome, &custom_id, &custom_skin)
    else {
        return Wake::Idle;
    };
    let is_lyrics = meta.uses_lyrics_stream;
    if !wanted(is_lyrics) {
        return Wake::Idle;
    }
    let stream_stage = if is_lyrics && ui.display.overlay_id() != OverlayId::Lyrics {
        ui.lyrics_display()
    } else {
        ui
    };
    let stream_empty = stream_stage.display.display.with_untracked(|d| d.empty);
    let size = ui
        .scene
        .custom_overlay_sizes
        .with_untracked(|m| m.get(&cfg.id).copied())
        .or(cfg.overlay.size)
        .unwrap_or([meta.default_bounds.0, meta.default_bounds.1]);
    let key = ShaderCacheQuery {
        scope: custom_id,
        skin: &custom_skin,
        external: &settings_external,
        template_id: cfg.overlay.template.as_deref(),
        force_universal: cfg.overlay.force_universal_template,
        size,
    };
    cached_overlay_shaders(
        key,
        || {
            resolve_template_shaders(
                &custom_skin,
                &meta.spec,
                size,
                cfg.overlay.force_universal_template,
            )
        },
        |dialogue_ids, kit_ids| {
            wake_for_resolved_ids(
                stream_stage,
                &custom_skin,
                dialogue_ids,
                kit_ids,
                stream_empty,
                now,
            )
        },
    )
}

/// [`wake`] for the component window `id` itself: its own programs, whether or
/// not it shows the dialogue.
pub fn component_wake(ui: Stage, id: &str) -> Wake {
    if !enabled(ui) {
        return Wake::Idle;
    }
    let settings = ui.chrome.settings.get_untracked();
    settings
        .overlays
        .custom
        .iter()
        .find(|cfg| cfg.id == id)
        .map_or(Wake::Idle, |cfg| {
            custom_wake(ui, cfg, crate::clock::frame_ms(), |_| true)
        })
}

fn wake_for_resolved_ids(
    ui: Stage,
    skin: &PreparedSkin,
    dialogue_ids: &[String],
    kit_ids: &[String],
    display_empty: bool,
    now: u64,
) -> Wake {
    let mut events = None;
    let kit_wake = eval_ids(ui, skin, kit_ids, &mut events, display_empty, now);
    if display_empty {
        kit_wake
    } else {
        kit_wake.or(eval_ids(
            ui,
            skin,
            dialogue_ids,
            &mut events,
            display_empty,
            now,
        ))
    }
}

fn eval_ids(
    ui: Stage,
    skin: &PreparedSkin,
    ids: &[String],
    events: &mut Option<[f32; 4]>,
    display_empty: bool,
    now: u64,
) -> Wake {
    ids.iter()
        .filter(|id| runnable(skin, id))
        .fold(Wake::Idle, |wake, id| {
            let spec = &skin.shaders[id];
            // Line state only for programs that wait on it (never synthesize
            // live dialogue events while the display stream is empty).
            let moving = always(spec)
                || active(
                    spec,
                    *events.get_or_insert_with(|| {
                        if display_empty {
                            REST_EVENTS
                        } else {
                            event_values(ui, Source::Display, now)
                        }
                    }),
                );
            if moving {
                wake.or(next_frame(spec, now))
            } else {
                wake
            }
        })
}

fn collect_node_kit_shaders(
    node: &TemplateNode,
    skin: &PreparedSkin,
    size: [f32; 2],
    uses_dialogue: &mut bool,
    kit_ids: &mut Vec<String>,
) {
    match &node.kind {
        nanatype_template::TemplateNodeKind::Box { children, .. }
        | nanatype_template::TemplateNodeKind::Row { children, .. }
        | nanatype_template::TemplateNodeKind::Column { children, .. }
        | nanatype_template::TemplateNodeKind::Marquee { children, .. } => {
            for child in children {
                collect_node_kit_shaders(child, skin, size, uses_dialogue, kit_ids);
            }
        }
        nanatype_template::TemplateNodeKind::List { item, .. } => {
            collect_node_kit_shaders(item, skin, size, uses_dialogue, kit_ids);
        }
        nanatype_template::TemplateNodeKind::KitComponent {
            component,
            variant,
            density,
            slots,
            ..
        } => {
            let states = super::scene::style_runtime::host_part_states(
                size,
                false,
                [
                    ("variant", variant.as_deref().unwrap_or("default")),
                    ("density", density.unwrap_or_default().as_str()),
                ],
            );
            for part in ["surface", "root"] {
                let patch = super::scene::style_runtime::resolve_host_part_style(
                    skin,
                    component.css_tag_name(),
                    part,
                    states.clone(),
                    size,
                    false,
                );
                for op in patch.nana_ops {
                    if let nanatype_style::NanaStyleOp::Shader(shader) = op
                        && !matches!(shader.target, nanatype_style::ShaderTarget::Artwork)
                    {
                        let name = skin.shader_id(&shader.source);
                        if let Some(name) = name
                            && !kit_ids.contains(&name)
                        {
                            kit_ids.push(name);
                        }
                    }
                }
            }
            for slot_children in slots.values() {
                for child in slot_children {
                    collect_node_kit_shaders(child, skin, size, uses_dialogue, kit_ids);
                }
            }
        }
        nanatype_template::TemplateNodeKind::DisplayTrack { children, .. } => {
            *uses_dialogue = true;
            for child in children {
                collect_node_kit_shaders(child, skin, size, uses_dialogue, kit_ids);
            }
        }
        nanatype_template::TemplateNodeKind::LogFeed { children, .. } => {
            for child in children {
                collect_node_kit_shaders(child, skin, size, uses_dialogue, kit_ids);
            }
        }
        nanatype_template::TemplateNodeKind::Text { .. }
        | nanatype_template::TemplateNodeKind::RichText { .. }
        | nanatype_template::TemplateNodeKind::RichTextReveal { .. }
        | nanatype_template::TemplateNodeKind::Image { .. } => {}
    }
}

fn resolve_template_shaders(
    skin: &PreparedSkin,
    tmpl: &TemplateSpec,
    size: [f32; 2],
    force_universal: bool,
) -> (Vec<String>, Vec<String>) {
    let is_builtin_dialogue = tmpl.id == nanatype_template::TEMPLATE_DIALOGUE
        || tmpl.id == nanatype_template::TEMPLATE_SUBTITLE_LINE;
    let compat = check_skin_template_compat(skin, &tmpl.used_components);
    let can_render_kit = compat.compatible || force_universal;
    if !can_render_kit && !is_builtin_dialogue {
        return (Vec::new(), Vec::new());
    }
    let mut uses_dialogue = is_builtin_dialogue;
    let mut kit_ids = Vec::new();
    if can_render_kit {
        collect_node_kit_shaders(&tmpl.root, skin, size, &mut uses_dialogue, &mut kit_ids);
    }
    let dialogue_ids = if uses_dialogue {
        dialogue_shader_ids(skin)
    } else {
        Vec::new()
    };
    (dialogue_ids, kit_ids)
}

/// Every program the stylesheet binds to a part of the dialogue, whatever the
/// line's states: a wake that comes too often costs a frame, a missed one
/// freezes the artwork.
pub(crate) fn dialogue_shader_ids(skin: &PreparedSkin) -> Vec<String> {
    let mut ids: Vec<String> = skin
        .dialogue_declarations()
        .filter_map(|op| match op {
            nanatype_style::NanaStyleOp::Shader(shader) => Some(&shader.source),
            nanatype_style::NanaStyleOp::DecorSpec(decor) => decor.shader.as_ref(),
            _ => None,
        })
        .filter_map(|source| skin.shader_id(source))
        .collect();
    ids.sort_unstable();
    ids.dedup();
    ids
}

struct CachedOverlayShaders {
    scope: OverlayId,
    skin: Weak<PreparedSkin>,
    ext_ptr: usize,
    template_id: Option<String>,
    force_universal: bool,
    size_bits: [u32; 2],
    dialogue_ids: Vec<String>,
    kit_ids: Vec<String>,
}

const MAX_SHADER_CACHE_ENTRIES: usize = 16;

#[cfg(test)]
static SHADER_CACHE_MISSES: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    /// Resolved shaders per `(scope, skin, external_templates, template, force_universal, size)`.
    /// Keyed across overlays so Display and Lyrics stop thrashing a single slot every loop turn.
    static DISPLAY_SHADERS: std::cell::RefCell<Vec<CachedOverlayShaders>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

struct ShaderCacheQuery<'a> {
    scope: OverlayId,
    skin: &'a Arc<PreparedSkin>,
    external: &'a Arc<BTreeMap<String, TemplateSpec>>,
    template_id: Option<&'a str>,
    force_universal: bool,
    size: [f32; 2],
}

fn cached_overlay_shaders<R>(
    query: ShaderCacheQuery<'_>,
    build: impl FnOnce() -> (Vec<String>, Vec<String>),
    f: impl FnOnce(&[String], &[String]) -> R,
) -> R {
    let ShaderCacheQuery {
        scope,
        skin,
        external,
        template_id,
        force_universal,
        size,
    } = query;
    let ext_ptr = Arc::as_ptr(external) as usize;
    let size_bits = size.map(f32::to_bits);
    let mut f = Some(f);
    let hit = DISPLAY_SHADERS.with_borrow(|cache| {
        cache
            .iter()
            .position(|e| {
                e.scope == scope
                    && e.ext_ptr == ext_ptr
                    && e.force_universal == force_universal
                    && e.size_bits == size_bits
                    && e.template_id.as_deref() == template_id
                    && e.skin.upgrade().is_some_and(|c| Arc::ptr_eq(&c, skin))
            })
            .map(|pos| {
                f.take().expect("called once")(&cache[pos].dialogue_ids, &cache[pos].kit_ids)
            })
    });
    if let Some(res) = hit {
        return res;
    }
    #[cfg(test)]
    SHADER_CACHE_MISSES.fetch_add(1, Ordering::Relaxed);
    let (dialogue_ids, kit_ids) = build();
    DISPLAY_SHADERS.with_borrow_mut(|cache| {
        cache.retain(|e| {
            e.skin.strong_count() > 0
                && !(e.scope == scope && e.skin.upgrade().is_some_and(|c| Arc::ptr_eq(&c, skin)))
        });
        if cache.len() >= MAX_SHADER_CACHE_ENTRIES {
            cache.remove(0);
        }
        cache.push(CachedOverlayShaders {
            scope,
            skin: Arc::downgrade(skin),
            ext_ptr,
            template_id: template_id.map(str::to_owned),
            force_universal,
            size_bits,
            dialogue_ids,
            kit_ids,
        });
        let entry = cache.last().expect("just pushed");
        f.take().expect("called once")(&entry.dialogue_ids, &entry.kit_ids)
    })
}

pub fn preview_animating(ui: Stage) -> bool {
    if policy::has_notices() {
        return true;
    }
    if warming(ui, Source::Preview) {
        return true;
    }
    enabled(ui)
        && ui.chrome.shader_preview.get_untracked()
        && ui.chrome.live_preview.get()
        && MATERIALS.snapshot().into_iter().any(|m| {
            m.source == Source::Preview
                && m.spec.animated
                && m.spec.intensity > 0.
                && !stopped(m.program.hash())
        })
}

/// When the input window next needs a frame: only while a GPU policy notice
/// is showing.
pub fn input_wake(_ui: Stage) -> Wake {
    if policy::has_notices() {
        Wake::Continuous
    } else {
        Wake::Idle
    }
}

pub(super) struct Material {
    warming: AtomicBool,
    settled: Settled,
    /// The untransformed layout canvas; preview scaling is paint-only.
    pub logical_size: Arc<Mutex<[f32; 2]>>,
    pub id: u64,
    pub ui: Stage,
    pub source: Source,
    /// Painted on a template's component or the message log, which stay up
    /// between lines, rather than on the dialogue, which leaves with its line.
    pub component: bool,
    pub surface: Surface,
    pub full_coverage: bool,
    pub program: Arc<ShaderProgram>,
    pub spec: ShaderSpec,
    pub palette: [[f32; 4]; 4],
    /// `param(i)` slots packed from `spec.bindings` and the skin's params.
    pub slots: Box<[f32; SLOT_FLOATS]>,
    /// `EffectInput::progress`: the meter this is painted on, 0 elsewhere. A new
    /// value builds a new material, so a kept picture never shows an old one.
    pub progress: f32,
    /// Optional runtime texture overrides (e.g. live album cover art) per slot `0..2`.
    pub dynamic_textures: [Option<Arc<nanatype_wgsl::ShaderTexture>>; 2],
}

/// Whether a program at rest has drawn its final picture, for outputs that
/// keep theirs. A draw that misses it starts a new epoch, so no output keeps a
/// picture without it because another one already has it.
#[derive(Default)]
pub(super) struct Settled {
    epoch: AtomicU64,
    drawn: AtomicBool,
}

impl Settled {
    pub(super) fn set(&self, drawn: bool) {
        if !drawn {
            self.epoch.fetch_add(1, Ordering::AcqRel);
        }
        self.drawn.store(drawn, Ordering::Release);
    }

    /// Changes whenever a kept picture may be out of date; `None` until drawn.
    pub(super) fn version(&self) -> Option<u64> {
        self.drawn
            .load(Ordering::Acquire)
            .then(|| self.epoch.load(Ordering::Acquire))
    }
}

impl Material {
    /// Nothing to paint on: the line this belongs to is gone.
    pub(super) fn lineless(&self) -> bool {
        !self.component
            && self.source == Source::Display
            && self.ui.display.display.with_untracked(|v| v.empty)
    }

    fn new_warming(initial: bool) -> AtomicBool {
        if initial {
            WARMING_COUNT.fetch_add(1, Ordering::Release);
        }
        AtomicBool::new(initial)
    }

    pub(super) fn is_warming(&self) -> bool {
        self.warming.load(Ordering::Relaxed)
    }

    pub(super) fn set_warming(&self, value: bool) {
        let prev = self.warming.swap(value, Ordering::AcqRel);
        if !prev && value {
            WARMING_COUNT.fetch_add(1, Ordering::Release);
        } else if prev && !value {
            WARMING_COUNT.fetch_sub(1, Ordering::Release);
        }
    }
}

impl Drop for Material {
    fn drop(&mut self) {
        if self.warming.swap(false, Ordering::AcqRel) {
            WARMING_COUNT.fetch_sub(1, Ordering::Release);
        }
        MATERIALS.remove(self.id);
    }
}

/// Pack `bindings` one `vec4` each: scalars in `x`, colours as linear
/// straight-alpha `rgba` (as the palette), lists component by component.
fn pack_slots(
    bindings: &[nanatype_wgsl::SlotBinding],
    values: &std::collections::BTreeMap<String, nanatype_template::Resolved>,
) -> Box<[f32; SLOT_FLOATS]> {
    use nanatype_template::Resolved;
    use nanatype_wgsl::{SlotBinding, SlotComponent};
    let mut out = Box::new([0f32; SLOT_FLOATS]);
    let scalar = |id: &str| values.get(id).and_then(Resolved::scalar).unwrap_or(0.);
    for (slot, binding) in out.as_chunks_mut::<4>().0.iter_mut().zip(bindings) {
        match binding {
            SlotBinding::Number(v) => slot[0] = *v,
            SlotBinding::Param(id) => match values.get(id) {
                Some(Resolved::Color(c)) => slot.copy_from_slice(&color(*c)),
                _ => slot[0] = scalar(id),
            },
            SlotBinding::Tuple(parts) => {
                for (dst, part) in slot.iter_mut().zip(parts) {
                    *dst = match part {
                        SlotComponent::Number(v) => *v,
                        SlotComponent::Param(id) => scalar(id),
                    };
                }
            }
        }
    }
    out
}

/// Failure detail when a `ShaderTarget::Artwork` effect cannot render
/// (disabled by GPU policy / compilation failure, or missing program).
/// Returns `None` when the artwork shader is healthy (playing or frozen).
pub fn artwork_error(ui: Stage, source: Source, skin: &PreparedSkin) -> Option<String> {
    let _ = ui.chrome.shader_epoch.get();
    let id = super::dialogue::artwork_shader(ui, skin, source)?;
    let Some(program) = skin.shader_programs.get(&id) else {
        return Some(format!("missing shader program `{id}`"));
    };
    policy::disable_reason(program.hash())
        .or_else(|| policy::disabled(program.hash()).then(|| "shader disabled".into()))
}

/// The artwork draws its own continue indicator right now: it declares
/// `owns_continue`, compiled, and is playing rather than frozen or off.
pub fn owns_continue(ui: Stage, source: Source, skin: &PreparedSkin) -> bool {
    let playing = !ui.chrome.reduced_motion.get()
        && ui
            .chrome
            .settings
            .with(|s| s.skin.advanced_effects && s.skin.motion)
        && (source != Source::Preview || ui.chrome.shader_preview.get());
    playing
        && super::dialogue::artwork_shader(ui, skin, source).is_some_and(|id| {
            skin.shaders.get(&id).is_some_and(|s| s.owns_continue) && runnable(skin, &id)
        })
}

fn warming(ui: Stage, source: Source) -> bool {
    if WARMING_COUNT.load(Ordering::Acquire) == 0 {
        return false;
    }
    // View reconciliation may create/drop materials while holding reactive
    // state. Never read a signal under the global material registry lock.
    MATERIALS.snapshot().into_iter().any(|m| {
        m.source == source
            && m.spec.static_fallback
            && m.is_warming()
            && if source == Source::Preview {
                m.ui.display.now == ui.display.now && ui.chrome.live_preview.get()
            } else {
                m.ui.display.display == ui.display.display && !m.lineless()
            }
    })
}

pub(super) fn playing(m: &Material) -> bool {
    m.spec.animated
        && !throttled(m.program.hash())
        && enabled(m.ui)
        && (m.source != Source::Preview || m.ui.chrome.shader_preview.get_untracked())
}

impl PartialEq for Material {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl CustomGpuHandle for Material {
    const RENDERER: &'static str = RENDERER;
    fn id(&self) -> u64 {
        self.id
    }
}

use super::effects::linear;
fn color(c: nanatype_model::Rgba8) -> [f32; 4] {
    [linear(c.r), linear(c.g), linear(c.b), c.a as f32 / 255.]
}

#[allow(clippy::too_many_arguments)]
fn build_shader_view(
    ui: Stage,
    source: Source,
    component: bool,
    skin: &PreparedSkin,
    id: &str,
    surface: Surface,
    target: ShaderTarget,
    palette: [[f32; 4]; 4],
    dynamic_textures: [Option<Arc<nanatype_wgsl::ShaderTexture>>; 2],
    active_override: &[ShaderActive],
    progress: f32,
) -> Option<AnyView> {
    let (program, spec, slots) = prepare_shader_view(skin, id, active_override)?;
    build_prepared_shader_view(
        ui,
        source,
        component,
        program,
        spec,
        slots,
        surface,
        target,
        palette,
        dynamic_textures,
        progress,
    )
}

fn prepare_shader_view(
    skin: &PreparedSkin,
    id: &str,
    active_override: &[ShaderActive],
) -> Option<(Arc<ShaderProgram>, ShaderSpec, Box<[f32; SLOT_FLOATS]>)> {
    let program = skin.shader_programs.get(id)?.clone();
    let mut spec = skin.shaders.get(id)?.clone();
    if !active_override.is_empty() {
        spec.active = active_override.to_vec();
    }
    if spec.intensity == 0. {
        return None;
    }
    let slots = pack_slots(&spec.bindings, &skin.param_values);
    Some((program, spec, slots))
}

#[allow(clippy::too_many_arguments)]
fn build_prepared_shader_view(
    ui: Stage,
    source: Source,
    component: bool,
    program: Arc<ShaderProgram>,
    spec: ShaderSpec,
    slots: Box<[f32; SLOT_FLOATS]>,
    mut surface: Surface,
    target: ShaderTarget,
    palette: [[f32; 4]; 4],
    dynamic_textures: [Option<Arc<nanatype_wgsl::ShaderTexture>>; 2],
    progress: f32,
) -> Option<AnyView> {
    if target == ShaderTarget::Border {
        // Outline-only coverage uses the exact same path as the static frame.
        surface.fill = Some([0.; 4]);
        surface.gradient = None;
    }
    if target == ShaderTarget::Artwork {
        // A baked static frame is the fallback, never the coverage source for
        // its live counterpart. The shader owns alpha inside this canvas.
        surface = Surface {
            fill: Some([1.; 4]),
            ..Default::default()
        };
    }
    let mat_id = MATERIALS.next_id();
    let logical_size = Arc::new(Mutex::new([0.0; 2]));
    let material = Arc::new(Material {
        // A component's first draw says whether it waits for a compile: one that
        // is never drawn must not keep an idle display awake.
        warming: Material::new_warming(spec.static_fallback && !component),
        settled: Settled::default(),
        logical_size: logical_size.clone(),
        id: mat_id,
        ui,
        source,
        component,
        surface,
        full_coverage: target == ShaderTarget::Artwork,
        program,
        spec,
        palette,
        slots,
        progress,
        dynamic_textures,
    });
    MATERIALS.insert(mat_id, &material);
    Some(
        widget(custom_gpu_view(material, 0.))
            .on(move |e: &nana_ui::runtime::SizeChanged| {
                *logical_size.lock().unwrap_or_else(|e| e.into_inner()) = [e.width, e.height];
            })
            .into_any(),
    )
}

pub fn view(
    ui: Stage,
    source: Source,
    skin: &PreparedSkin,
    id: &str,
    surface: Surface,
    target: ShaderTarget,
) -> Option<AnyView> {
    view_with_admission(ui, source, false, skin, id, surface, target, None)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn view_with_admission(
    ui: Stage,
    source: Source,
    component: bool,
    skin: &PreparedSkin,
    id: &str,
    surface: Surface,
    target: ShaderTarget,
    admission: Option<&RuntimeShaderAdmission>,
) -> Option<AnyView> {
    let active = admission.cloned().or_else(active_scene_admission);
    let palette = [
        color(skin.dialogue.box_.color),
        color(skin.palette().accent),
        color(skin.dialogue.box_.border_color),
        color(skin.dialogue.text.color),
    ];
    match active {
        Some(RuntimeShaderAdmission::Dynamic(decision)) => {
            let (program, spec, slots) = prepare_shader_view(skin, id, &[])?;
            if !skin
                .shader_plan
                .as_ref()
                .is_some_and(|plan| plan.admits_program(program.id()))
            {
                return None;
            }
            let program_id = program.id();
            Some(
                dynamic(decision, move |decision| {
                    if !decision.admits_program_id(program_id) {
                        return None;
                    }
                    build_prepared_shader_view(
                        ui,
                        source,
                        component,
                        program.clone(),
                        spec.clone(),
                        slots.clone(),
                        surface.clone(),
                        target,
                        palette,
                        [None, None],
                        0.,
                    )
                })
                .into_any(),
            )
        }
        Some(active) => {
            if !active.admits(skin, id) {
                return None;
            }
            build_shader_view(
                ui,
                source,
                component,
                skin,
                id,
                surface,
                target,
                palette,
                [None, None],
                &[],
                0.,
            )
        }
        None => {
            let program = skin.shader_programs.get(id)?;
            if !skin
                .shader_plan
                .as_ref()
                .is_none_or(|plan| plan.admits_program(program.id()))
            {
                return None;
            }
            build_shader_view(
                ui,
                source,
                component,
                skin,
                id,
                surface,
                target,
                palette,
                [None, None],
                &[],
                0.,
            )
        }
    }
}

/// Build the part-local shader layers collected on a rendered [`Surface`].
/// The list is already cascade-resolved by `nanatype-style`; this only
/// projects each typed effect into the renderer's custom view.
pub fn surface_layers(
    ui: Stage,
    source: Source,
    skin: &PreparedSkin,
    surface: &Surface,
) -> Vec<AnyView> {
    layers(ui, source, false, skin, surface, None)
}

/// The shader layers of a part of the message log, which stays up between
/// lines like a template's component.
pub(crate) fn log_surface_layers(
    ui: Stage,
    source: Source,
    skin: &PreparedSkin,
    surface: &Surface,
    admission: Option<&RuntimeShaderAdmission>,
) -> Vec<AnyView> {
    layers(ui, source, true, skin, surface, admission)
}

fn layers(
    ui: Stage,
    source: Source,
    component: bool,
    skin: &PreparedSkin,
    surface: &Surface,
    admission: Option<&RuntimeShaderAdmission>,
) -> Vec<AnyView> {
    surface
        .shader_effects
        .iter()
        .filter_map(|effect| {
            view_with_admission(
                ui,
                source,
                component,
                skin,
                &effect.shader,
                surface.clone(),
                effect.target,
                admission,
            )
        })
        .collect()
}

/// Build a scene-level shader view with optional dynamic runtime textures (e.g. album art)
/// and optional template-level `active` schedule override.
#[allow(clippy::too_many_arguments)]
pub fn scene_shader_view(
    ui: Stage,
    source: Source,
    skin: &PreparedSkin,
    id: &str,
    surface: Surface,
    target: ShaderTarget,
    dynamic_textures: [Option<Arc<nanatype_wgsl::ShaderTexture>>; 2],
    active_override: &[ShaderActive],
) -> Option<AnyView> {
    scene_shader_view_with_admission(
        ui,
        source,
        skin,
        id,
        surface,
        target,
        dynamic_textures,
        active_override,
        None,
        0.,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn scene_shader_view_with_admission(
    ui: Stage,
    source: Source,
    skin: &PreparedSkin,
    id: &str,
    surface: Surface,
    target: ShaderTarget,
    dynamic_textures: [Option<Arc<nanatype_wgsl::ShaderTexture>>; 2],
    active_override: &[ShaderActive],
    admission: Option<&RuntimeShaderAdmission>,
    progress: f32,
) -> Option<AnyView> {
    let active = admission.cloned().or_else(active_scene_admission);
    let ds = skin.effective_design_system();
    let palette = [
        color(ds.palette.surface),
        color(ds.palette.accent),
        color(ds.palette.border),
        color(ds.palette.text),
    ];
    match active {
        Some(RuntimeShaderAdmission::Dynamic(decision)) => {
            let (program, spec, slots) = prepare_shader_view(skin, id, active_override)?;
            if !skin
                .shader_plan
                .as_ref()
                .is_some_and(|plan| plan.admits_program(program.id()))
            {
                return None;
            }
            let program_id = program.id();
            Some(
                dynamic(decision, move |decision| {
                    if !decision.admits_program_id(program_id) {
                        return None;
                    }
                    build_prepared_shader_view(
                        ui,
                        source,
                        true,
                        program.clone(),
                        spec.clone(),
                        slots.clone(),
                        surface.clone(),
                        target,
                        palette,
                        dynamic_textures.clone(),
                        progress,
                    )
                })
                .into_any(),
            )
        }
        Some(active) => {
            if !active.admits(skin, id) {
                return None;
            }
            build_shader_view(
                ui,
                source,
                true,
                skin,
                id,
                surface,
                target,
                palette,
                dynamic_textures,
                active_override,
                progress,
            )
        }
        None => {
            let program = skin.shader_programs.get(id)?;
            if !skin
                .shader_plan
                .as_ref()
                .is_none_or(|plan| plan.admits_program(program.id()))
            {
                return None;
            }
            build_shader_view(
                ui,
                source,
                true,
                skin,
                id,
                surface,
                target,
                palette,
                dynamic_textures,
                active_override,
                progress,
            )
        }
    }
}

#[derive(Debug, serde::Serialize)]
pub struct CacheStats {
    pub programs: usize,
    pub masks: usize,
    pub bytes: usize,
    pub pending: usize,
    pub uniforms: usize,
    pub scales: usize,
    pub compilations: u64,
    /// Compiles deferred because both compiler slots were busy.
    pub refused: u64,
    pub uniform_allocations: u64,
    /// Rest frames held for programs drawn frozen.
    pub frozen: usize,
}

#[derive(Default)]
struct EventState {
    initialized: bool,
    line: Option<nanatype_model::LineId>,
    speaker: String,
    last_doc: Option<Arc<nanatype_model::Document>>,
    visible_from: u32,
    hidden_from: u32,
    line_at: u64,
    speaker_at: u64,
    idle_at: Option<u64>,
    prev_idle_age: f32,
    activity_at: u64,
}

struct EventEntry {
    source: u8,
    signal: Signal<Arc<DisplayView>>,
    state: EventState,
}

const MAX_EVENTS: usize = 32;
static EVENTS: LazyLock<Mutex<Vec<EventEntry>>> = LazyLock::new(Default::default);

/// Line age, speaker age, reveal progress and the continue flag.
pub(super) fn event_values(ui: Stage, source: Source, now: u64) -> [f32; 4] {
    event_values_with_idle(ui, source, now).0
}

/// Line/speaker events alongside `(idle_age, prev_idle_age, activity_age, 0)`.
/// Keyed by `(source, display_signal)` so multiple `Source::Preview`
/// stages do not collide, while outputs of the same track share ages.
pub(super) fn event_values_with_idle(ui: Stage, source: Source, now: u64) -> ([f32; 4], [f32; 4]) {
    let signal = if source == Source::Preview {
        ui.preview.display
    } else {
        ui.display.display
    };
    let v = signal.get_untracked();
    let source_tag = source as u8;
    let mut states = EVENTS.lock().unwrap_or_else(|e| e.into_inner());
    let pos = states
        .iter()
        .position(|e| e.source == source_tag && e.signal == signal);
    let mut entry = if let Some(pos) = pos {
        states.remove(pos)
    } else {
        if states.len() >= MAX_EVENTS {
            states.remove(0);
        }
        EventEntry {
            source: source_tag,
            signal,
            state: EventState::default(),
        }
    };
    let reveal = {
        let total = v
            .reveal
            .hidden_from
            .saturating_sub(v.reveal.visible_from)
            .max(1);
        let mut shown = v.reveal.shown;
        if let Some(seg) = &v.reveal.segment {
            shown = shown.max(
                seg.start
                    + seg
                        .reveal_ms
                        .partition_point(|offset| seg.origin_ms + u64::from(*offset) <= now)
                        as u32,
            );
        }
        (shown.saturating_sub(v.reveal.visible_from) as f32 / total as f32).clamp(0., 1.)
    };
    let s = &mut entry.state;
    let text_changed = s.line != v.line
        || s.last_doc.as_ref().is_none_or(|d| !Arc::ptr_eq(d, &v.doc))
        || s.visible_from != v.reveal.visible_from
        || s.hidden_from != v.reveal.hidden_from;
    if !s.initialized {
        s.initialized = true;
        s.line = v.line;
        s.speaker = v.speaker.name.clone();
        s.last_doc = Some(v.doc.clone());
        s.visible_from = v.reveal.visible_from;
        s.hidden_from = v.reveal.hidden_from;
        s.line_at = now;
        s.speaker_at = now;
        s.prev_idle_age = 0.;
        s.activity_at = now.saturating_sub(10_000);
        s.idle_at = (reveal >= 1.).then_some(now);
    } else {
        if s.line != v.line {
            s.line = v.line;
            s.line_at = now;
        }
        if s.speaker != v.speaker.name {
            s.speaker = v.speaker.name.clone();
            s.speaker_at = now;
        }
        if text_changed || reveal < 1. {
            if let Some(idle_start) = s.idle_at {
                let cur_idle = now.saturating_sub(idle_start) as f32 / 1000.;
                let elapsed_act = now.saturating_sub(s.activity_at) as f32 / 1000.;
                // Preserve the active melt envelope across rapid back-to-back lines.
                if cur_idle > 0. && (elapsed_act >= 2. || cur_idle >= s.prev_idle_age) {
                    s.prev_idle_age = cur_idle;
                    s.activity_at = now;
                }
            }
            s.idle_at = (text_changed && reveal >= 1.).then_some(now);
            s.last_doc = Some(v.doc.clone());
            s.visible_from = v.reveal.visible_from;
            s.hidden_from = v.reveal.hidden_from;
        } else if s.idle_at.is_none() {
            s.idle_at = Some(now);
        }
    }
    let idle_age = s
        .idle_at
        .map_or(0., |t| now.saturating_sub(t) as f32 / 1000.);
    let activity_age = if s.prev_idle_age > 0. {
        now.saturating_sub(s.activity_at) as f32 / 1000.
    } else {
        10.
    };
    let events = [
        now.saturating_sub(s.line_at) as f32 / 1000.,
        now.saturating_sub(s.speaker_at) as f32 / 1000.,
        reveal,
        if v.continue_indicator { 1. } else { 0. },
    ];
    let idle = [idle_age, s.prev_idle_age, activity_age, 0.];
    states.push(entry);
    (events, idle)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ui() -> Stage {
        let skin = nanatype_skin::SkinRegistry::new(None, "0.1.0")
            .load("nanatype.tidal")
            .unwrap()
            .skin;
        Stage::new(
            Arc::new(nanatype_settings::Settings::default()),
            skin,
            crate::i18n::Locale::ZhCn,
        )
    }

    #[test]
    fn events_are_shared_by_outputs_and_isolated_across_preview_stages() {
        let ui_a = ui();
        let ui_b = ui();
        ui_a.preview.display.update(|v| {
            let v = Arc::make_mut(v);
            v.empty = false;
            v.line = Some(nanatype_model::LineId(10));
            v.speaker.name = "Alpha".into();
        });
        ui_b.preview.display.update(|v| {
            let v = Arc::make_mut(v);
            v.empty = false;
            v.line = Some(nanatype_model::LineId(20));
            v.speaker.name = "Beta".into();
        });
        assert_eq!(&event_values(ui_a, Source::Preview, 1000)[..2], &[0., 0.]);
        assert_eq!(&event_values(ui_b, Source::Preview, 1500)[..2], &[0., 0.]);
        // Querying ui_a at 2000 must still see 1s elapsed, never overwritten by ui_b.
        assert_eq!(&event_values(ui_a, Source::Preview, 2000)[..2], &[1., 1.]);
    }

    #[test]
    fn events_are_shared_by_outputs_and_not_retriggered_by_repaints() {
        let ui = ui();
        ui.display.display.update(|v| {
            let v = Arc::make_mut(v);
            v.empty = false;
            v.line = Some(nanatype_model::LineId(100));
            v.speaker.name = "A".into();
        });
        assert_eq!(&event_values(ui, Source::Display, 1000)[..2], &[0., 0.]);
        assert_eq!(&event_values(ui, Source::Display, 1500)[..2], &[0.5, 0.5]);
        assert_eq!(
            event_values(ui, Source::Display, 1500),
            event_values(ui, Source::Display, 1500)
        );
        ui.display.display.update(|v| {
            let v = Arc::make_mut(v);
            v.line = Some(nanatype_model::LineId(101));
            v.continue_indicator = true;
        });
        assert_eq!(event_values(ui, Source::Display, 2000), [0., 1., 0., 1.]);
        assert_eq!(&event_values(ui, Source::Display, 2500)[..2], &[0.5, 1.5]);
    }

    #[test]
    fn preview_events_follow_the_sample_segment_like_a_live_line() {
        let ui = ui();
        ui.preview.display.update(|v| {
            let v = Arc::make_mut(v);
            v.empty = false;
            v.line = Some(nanatype_model::LineId(7));
            v.speaker.name = "奈奈".into();
            v.reveal.hidden_from = 2;
            v.reveal.segment = Some(nanatype_core::SegmentReveal {
                origin_ms: 1_000,
                start: 0,
                reveal_ms: Arc::from([0u32, 500]),
            });
        });
        let first = event_values(ui, Source::Preview, 1_000);
        assert_eq!(first[0], 0.);
        assert_eq!(first[2], 0.5);
        let later = event_values(ui, Source::Preview, 1_500);
        assert_eq!(later[0], 0.5);
        assert_eq!(later[2], 1.);
        ui.preview.display.update(|v| {
            Arc::make_mut(v).line = Some(nanatype_model::LineId(8));
        });
        assert_eq!(event_values(ui, Source::Preview, 1_800)[0], 0.);
    }

    #[test]
    fn idle_tracking_starts_after_reveal_and_captures_melt_on_new_text() {
        let ui = ui();
        ui.display.display.update(|v| {
            let v = Arc::make_mut(v);
            v.empty = false;
            v.line = Some(nanatype_model::LineId(1));
            v.reveal.hidden_from = 2;
            v.reveal.shown = 1;
        });
        // While still revealing, idle_age stays 0.
        assert_eq!(event_values_with_idle(ui, Source::Display, 1_000).1[0], 0.);
        ui.display.display.update(|v| {
            Arc::make_mut(v).reveal.shown = 2;
        });
        // Reveal finishes at t = 2_000: stillness starts at 0 and counts up.
        assert_eq!(event_values_with_idle(ui, Source::Display, 2_000).1[0], 0.);
        let (_, idle_15) = event_values_with_idle(ui, Source::Display, 17_000);
        assert_eq!(idle_15[0], 15.);
        // New line arrives: prev_idle_age = 15.0, idle_age = 0.0, activity_age = 0.0.
        ui.display.display.update(|v| {
            let v = Arc::make_mut(v);
            v.line = Some(nanatype_model::LineId(2));
            v.reveal.shown = 2;
        });
        let (_, melt_0) = event_values_with_idle(ui, Source::Display, 17_000);
        assert_eq!(melt_0, [0., 15., 0., 0.]);
        let (_, melt_3) = event_values_with_idle(ui, Source::Display, 17_300);
        assert_eq!(melt_3[1], 15.);
        assert!((melt_3[2] - 0.3).abs() < 1e-4);
        // Rapid consecutive line at activity_age == 0.3s does not clobber prev_idle_age.
        ui.display.display.update(|v| {
            let v = Arc::make_mut(v);
            v.line = Some(nanatype_model::LineId(3));
            v.reveal.shown = 2;
        });
        let (_, melt_rapid) = event_values_with_idle(ui, Source::Display, 17_300);
        assert_eq!(melt_rapid[1], 15.);
        assert!((melt_rapid[2] - 0.3).abs() < 1e-4);
        // Document replacement on the same LineId also breaks stillness.
        let (_, settled) = event_values_with_idle(ui, Source::Display, 27_300);
        assert!((settled[0] - 10.).abs() < 1e-4);
        ui.display.display.update(|v| {
            let v = Arc::make_mut(v);
            v.doc = Arc::new(nanatype_model::Document::plain("updated"));
        });
        let (_, doc_melt) = event_values_with_idle(ui, Source::Display, 27_300);
        assert_eq!(doc_melt[0], 0.);
        assert!((doc_melt[1] - 10.).abs() < 1e-4);
        assert_eq!(doc_melt[2], 0.);
    }

    #[test]
    fn slots_pack_params_as_vec4s_in_the_palette_colour_space() {
        use nanatype_template::Resolved;
        use nanatype_wgsl::{SlotBinding, SlotComponent};
        let values: std::collections::BTreeMap<String, Resolved> = [
            ("size".to_owned(), Resolved::Number(36.)),
            ("on".to_owned(), Resolved::Bool(true)),
            (
                "kind".to_owned(),
                Resolved::Enum {
                    id: "dog".into(),
                    index: 2,
                },
            ),
            (
                "fur".to_owned(),
                Resolved::Color(nanatype_model::Rgba8::rgba(255, 128, 0, 64)),
            ),
        ]
        .into();
        let slots = pack_slots(
            &[
                SlotBinding::Tuple(vec![
                    SlotComponent::Param("size".into()),
                    SlotComponent::Number(4.),
                    SlotComponent::Param("on".into()),
                    SlotComponent::Param("kind".into()),
                ]),
                SlotBinding::Param("fur".into()),
                SlotBinding::Number(7.),
                SlotBinding::Param("missing".into()),
            ],
            &values,
        );
        assert_eq!(&slots[..4], &[36., 4., 1., 2.]);
        assert_eq!(
            &slots[4..8],
            &color(nanatype_model::Rgba8::rgba(255, 128, 0, 64))
        );
        assert_eq!(&slots[8..12], &[7., 0., 0., 0.]);
        assert!(slots[12..].iter().all(|v| *v == 0.));
    }

    #[test]
    fn an_artwork_owns_the_continue_mark_only_while_it_plays() {
        let ui = ui();
        let mut skin = (*ui.display.skin.get_untracked()).clone();
        let artwork = super::super::dialogue::artwork_shader(ui, &skin, Source::Display)
            .expect("tidal has an artwork");
        assert!(!owns_continue(ui, Source::Display, &skin));
        skin.shaders.get_mut(&artwork).unwrap().owns_continue = true;
        // A plate that never moves leaves the mark to the host.
        assert!(!owns_continue(ui, Source::Display, &skin));
        skin.shaders.get_mut(&artwork).unwrap().animated = true;
        assert!(owns_continue(ui, Source::Display, &skin));
        // A preview owns it only while it plays effects.
        assert!(!owns_continue(ui, Source::Preview, &skin));
        ui.chrome.reduced_motion.set(true);
        assert!(!owns_continue(ui, Source::Display, &skin));
        ui.chrome.reduced_motion.set(false);
        ui.chrome
            .settings
            .update(|s| Arc::make_mut(s).skin.advanced_effects = false);
        assert!(!owns_continue(ui, Source::Display, &skin));
    }

    #[test]
    fn a_missed_draw_outdates_every_kept_picture() {
        let settled = Settled::default();
        assert_eq!(settled.version(), None);
        settled.set(true);
        let first = settled.version();
        assert!(first.is_some());
        settled.set(true);
        assert_eq!(settled.version(), first);
        // A second output has no pipeline yet; the first one then draws again.
        settled.set(false);
        assert_eq!(settled.version(), None);
        settled.set(true);
        assert!(settled.version().is_some());
        assert_ne!(settled.version(), first);
    }

    #[test]
    fn declared_programs_wake_only_while_they_move() {
        let ui = ui();
        let mut skin = (*ui.display.skin.get_untracked()).clone();
        for s in skin.shaders.values_mut() {
            s.active = vec![ShaderActive::Line(0.6)];
        }
        ui.display.skin.set(Arc::new(skin.clone()));
        ui.display.display.update(|v| {
            let v = Arc::make_mut(v);
            v.empty = false;
            v.line = Some(nanatype_model::LineId(7));
        });
        let at = |ms| crate::clock::capture_at(ms, || wake(ui));
        assert_eq!(at(10_000), Wake::Continuous);
        assert_eq!(at(10_500), Wake::Continuous);
        assert_eq!(at(10_700), Wake::Idle);
        ui.display
            .display
            .update(|v| Arc::make_mut(v).line = Some(nanatype_model::LineId(8)));
        assert_eq!(at(11_000), Wake::Continuous);
        for s in skin.shaders.values_mut() {
            s.active.clear();
            s.cadence = 2.;
        }
        ui.display.skin.set(Arc::new(skin));
        assert_eq!(at(11_100), Wake::At(11_500));
        assert_eq!(at(11_500), Wake::At(12_000));
        assert_eq!(Wake::At(3).or(Wake::At(2)), Wake::At(2));
        assert_eq!(Wake::Idle.or(Wake::At(2)), Wake::At(2));
        assert_eq!(Wake::At(2).or(Wake::Continuous), Wake::Continuous);
    }

    #[test]
    fn stepped_clocks_hold_until_the_wake() {
        let spec = ShaderSpec {
            cadence: 0.75,
            ..Default::default()
        };
        assert_eq!(stepped(&spec, 1333), 0);
        assert_eq!(stepped(&spec, 1334), 1334);
        let cell = |ms: u64| ((ms as f64 / 16_000. * 4.).fract() * 3.).floor() as u32;
        for k in 0..24u64 {
            let start = (k as f64 * 4_000. / 3.).ceil() as u64;
            assert_eq!(cell(stepped(&spec, start)), (k % 3) as u32, "step {k}");
        }
        for now in [0, 1, 1333, 1334, 2666, 2667, 40_000] {
            let Wake::At(next) = next_frame(&spec, now) else {
                panic!("stepped programs wake at a time");
            };
            assert_eq!(stepped(&spec, next - 1), stepped(&spec, now), "{now}");
            assert!(stepped(&spec, next) > stepped(&spec, now), "{now}");
        }
        assert_eq!(next_frame(&ShaderSpec::default(), 5), Wake::Continuous);
    }

    #[test]
    fn only_enabled_nonempty_display_tracks_request_frames() {
        let ui = ui();
        assert!(!animating(ui));
        ui.display
            .display
            .update(|v| Arc::make_mut(v).empty = false);
        assert!(animating(ui));
        ui.chrome.reduced_motion.set(true);
        assert!(!animating(ui));
        ui.chrome.reduced_motion.set(false);
        ui.chrome
            .settings
            .update(|s| Arc::make_mut(s).skin.advanced_effects = false);
        assert!(!animating(ui));
        assert!(!preview_animating(ui));
    }

    #[test]
    fn skin_motion_off_freezes_programs_and_the_continue_mark() {
        let ui = ui();
        ui.display
            .display
            .update(|v| Arc::make_mut(v).empty = false);
        let mut skin = (*ui.display.skin.get_untracked()).clone();
        for s in skin.shaders.values_mut() {
            s.owns_continue = true;
            s.animated = true;
        }
        assert!(animating(ui) && owns_continue(ui, Source::Display, &skin));
        ui.chrome
            .settings
            .update(|s| Arc::make_mut(s).skin.motion = false);
        assert!(!motion(ui) && !enabled(ui) && !animating(ui));
        assert!(!owns_continue(ui, Source::Display, &skin));
        assert!(!super::super::effects::sweep::animating(ui));
        assert!(super::super::materials::enabled(ui));
    }

    #[test]
    fn printed_classics_have_no_animation_frame_schedule() {
        let ui = ui();
        let registry = nanatype_skin::SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
        ui.display
            .display
            .update(|v| Arc::make_mut(v).empty = false);
        for name in [
            "halo",
            "parchment",
            "adv",
            "vanilla",
            "comic",
            "ink",
            "echo_vanilla",
            "echo_glass",
            "echo_bubble",
            "subtitle",
            "echo_void",
        ] {
            let skin = registry.load(&format!("nanatype.{name}")).unwrap().skin;
            assert!(skin.shaders.values().all(|s| !s.animated));
            ui.display.skin.set(skin);
            for size in [[952., 252.], [300., 1200.], [300., 240.], [160., 96.]] {
                ui.display.size.set(size);
                assert!(!animating(ui), "{name} {size:?}");
            }
        }
    }

    #[test]
    fn event_and_stepped_classics_never_loop_at_the_frame_rate() {
        let ui = ui();
        let registry = nanatype_skin::SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
        ui.display.display.update(|v| {
            let v = Arc::make_mut(v);
            v.empty = false;
            v.line = Some(nanatype_model::LineId(1));
        });
        let at = |ms| crate::clock::capture_at(ms, || wake(ui));
        let sizes = [[952., 252.], [300., 1200.], [300., 240.], [160., 96.]];
        ui.display
            .skin
            .set(registry.load("nanatype.night").unwrap().skin);
        ui.display.size.set(sizes[0]);
        assert_eq!(at(60_000), Wake::Continuous);
        for size in sizes {
            ui.display.size.set(size);
            assert_eq!(at(61_000), Wake::Idle, "night {size:?}");
        }
        for (name, waiting, steps) in [
            ("rpg", false, false),
            ("rpg", true, true),
            ("terminal", false, true),
            ("pixel", false, true),
        ] {
            ui.display
                .skin
                .set(registry.load(&format!("nanatype.{name}")).unwrap().skin);
            ui.display
                .display
                .update(|v| Arc::make_mut(v).continue_indicator = waiting);
            for size in sizes {
                ui.display.size.set(size);
                let wake = at(62_000);
                assert_ne!(wake, Wake::Continuous, "{name} {size:?}");
                if size == sizes[0] {
                    assert_eq!(matches!(wake, Wake::At(_)), steps, "{name}");
                }
            }
        }
    }

    #[test]
    fn frozen_authored_artwork_does_not_request_an_animation_loop() {
        let ui = ui();
        let registry = nanatype_skin::SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
        ui.display
            .display
            .update(|v| Arc::make_mut(v).empty = false);
        for name in [
            "gothic",
            "celestial",
            "forest",
            "tidal",
            "lantern",
            "citrus",
            "crayon",
        ] {
            ui.display
                .skin
                .set(registry.load(&format!("nanatype.{name}")).unwrap().skin);
            for size in [[952., 252.], [300., 1200.], [300., 240.], [160., 96.]] {
                ui.display.size.set(size);
                ui.chrome.reduced_motion.set(true);
                assert!(!animating(ui), "{name} {size:?}: reduced motion");
                ui.chrome.reduced_motion.set(false);
                ui.chrome
                    .settings
                    .update(|s| Arc::make_mut(s).skin.advanced_effects = false);
                assert!(!animating(ui), "{name} {size:?}: effects disabled");
                ui.chrome
                    .settings
                    .update(|s| Arc::make_mut(s).skin.advanced_effects = true);
                let still = matches!(name, "gothic" | "forest" | "crayon");
                assert_eq!(animating(ui), !still, "{name} {size:?}");
            }
        }
    }

    #[test]
    fn skinkit_card_and_custom_overlay_wake_when_display_empty_without_thrashing_display_and_lyrics()
     {
        use nanatype_settings::SceneOverlayConfig;
        use nanatype_template::TemplateSpec;

        let ui = ui();
        let registry = nanatype_skin::SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
        let mut skin = (*registry.load("nanatype.machine_learning").unwrap().skin).clone();
        // The frame's own shader, made to move for this test.
        let shader_id = "grid".to_owned();
        skin.shaders.get_mut(&shader_id).unwrap().animated = true;
        skin.shaders.get_mut(&shader_id).unwrap().active.clear();
        skin.shaders.get_mut(&shader_id).unwrap().cadence = 0.0;
        use nanatype_template::KitComponent;

        let custom_tmpl_id = "test.animated_card".to_owned();
        let custom_tmpl = TemplateSpec {
            id: custom_tmpl_id.clone(),
            root: TemplateNode {
                id: Some("card".into()),
                when: None,
                layout: Default::default(),
                kind: nanatype_template::TemplateNodeKind::KitComponent {
                    component: KitComponent::NanaFrame,
                    variant: None,
                    density: None,
                    props: Default::default(),
                    slots: Default::default(),
                    actions: Default::default(),
                },
            },
            used_components: vec![KitComponent::NanaFrame],
            ..TemplateSpec::default()
        };
        skin.templates.insert(custom_tmpl_id.clone(), custom_tmpl);
        let shared_skin = Arc::new(skin);
        ui.display.skin.set(shared_skin.clone());
        ui.lyrics.skin.set(shared_skin);

        // Baseline: Display uses default TEMPLATE_DIALOGUE while ui.display.display.empty == true -> Idle.
        assert_eq!(wake(ui), Wake::Idle);

        // Enable custom overlay rendering the SkinKit card while display.empty == true.
        ui.chrome.settings.update(|s| {
            let s = Arc::make_mut(s);
            let mut cfg = SceneOverlayConfig {
                id: "card_overlay".into(),
                label: "Card".into(),
                overlay: nanatype_settings::OverlaySettings {
                    window: Default::default(),
                    template: Some(custom_tmpl_id.clone()),
                },
            };
            cfg.overlay.visible = true;
            s.overlays.custom.push(cfg);
        });
        assert_eq!(
            wake(ui),
            Wake::Continuous,
            "animated SkinKit card in visible custom overlay must schedule frames even when display is empty"
        );

        // Clear cache and verify alternating Display and Lyrics queries hit separate cache slots.
        DISPLAY_SHADERS.with_borrow_mut(|c| c.clear());
        let before = SHADER_CACHE_MISSES.load(Ordering::Relaxed);
        let _ = wake(ui);
        let _ = wake(ui.lyrics_display());
        let after_warm = SHADER_CACHE_MISSES.load(Ordering::Relaxed);
        // Display + custom overlay + Lyrics = 3 initial misses.
        let warm_misses = after_warm - before;
        assert!(
            warm_misses >= 2,
            "expected distinct Display and Lyrics cache entries"
        );

        for _ in 0..5 {
            let _ = wake(ui);
            let _ = wake(ui.lyrics_display());
        }
        let after_loop = SHADER_CACHE_MISSES.load(Ordering::Relaxed);
        assert_eq!(
            after_loop, after_warm,
            "alternating Display and Lyrics must not thrash DISPLAY_SHADERS"
        );

        // Switching Display itself onto the SkinKit card template also wakes while empty.
        ui.chrome.settings.update(|s| {
            let s = Arc::make_mut(s);
            s.overlays.custom.clear();
            s.overlays.display.template = Some(custom_tmpl_id.clone());
        });
        assert_eq!(wake(ui), Wake::Continuous);

        // Without any kit component styled, the built-in dialogue still wakes
        // its own programs while a line shows.
        let raw_skin = crate::ui::test_skin::skin(
            "[shaders.p]\nsource = 'p.wgsl'\n",
            r#"nana-dialogue[part="box"] { -nt-shader: effect("p") fill; }"#,
            &[(
                "p.wgsl",
                b"fn effect(i: EffectInput) -> vec4<f32> { return vec4(i.phase, 0., 0., 1.); }",
            )],
        );
        let raw_ui = Stage::new(
            Arc::new(nanatype_settings::Settings::default()),
            Arc::new(raw_skin),
            crate::i18n::Locale::ZhCn,
        );
        assert_eq!(wake(raw_ui), Wake::Idle);
        raw_ui
            .display
            .display
            .update(|v| Arc::make_mut(v).empty = false);
        assert_eq!(wake(raw_ui), Wake::Continuous);
    }
}
