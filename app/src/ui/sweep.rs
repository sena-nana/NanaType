//! A cached R8 coverage mask and one in-pass draw, under the dialogue's text.
//! The host owns the device, submission and output targets. Only 48 uniform
//! bytes change on an animated frame; the retained node and mask stay put.
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, Weak};

use nana_ui::runtime::CustomRenderNode;
use nana_ui::runtime::view::{AnyView, IntoView, widget};
use nana_ui::{
    DeviceGeneration, GpuTextureFormat, SceneGpuNode, SceneGpuPassContext, SceneGpuPrepareContext,
    SceneGpuRenderContext, SceneGpuRenderer, SceneGpuRendererRegistry, ScenePass,
    ScenePresentationProfile, wgpu,
};
use nanatype_skin::SweepSpec;

use super::effect_uniforms::f32_bytes;
use super::effects::{
    CustomGpuHandle, DeviceGenerations, LruMap, coverage, create_premultiplied_pipeline,
    custom_gpu_view, draw_quad, linear, linear_sampler, pass_context, sampler_bgl_entry,
    texture_bgl_entry, uniform_bgl_entry, upload_gpu_texture,
};
use super::surface::Surface;

pub use super::effects::renderers;

pub(super) fn effective(spec: &SweepSpec) -> bool {
    spec.enabled && spec.intensity > 0.0 && spec.color.a > 0
}

pub fn animating(ui: super::Stage) -> bool {
    super::shader_effects::motion(ui)
        && !ui.display.display.with_untracked(|d| d.empty)
        && ui
            .display
            .skin
            .with_untracked(|s| effective(&s.dialogue.sweep))
}

const RENDERER: &str = "nanatype.dialogue-sweep";
static MATERIALS: LazyLock<super::effects::Registry<Material>> = LazyLock::new(Default::default);

#[derive(Debug, PartialEq)]
struct Material {
    id: u64,
    surface: Surface,
    spec: SweepSpec,
    animated: bool,
}
impl Drop for Material {
    fn drop(&mut self) {
        MATERIALS.remove(self.id);
    }
}

impl CustomGpuHandle for Material {
    const RENDERER: &'static str = RENDERER;
    fn id(&self) -> u64 {
        self.id
    }
}

pub fn view(surface: Surface, spec: SweepSpec, animated: bool) -> AnyView {
    if !effective(&spec) {
        return widget(nana_ui::runtime::Stack::row(0.0)).into_any();
    }
    let id = MATERIALS.next_id();
    let material = Arc::new(Material {
        id,
        surface,
        spec,
        animated,
    });
    MATERIALS.insert(id, &material);
    widget(custom_gpu_view(material, 0.)).into_any()
}

pub(super) fn register(registry: &mut SceneGpuRendererRegistry) {
    registry.insert(RENDERER, SHARED.clone());
}

type PipelineKey = (DeviceGeneration, GpuTextureFormat, ScenePresentationProfile);
type MaskKey = (PipelineKey, u64, [u32; 2], u32);
#[derive(Debug)]
struct Pipeline {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
}
#[derive(Debug)]
struct Prepared {
    material: Weak<Material>,
    uniforms: super::effect_uniforms::Uniforms,
    layout: wgpu::BindGroupLayout,
    mask: wgpu::TextureView,
    sampler: wgpu::Sampler,
    pipeline: wgpu::RenderPipeline,
    mask_bytes: usize,
}
#[derive(Debug)]
struct State {
    generations: DeviceGenerations,
    pipelines: HashMap<PipelineKey, Pipeline>,
    masks: LruMap<MaskKey, Prepared>,
    scales: super::effect_uniforms::Scales,
}
impl Default for State {
    fn default() -> Self {
        Self {
            generations: DeviceGenerations::default(),
            pipelines: HashMap::new(),
            masks: LruMap::new(32),
            scales: super::effect_uniforms::Scales::default(),
        }
    }
}
#[derive(Debug, Default)]
struct SweepRenderer {
    state: Mutex<State>,
}
static SHARED: LazyLock<Arc<SweepRenderer>> = LazyLock::new(|| Arc::new(SweepRenderer::default()));

pub(super) fn collect_own_garbage() {
    let mut state = SHARED.state.lock().unwrap_or_else(|e| e.into_inner());
    state.masks.retain(|_, m| m.material.strong_count() > 0);
    state.scales.retain(|(_, id, _)| MATERIALS.contains(*id));
}

pub fn cache_counts() -> (usize, usize, usize) {
    let state = SHARED.state.lock().unwrap_or_else(|e| e.into_inner());
    (state.pipelines.len(), state.masks.len(), state.scales.len())
}

impl State {
    fn prepare_mask(
        &mut self,
        material: &Arc<Material>,
        context: &SceneGpuPassContext<'_>,
        scale: f32,
        mask: Vec<u8>,
    ) -> Option<&mut Prepared> {
        let pipeline_key = (
            context.gpu.generation(),
            context.target_format,
            context.presentation,
        );
        let extent = [context.bounds.width.max(1), context.bounds.height.max(1)];
        let key = (pipeline_key, material.id, extent, scale.to_bits());
        if self.masks.contains_key(&key) {
            return self.masks.get_mut(&key);
        }
        self.masks
            .retain(|_, value| value.material.strong_count() > 0);
        // Evict LRU entries instead of clearing the whole cache at once.
        let mask_bytes = mask.len();
        while self.masks.len() >= 32
            || self.masks.values().map(|m| m.mask_bytes).sum::<usize>() + mask_bytes
                > 64 * 1024 * 1024
        {
            if self.masks.evict_oldest().is_none() {
                break;
            }
        }
        let generation = context.gpu.generation();
        if let Some(retired) = self.generations.touch(generation) {
            self.pipelines.retain(|(g, _, _), _| *g != retired);
            self.masks.retain(|((g, _, _), _, _, _), _| *g != retired);
        }
        self.scales
            .retain(|(g, id, _)| self.generations.contains(*g) && MATERIALS.contains(*id));
        let device = context.gpu.wgpu().device();
        let pipeline = self.pipelines.entry(pipeline_key).or_insert_with(|| {
            let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("dialogue sweep"),
                entries: &[
                    uniform_bgl_entry(0, wgpu::ShaderStages::VERTEX_FRAGMENT, None),
                    texture_bgl_entry(1, true),
                    sampler_bgl_entry(2, true),
                ],
            });
            let wgsl = format!(
                "{}\n{}",
                super::effects::FULLSCREEN_QUAD_WGSL,
                include_str!("sweep.wgsl")
            );
            let pipeline = create_premultiplied_pipeline(
                device,
                "dialogue sweep",
                &layout,
                &wgsl,
                "vertex_main",
                "fragment_main",
                &[],
                context.target_format.wgpu(),
            );
            let sampler = linear_sampler(device, "dialogue sweep mask");
            Pipeline {
                pipeline,
                layout,
                sampler,
            }
        });
        if let Some(work) = context.gpu_work {
            work.record_upload(mask_bytes);
            work.record_realloc();
        }
        let mask = upload_gpu_texture(
            context.gpu,
            "dialogue sweep coverage",
            extent,
            GpuTextureFormat::R8_UNORM,
            &mask,
            extent[0],
        )?;
        let sampler = pipeline.sampler.clone();
        let layout = pipeline.layout.clone();
        let pipeline = pipeline.pipeline.clone();
        self.masks.insert(
            key,
            Prepared {
                material: Arc::downgrade(material),
                uniforms: Default::default(),
                layout,
                mask,
                sampler,
                pipeline,
                mask_bytes,
            },
        );
        self.masks.get_mut(&key)
    }
}

fn material(node: &SceneGpuNode) -> Option<Arc<Material>> {
    MATERIALS.get(node.custom.resource.parse().ok()?)
}

impl SceneGpuRenderer for SweepRenderer {
    fn preparation_version(&self, node: &CustomRenderNode) -> Option<u64> {
        Some(node.revision)
    }
    fn content_version(&self, _: &CustomRenderNode) -> Option<u64> {
        None // Time and dialogue events change pixels without rebuilding commands.
    }

    fn prepare(&self, node: &SceneGpuNode, context: SceneGpuPrepareContext<'_>) {
        let Some(material) = material(node) else {
            return;
        };
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        state.scales.record(
            context.gpu.generation(),
            material.id,
            context.dest_size,
            context.scale_factor,
        );
    }
    fn render(&self, node: &SceneGpuNode, mut context: SceneGpuRenderContext<'_>) {
        let pass_context = pass_context(&context);
        context.with_pass("dialogue sweep", |pass| {
            self.draw_in_pass(node, pass, pass_context);
        });
    }
    fn draw_in_pass(
        &self,
        node: &SceneGpuNode,
        pass: &mut ScenePass<'_, '_>,
        context: SceneGpuPassContext<'_>,
    ) -> bool {
        let Some(material) = material(node) else {
            return true;
        };
        if context.bounds.width == 0 || context.bounds.height == 0 {
            return true;
        }
        let extent = [context.bounds.width.max(1), context.bounds.height.max(1)];
        let max = context
            .gpu
            .wgpu()
            .device()
            .limits()
            .max_texture_dimension_2d;
        if extent[0] > max || extent[1] > max {
            return true;
        }
        let pipeline_key = (
            context.gpu.generation(),
            context.target_format,
            context.presentation,
        );
        let (scale, needs_coverage) = {
            let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            let scale = state
                .scales
                .get(context.gpu.generation(), material.id, context.dest_size);
            let key = (pipeline_key, material.id, extent, scale.to_bits());
            (scale, !state.masks.contains_key(&key))
        };
        // Compute coverage (including any image decode / 9-slice CPU loop) outside SHARED.state lock.
        let built_mask = needs_coverage.then(|| coverage(&material.surface, extent, scale));
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let key = (pipeline_key, material.id, extent, scale.to_bits());
        let prepared = if let Some(prepared) = state.masks.get_mut(&key) {
            prepared
        } else {
            let mask = built_mask.unwrap_or_else(|| coverage(&material.surface, extent, scale));
            let Some(prepared) = state.prepare_mask(&material, &context, scale, mask) else {
                return true;
            };
            prepared
        };
        let c = material.spec.color;
        let phase = if material.animated {
            (crate::clock::frame_ms() as f64 / 1000.0 / f64::from(material.spec.period_s)).fract()
                as f32
        } else {
            0.5
        };
        let values = [
            context.dest_size[0] as f32,
            context.dest_size[1] as f32,
            context.bounds.x as f32,
            context.bounds.y as f32,
            context.bounds.width as f32,
            context.bounds.height as f32,
            phase,
            node.opacity * material.spec.intensity,
            linear(c.r),
            linear(c.g),
            linear(c.b),
            f32::from(c.a) / 255.0,
        ];
        let upload: [u8; 48] = f32_bytes(&values);
        let binding = prepared.uniforms.binding(
            context.gpu,
            &prepared.layout,
            std::slice::from_ref(&prepared.mask),
            &prepared.sampler,
            super::effect_uniforms::output_key(&context, scale),
            upload.len(),
            None,
        );
        draw_quad(pass, &context, &prepared.pipeline, binding, &upload, None);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::super::effects::coverage;
    use super::*;

    #[test]
    fn motif_coverage_uses_stroke_ink_and_wins_over_contour_and_polygon() {
        let mut surface = Surface {
            motif: Some(nanatype_template::MotifPreset::Orbit),
            contour: Some(nanatype_template::ContourPreset::Cloud),
            polygon: Some(vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]]),
            border: Some(super::super::surface::Border {
                widths: [1.0; 4],
                color: [1.0, 1.0, 1.0, 0.5],
                ..Default::default()
            }),
            ..Default::default()
        };
        let masked = coverage(&surface, [100, 60], 1.0);
        assert!(masked.iter().any(|&a| a > 0));
        assert_eq!(masked[0], 0);
        surface.contour = None;
        surface.polygon = None;
        assert_eq!(masked, coverage(&surface, [100, 60], 1.0));
    }

    #[test]
    fn invisible_sweeps_do_not_animate() {
        let ui = super::super::Stage::new(
            Arc::new(nanatype_settings::Settings::default()),
            Arc::new(nanatype_skin::PreparedSkin::default()),
            crate::i18n::Locale::ZhCn,
        );
        ui.display
            .display
            .update(|d| Arc::make_mut(d).empty = false);
        let spec = SweepSpec {
            enabled: true,
            ..Default::default()
        };
        for spec in [
            SweepSpec {
                enabled: false,
                ..spec.clone()
            },
            SweepSpec {
                intensity: 0.0,
                ..spec.clone()
            },
            SweepSpec {
                color: nanatype_model::Rgba8::TRANSPARENT,
                ..spec.clone()
            },
        ] {
            ui.display
                .skin
                .update(|s| Arc::make_mut(s).dialogue.sweep = spec.clone());
            assert!(!animating(ui));
        }
        ui.display
            .skin
            .update(|s| Arc::make_mut(s).dialogue.sweep = spec);
        assert!(animating(ui));
        ui.chrome.reduced_motion.set(true);
        assert!(!animating(ui));
    }

    #[test]
    fn failed_nine_slice_masks_never_fall_back_to_contours_or_boxes() {
        use super::super::surface::nine_slice;
        let mut surface = Surface {
            fill: Some([1.0; 4]),
            contour: Some(nanatype_template::ContourPreset::Cloud),
            frame: Some(nine_slice(
                &nanatype_template::NineSlice {
                    image: "missing.png".into(),
                    slice: [4; 4],
                    scale: 1.0,
                    repeat: false,
                    layout_inset: true,
                    fill: true,
                },
                "file:///nonexistent-nanatype-render-test/frame.png".into(),
            )),
            ..Default::default()
        };
        for scale in [1.0, 1.5, 2.0] {
            let size = [(80.0 * scale) as u32, (40.0 * scale) as u32];
            assert!(coverage(&surface, size, scale).iter().all(|b| *b == 0));
        }
        surface.frame = None;
        assert!(coverage(&surface, [80, 40], 1.0).iter().any(|&a| a > 0));
    }
}
