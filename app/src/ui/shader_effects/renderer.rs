//! GPU renderer, R8 coverage upload, and pooled rest-frame baking.
use nana_ui::runtime::CustomPassNode;
use nana_ui::{
    DeviceGeneration, GpuContext, GpuTextureFormat, SceneGpuNode, SceneGpuPassContext,
    SceneGpuPrepareContext, SceneGpuRenderContext, SceneGpuRenderer, SceneGpuRendererRegistry,
    ScenePass, ScenePresentationProfile, wgpu,
};
use nanatype_wgsl::MAX_SHADER_CACHE_BYTES;
use std::collections::{HashMap, HashSet, hash_map::DefaultHasher};
use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock, Mutex, Weak};
use std::time::Instant;

use super::super::dialogue::Source;
use super::super::effect_uniforms::{Scales, Uniforms, allocations, f32_bytes, output_key};
use super::super::effects::{LruMap, coverage_for, draw_quad, pass_context, upload_gpu_texture};
use super::compiler::{
    Blit, COMPILED, Pending, Pipeline, REFUSED, active_compiles, blit_pipeline, try_compile_async,
};
use super::policy::{MaterialGate, store};
use super::{
    CacheStats, MATERIALS, Material, RENDERER, REST_EVENTS, REST_IDLE, SLOT_BYTES,
    event_values_with_idle, playing, stepped,
};

type PipelineKey = (
    DeviceGeneration,
    GpuTextureFormat,
    ScenePresentationProfile,
    String,
);
type MaskKey = (
    DeviceGeneration,
    GpuTextureFormat,
    ScenePresentationProfile,
    u64,
    [u32; 2],
    u32,
);

struct Prepared {
    material: Weak<Material>,
    uniforms: Uniforms,
    /// Pooled uniforms for rest-frame bakes (eliminates throwaway buffer/bindgroup allocs).
    bake_uniforms: Uniforms,
    pipeline: Arc<Pipeline>,
    textures: [wgpu::TextureView; 3],
    /// The material's param slots, written once when prepared.
    slots: wgpu::Buffer,
    bytes: usize,
    /// Frames drawn at rest, newest last, copied instead of shading again.
    frozen: Vec<Frozen>,
}

impl Prepared {
    fn held(&self) -> usize {
        self.bytes
            + self.uniforms.bytes()
            + self.bake_uniforms.bytes()
            + self
                .frozen
                .iter()
                .map(|f| f.bytes + f.blits.bytes())
                .sum::<usize>()
    }
}

/// Rest frames kept per prepared material: one per output size in use.
const FROZEN_PER_MASK: usize = 4;
/// What a rest frame's pixels depend on beyond its material: bounds size,
/// DPI scale and the sub-pixel origin of the drawn quad.
type FrozenKey = [u32; 5];

/// One rest frame: the program drawn once, frozen, at full opacity into a
/// texture of the destination's format. Node opacity is applied when copied.
struct Frozen {
    key: FrozenKey,
    view: wgpu::TextureView,
    bytes: usize,
    blits: Uniforms,
}

/// Where a rest frame sits: the quad the program covers, snapped outward to
/// whole destination pixels so the copy is texel-exact.
struct Shot {
    key: FrozenKey,
    /// Top-left of the texture in destination pixels.
    at: [f32; 2],
    /// The quad's origin inside the texture (the sub-pixel remainder).
    origin: [f32; 2],
    size: [u32; 2],
}

/// The rotated quad the program covers: `(cos, sin, width, height)`.
fn quad(m: &Material, width: f32, height: f32) -> (f32, f32, f32, f32) {
    let (sin, cos) = m.surface.rotate_deg.to_radians().sin_cos();
    (
        cos,
        sin,
        cos.abs() * width + sin.abs() * height,
        sin.abs() * width + cos.abs() * height,
    )
}

fn shot(m: &Material, c: &SceneGpuPassContext<'_>, scale: f32) -> Shot {
    let width = c.bounds.width as f32;
    let height = c.bounds.height as f32;
    let (_, _, draw_width, draw_height) = quad(m, width, height);
    let x = c.bounds.x as f32 + (width - draw_width) * 0.5;
    let y = c.bounds.y as f32 + (height - draw_height) * 0.5;
    let at = [x.floor(), y.floor()];
    let origin = [x - at[0], y - at[1]];
    Shot {
        key: [
            c.bounds.width,
            c.bounds.height,
            scale.to_bits(),
            origin[0].to_bits(),
            origin[1].to_bits(),
        ],
        at,
        origin,
        size: [
            ((origin[0] + draw_width).ceil() as u32).max(1),
            ((origin[1] + draw_height).ceil() as u32).max(1),
        ],
    }
}

/// The program's uniforms for a quad whose top-left sits at `origin` of a
/// `dest`-sized target.
#[allow(clippy::too_many_arguments)]
fn effect_uniforms(
    m: &Material,
    dest: [f32; 2],
    origin: [f32; 2],
    width: f32,
    height: f32,
    scale: f32,
    opacity: f32,
    now: u64,
    events: [f32; 4],
    idle: [f32; 4],
) -> [u8; 192] {
    let (cos, sin, draw_width, draw_height) = quad(m, width, height);
    let mut values = [0f32; 48];
    values[..4].copy_from_slice(&[dest[0], dest[1], origin[0], origin[1]]);
    values[4..8].copy_from_slice(&[
        width / scale,
        height / scale,
        (now as f64 / 1000. / f64::from(m.spec.period_s)).fract() as f32,
        0.731,
    ]);
    values[8..12].copy_from_slice(&events);
    for (i, c) in m.palette.iter().enumerate() {
        values[12 + i * 4..16 + i * 4].copy_from_slice(c);
    }
    values[28..28 + m.spec.params.len()].copy_from_slice(&m.spec.params);
    values[36..40].copy_from_slice(&[draw_width, draw_height, opacity * m.spec.intensity, 0.]);
    values[40..44].copy_from_slice(&[cos, sin, width, height]);
    values[44..48].copy_from_slice(&idle);
    values[47] = m.progress;
    f32_bytes(&values)
}

static REST_FRAMES: AtomicBool = AtomicBool::new(true);

/// Turn rest frames off (shade frozen programs on every draw, for tests that
/// compare the two); returns the previous setting.
#[doc(hidden)]
pub fn set_rest_frames(on: bool) -> bool {
    REST_FRAMES.swap(on, Ordering::Relaxed)
}

/// Compiled shader pipelines and one-time compile-error reporting.
struct PipelineCache {
    inner: Mutex<PipelineCacheInner>,
    /// Sum of `texture_bytes` across cached pipelines, readable without taking `inner`.
    texture_bytes: AtomicUsize,
}

#[derive(Default)]
struct PipelineCacheInner {
    pipelines: HashMap<PipelineKey, Pending>,
    reported: HashSet<PipelineKey>,
}

impl Default for PipelineCache {
    fn default() -> Self {
        Self {
            inner: Mutex::default(),
            texture_bytes: AtomicUsize::new(0),
        }
    }
}

enum PipelineLookup {
    Ready {
        pipeline: Arc<Pipeline>,
        texture_bytes: usize,
    },
    Pending,
    Failed {
        hash: String,
        error: String,
    },
}

impl PipelineCache {
    fn texture_bytes(&self) -> usize {
        self.texture_bytes.load(Ordering::Acquire)
    }

    fn sync_texture_bytes(&self, inner: &PipelineCacheInner) -> usize {
        let total = inner
            .pipelines
            .values()
            .map(|p| p.texture_bytes)
            .sum::<usize>();
        self.texture_bytes.store(total, Ordering::Release);
        total
    }

    fn clear_reported(&self) {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .reported
            .clear();
    }

    fn retire_generation(&self, retired: DeviceGeneration) {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner.pipelines.retain(|(g, _, _, _), _| *g != retired);
        inner.reported.retain(|(g, _, _, _)| *g != retired);
        self.sync_texture_bytes(&inner);
    }

    fn stats(&self) -> (usize, usize, usize) {
        let inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let programs = inner.pipelines.len();
        let bytes = inner
            .pipelines
            .values()
            .map(|p| p.texture_bytes)
            .sum::<usize>();
        let pending = inner
            .pipelines
            .values()
            .filter(|p| p.value.get().is_none())
            .count();
        (programs, bytes, pending)
    }

    fn get_or_compile(
        &self,
        material: &Arc<Material>,
        c: &SceneGpuPassContext<'_>,
    ) -> PipelineLookup {
        let pk = (
            c.gpu.generation(),
            c.target_format,
            c.presentation,
            material.program.hash().to_owned(),
        );
        let texture_bytes = material
            .program
            .textures()
            .iter()
            .map(|t| t.size()[0] as usize * t.size()[1] as usize * 4)
            .sum::<usize>()
            .max(8);

        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if !inner.pipelines.contains_key(&pk) {
            let used_textures = self.sync_texture_bytes(&inner);
            if inner.pipelines.len() >= 32
                || used_textures + texture_bytes > MAX_SHADER_CACHE_BYTES / 2
            {
                let live: HashSet<String> = MATERIALS
                    .snapshot()
                    .into_iter()
                    .map(|m| m.program.hash().to_owned())
                    .collect();
                inner
                    .pipelines
                    .retain(|(_, _, _, hash), p| live.contains(hash) || p.value.get().is_none());
                let after = self.sync_texture_bytes(&inner);
                if inner.pipelines.len() >= 32 || after + texture_bytes > MAX_SHADER_CACHE_BYTES / 2
                {
                    return PipelineLookup::Pending;
                }
            }
            let Some(pending) = try_compile_async(
                c.gpu.wgpu().device().clone(),
                c.target_format,
                material.program.clone(),
                texture_bytes,
            ) else {
                return PipelineLookup::Pending;
            };
            inner.pipelines.insert(pk.clone(), pending);
            self.sync_texture_bytes(&inner);
        }
        let Some(pending) = inner.pipelines.get(&pk) else {
            return PipelineLookup::Pending;
        };
        let Some(result) = pending.value.get() else {
            return PipelineLookup::Pending;
        };
        match result {
            Ok(pipeline) => PipelineLookup::Ready {
                pipeline: pipeline.clone(),
                texture_bytes,
            },
            Err(err) => {
                let err = err.clone();
                if inner.reported.insert(pk) {
                    PipelineLookup::Failed {
                        hash: material.program.hash().to_owned(),
                        error: err,
                    }
                } else {
                    PipelineLookup::Pending
                }
            }
        }
    }
}

/// Cached blit pipelines for copying frozen rest frames to a destination format.
struct BlitCache {
    blits: Mutex<LruMap<(DeviceGeneration, GpuTextureFormat), Arc<Blit>>>,
}

impl Default for BlitCache {
    fn default() -> Self {
        Self {
            blits: Mutex::new(LruMap::new(16)),
        }
    }
}

impl BlitCache {
    fn get_or_create(&self, gpu: &GpuContext, format: GpuTextureFormat) -> Arc<Blit> {
        let key = (gpu.generation(), format);
        let mut blits = self.blits.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(blit) = blits.get(&key) {
            return blit.clone();
        }
        let blit = Arc::new(blit_pipeline(gpu.wgpu().device(), format));
        blits.insert(key, blit.clone());
        blit
    }

    fn retire_generation(&self, retired: DeviceGeneration) {
        self.blits
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|(g, _), _| *g != retired);
    }
}

/// Per-output DPI scale records populated during the prepare pass.
#[derive(Default)]
struct ScaleCache {
    scales: Mutex<Scales>,
}

impl ScaleCache {
    fn record(
        &self,
        generation: DeviceGeneration,
        material_id: u64,
        dest_size: [u32; 2],
        scale: f32,
    ) {
        self.scales
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .record(generation, material_id, dest_size, scale);
    }

    fn get(&self, generation: DeviceGeneration, material_id: u64, dest_size: [u32; 2]) -> f32 {
        self.scales.lock().unwrap_or_else(|e| e.into_inner()).get(
            generation,
            material_id,
            dest_size,
        )
    }

    fn retain_live(&self) {
        self.scales
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|(_, id, _)| MATERIALS.contains(*id));
    }

    fn retire_generation(&self, retired: DeviceGeneration) {
        self.scales
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|(g, _, _)| *g != retired);
    }

    fn len(&self) -> usize {
        self.scales.lock().unwrap_or_else(|e| e.into_inner()).len()
    }
}

/// Prepared per-material GPU bindings (R8 coverage masks, slot uniforms, and
/// baked rest frames), bounded under [`MAX_SHADER_CACHE_BYTES`].
struct MaskCache {
    masks: Mutex<LruMap<MaskKey, Prepared>>,
}

impl Default for MaskCache {
    fn default() -> Self {
        Self {
            masks: Mutex::new(LruMap::new(32)),
        }
    }
}

impl MaskCache {
    fn contains(&self, key: &MaskKey) -> bool {
        self.masks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains_key(key)
    }

    fn retain_live(&self) {
        self.masks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|_, m| m.material.strong_count() > 0);
    }

    fn retire_generation(&self, retired: DeviceGeneration) {
        self.masks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|(g, _, _, _, _, _), _| *g != retired);
    }

    fn stats(&self) -> (usize, usize, usize, usize) {
        let masks = self.masks.lock().unwrap_or_else(|e| e.into_inner());
        (
            masks.len(),
            masks.values().map(Prepared::held).sum::<usize>(),
            masks.values().map(|m| m.uniforms.len()).sum(),
            masks.values().map(|m| m.frozen.len()).sum(),
        )
    }
}

/// Upload a freshly built coverage mask, static/dynamic textures, and param
/// slots for `material` and insert the resulting [`Prepared`] into `masks`.
#[allow(clippy::too_many_arguments)]
fn prepare_mask_entry<'a>(
    masks: &'a mut LruMap<MaskKey, Prepared>,
    key: MaskKey,
    material: &Arc<Material>,
    c: &SceneGpuPassContext<'_>,
    extent: [u32; 2],
    scale: f32,
    pipeline: Arc<Pipeline>,
    pipeline_texture_bytes: usize,
    total_pipeline_texture_bytes: usize,
    prebuilt_mask: Option<Vec<u8>>,
) -> Option<&'a mut Prepared> {
    masks.retain(|_, m| m.material.strong_count() > 0);
    // R8Unorm uses 1 byte per texel for coverage.
    let mask_bytes = extent[0] as usize * extent[1] as usize;
    let max_dim = 8192.min(c.gpu.wgpu().device().limits().max_texture_dimension_2d);
    if extent.contains(&0)
        || extent.iter().any(|x| *x > max_dim)
        || mask_bytes > MAX_SHADER_CACHE_BYTES / 2
    {
        return None;
    }
    while masks.len() >= 32
        || masks.values().map(Prepared::held).sum::<usize>()
            + total_pipeline_texture_bytes
            + mask_bytes
            + 8 * 192
            + SLOT_BYTES
            > MAX_SHADER_CACHE_BYTES
    {
        masks.evict_oldest()?;
    }
    let mask = prebuilt_mask.unwrap_or_else(|| build_coverage(material, extent, scale));
    let mask_view = upload_gpu_texture(
        c.gpu,
        "skin coverage",
        extent,
        GpuTextureFormat::R8_UNORM,
        &mask,
        extent[0],
    )?;
    let gpu = c.gpu.wgpu();
    let device = gpu.device();
    let upload = |texture: &wgpu::Texture, size: [u32; 2], bytes_per_pixel: u32, bytes: &[u8]| {
        gpu.queue().write_texture(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            bytes,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(size[0] * bytes_per_pixel),
                rows_per_image: Some(size[1]),
            },
            wgpu::Extent3d {
                width: size[0],
                height: size[1],
                depth_or_array_layers: 1,
            },
        );
    };
    let slots = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("skin shader param slots"),
        size: SLOT_BYTES as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let slot_bytes: [u8; SLOT_BYTES] = f32_bytes(&material.slots);
    gpu.queue().write_buffer(&slots, 0, &slot_bytes);
    // Textures are immutable; upload once with their first prepared mask.
    let first = !pipeline.uploaded.swap(true, Ordering::Relaxed);
    if first {
        for (i, t) in pipeline.textures.iter().enumerate() {
            if let Some(source) = material.program.textures().get(i) {
                upload(t, source.size(), 4, source.bytes());
            } else {
                upload(t, [1, 1], 4, &[0; 4]);
            }
        }
    }
    let mut dynamic_bytes = 0usize;
    let mut slot_views = [
        pipeline.textures[0].create_view(&Default::default()),
        pipeline.textures[1].create_view(&Default::default()),
    ];
    for (slot, maybe_dyn) in material.dynamic_textures.iter().enumerate() {
        if let Some(tex) = maybe_dyn
            && !tex.size().contains(&0)
            && tex.bytes().len() == tex.size()[0] as usize * tex.size()[1] as usize * 4
            && let Some(dyn_view) = upload_gpu_texture(
                c.gpu,
                "scene dynamic shader texture",
                tex.size(),
                GpuTextureFormat::RGBA8_UNORM_SRGB,
                tex.bytes(),
                tex.size()[0] * 4,
            )
        {
            dynamic_bytes += tex.bytes().len();
            slot_views[slot] = dyn_view;
        }
    }
    if let Some(w) = c.gpu_work {
        w.record_realloc();
        w.record_upload(
            mask.len()
                + SLOT_BYTES
                + dynamic_bytes
                + if first { pipeline_texture_bytes } else { 0 },
        );
    }
    masks.insert(
        key,
        Prepared {
            material: Arc::downgrade(material),
            uniforms: Default::default(),
            bake_uniforms: Default::default(),
            textures: [mask_view, slot_views[0].clone(), slot_views[1].clone()],
            pipeline,
            slots,
            bytes: mask_bytes + SLOT_BYTES + dynamic_bytes,
            frozen: Vec::new(),
        },
    );
    masks.get_mut(&key)
}

#[derive(Default)]
struct Renderer {
    pipelines: PipelineCache,
    masks: MaskCache,
    blits: BlitCache,
    scales: ScaleCache,
}

impl std::fmt::Debug for Renderer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SkinShaderRenderer")
    }
}

static SHARED: LazyLock<Arc<Renderer>> = LazyLock::new(|| Arc::new(Renderer::default()));

pub fn register(registry: &mut SceneGpuRendererRegistry) {
    registry.insert(RENDERER, SHARED.clone());
    nana_ui::set_material_policy(Some(Arc::new(MaterialGate)));
}

pub(super) fn clear_reported() {
    SHARED.pipelines.clear_reported();
}

/// Release dead view bindings even when the next theme is entirely static.
pub fn collect_garbage() {
    SHARED.masks.retain_live();
    SHARED.scales.retain_live();
}

pub fn cache_stats() -> CacheStats {
    let (programs, pipeline_bytes, pending) = SHARED.pipelines.stats();
    let (masks, mask_bytes, uniforms, frozen) = SHARED.masks.stats();
    let scales = SHARED.scales.len();
    CacheStats {
        programs,
        masks,
        bytes: pipeline_bytes + mask_bytes,
        uniforms,
        scales,
        compilations: COMPILED.load(Ordering::Relaxed),
        refused: REFUSED.load(Ordering::Relaxed),
        uniform_allocations: allocations(),
        frozen,
        pending,
    }
}

/// The picture an output may keep for `m`. Time and dialogue events change a
/// playing program's pixels without rebuilding commands. One at rest keeps its
/// picture once drawn, so a window with nothing else moving is not painted
/// again.
fn kept_version(m: &Material) -> Option<u64> {
    if playing(m) || m.lineless() || !REST_FRAMES.load(Ordering::Relaxed) {
        return None;
    }
    let mut hash = DefaultHasher::new();
    m.id.hash(&mut hash);
    m.settled.version()?.hash(&mut hash);
    let size = *m.logical_size.lock().unwrap_or_else(|e| e.into_inner());
    size.map(f32::to_bits).hash(&mut hash);
    Some(hash.finish())
}

/// [`kept_version`] of every live program, for tests.
pub fn kept_versions() -> Vec<Option<u64>> {
    MATERIALS
        .snapshot()
        .iter()
        .map(|m| kept_version(m))
        .collect()
}

fn mask_extent_and_key(
    material: &Material,
    c: &SceneGpuPassContext<'_>,
    scale: f32,
) -> Option<([u32; 2], MaskKey)> {
    let bounds = [c.bounds.width, c.bounds.height];
    let max_dim = 8192.min(c.gpu.wgpu().device().limits().max_texture_dimension_2d);
    if bounds.contains(&0) || bounds.iter().any(|x| *x > max_dim) {
        return None;
    }
    let extent = if material.full_coverage {
        [1, 1]
    } else {
        bounds
    };
    let key = (
        c.gpu.generation(),
        c.target_format,
        c.presentation,
        material.id,
        extent,
        if material.full_coverage {
            0
        } else {
            scale.to_bits()
        },
    );
    Some((extent, key))
}

impl Renderer {
    fn retire_generation(&self, retired: DeviceGeneration) {
        self.pipelines.retire_generation(retired);
        self.masks.retire_generation(retired);
        self.blits.retire_generation(retired);
        self.scales.retire_generation(retired);
    }

    /// The paint-only scale of `m` in this output.
    fn scale_of(&self, m: &Material, c: &SceneGpuPassContext<'_>) -> f32 {
        let logical = *m.logical_size.lock().unwrap_or_else(|e| e.into_inner());
        if logical[0] > 0.0 && logical[1] > 0.0 {
            (c.bounds.width as f32 / logical[0])
                .min(c.bounds.height as f32 / logical[1])
                .max(0.0001)
        } else {
            self.scales.get(c.gpu.generation(), m.id, c.dest_size)
        }
    }
}

fn build_coverage(material: &Material, extent: [u32; 2], scale: f32) -> Vec<u8> {
    if material.full_coverage {
        vec![255; 1]
    } else {
        coverage_for(
            &material.surface,
            extent,
            scale,
            material.surface.fill == Some([0.; 4]) && material.surface.gradient.is_none(),
        )
    }
}

impl SceneGpuRenderer for Renderer {
    fn preparation_version(&self, node: &CustomPassNode) -> Option<u64> {
        Some(node.revision)
    }
    fn content_version(&self, node: &CustomPassNode) -> Option<u64> {
        kept_version(&*MATERIALS.get(node.resource.parse().ok()?)?)
    }

    fn prepare(&self, node: &SceneGpuNode, c: SceneGpuPrepareContext<'_>) {
        let Ok(material_id) = node.custom.resource.parse::<u64>() else {
            return;
        };
        self.scales
            .record(c.gpu.generation(), material_id, c.dest_size, c.scale_factor);
    }

    fn render(&self, node: &SceneGpuNode, mut c: SceneGpuRenderContext<'_>) {
        let p = pass_context(&c);
        self.bake(node, &p, c.wgpu_encoder());
        c.with_pass("skin shader", |pass| {
            self.draw(node, pass, p, false);
        });
    }

    fn draw_in_pass(
        &self,
        node: &SceneGpuNode,
        pass: &mut ScenePass<'_, '_>,
        c: SceneGpuPassContext<'_>,
    ) -> bool {
        self.draw(node, pass, c, true)
    }
}

fn material_of(node: &SceneGpuNode) -> Option<Arc<Material>> {
    let id = node.custom.resource.parse::<u64>().ok()?;
    MATERIALS.get(id)
}

/// Whether `m` draws anything: frozen programs only with a static fallback,
/// and the dialogue only while it shows a line (or is still fading out).
fn draws(m: &Material, animated: bool, opacity: f32) -> bool {
    if !(animated || m.spec.static_fallback) {
        return false;
    }
    if m.lineless() {
        let moving_until = m.ui.display.track.moving_until();
        return opacity > 0.0
            && moving_until > 0
            && crate::clock::frame_ms() <= moving_until.saturating_add(50);
    }
    true
}

/// Bytes a rest frame for `shot` takes, if it fits beside what the other
/// materials hold. `others` excludes this material's own rest frames, which
/// a new one may replace.
fn rest_bytes(c: &SceneGpuPassContext<'_>, shot: &Shot, others: usize) -> Option<usize> {
    let max = 8192.min(c.gpu.wgpu().device().limits().max_texture_dimension_2d);
    if shot.size.iter().any(|x| *x > max) {
        return None;
    }
    let texel = c.target_format.wgpu().block_copy_size(None).unwrap_or(8) as usize;
    let bytes = shot.size[0] as usize * shot.size[1] as usize * texel;
    (others + bytes <= MAX_SHADER_CACHE_BYTES).then_some(bytes)
}

fn own_rest_bytes(prepared: &Prepared) -> usize {
    prepared
        .frozen
        .iter()
        .map(|f| f.bytes + f.blits.bytes())
        .sum()
}

fn prebuild_coverage_if_missing(
    renderer: &Renderer,
    m: &Material,
    c: &SceneGpuPassContext<'_>,
    scale: f32,
    key: &MaskKey,
) -> Option<Vec<u8>> {
    if m.full_coverage {
        return None;
    }
    let bounds = [c.bounds.width, c.bounds.height];
    if bounds.contains(&0) || renderer.masks.contains(key) {
        return None;
    }
    Some(build_coverage(m, bounds, scale))
}

enum MaskPipelineCheck {
    Cached,
    Ready(Arc<Pipeline>, usize),
    Pending,
    Failed { hash: String, error: String },
}

impl Renderer {
    /// Ensure a mask entry is prepared if missing, without holding two cache
    /// locks at once. Returns [`MaskPipelineCheck::Ready`] when a new mask entry
    /// must be inserted under `self.masks`.
    fn resolve_pipeline_if_missing(
        &self,
        m: &Arc<Material>,
        c: &SceneGpuPassContext<'_>,
        key: &MaskKey,
    ) -> MaskPipelineCheck {
        if self.masks.contains(key) {
            return MaskPipelineCheck::Cached;
        }
        self.scales.retain_live();
        match self.pipelines.get_or_compile(m, c) {
            PipelineLookup::Ready {
                pipeline,
                texture_bytes,
            } => MaskPipelineCheck::Ready(pipeline, texture_bytes),
            PipelineLookup::Pending => MaskPipelineCheck::Pending,
            PipelineLookup::Failed { hash, error } => MaskPipelineCheck::Failed { hash, error },
        }
    }

    /// Draw `node` into `pass`. A frozen program is shaded once into a rest
    /// frame and copied from then on; with no rest frame yet and `defer`,
    /// return `false` so the painter calls `render`, which bakes one first.
    fn draw(
        &self,
        node: &SceneGpuNode,
        pass: &mut ScenePass<'_, '_>,
        c: SceneGpuPassContext<'_>,
        defer: bool,
    ) -> bool {
        let Some(m) = material_of(node) else {
            return true;
        };
        let animated = playing(&m);
        let mut drawn = false;
        let done = self.draw_material(&m, node, pass, c, defer, animated, &mut drawn);
        if done && !animated {
            m.settled.set(drawn);
        }
        done
    }

    /// [`Self::draw`], noting in `drawn` whether the program's own picture
    /// reached `pass`.
    #[allow(clippy::too_many_arguments)]
    fn draw_material(
        &self,
        m: &Arc<Material>,
        node: &SceneGpuNode,
        pass: &mut ScenePass<'_, '_>,
        c: SceneGpuPassContext<'_>,
        defer: bool,
        animated: bool,
        drawn: &mut bool,
    ) -> bool {
        if !draws(m, animated, node.opacity) {
            return true;
        }
        let (disabled, retired) = {
            let mut policy = store();
            let retired = policy.observe(c.gpu.generation(), Some(c.gpu));
            (policy.is_disabled(m.program.hash()), retired)
        };
        if let Some(retired) = retired {
            self.retire_generation(retired);
        }
        if disabled {
            m.set_warming(false);
            return true;
        }
        let scale = self.scale_of(m, &c);
        let Some((extent, key)) = mask_extent_and_key(m, &c, scale) else {
            return true;
        };
        let prebuilt = prebuild_coverage_if_missing(self, m, &c, scale, &key);
        let blit = (!animated && REST_FRAMES.load(Ordering::Relaxed))
            .then(|| self.blits.get_or_create(c.gpu, c.target_format));
        let ready_pipeline = match self.resolve_pipeline_if_missing(m, &c, &key) {
            MaskPipelineCheck::Cached => None,
            MaskPipelineCheck::Ready(pipeline, texture_bytes) => Some((pipeline, texture_bytes)),
            MaskPipelineCheck::Pending => {
                m.set_warming(m.spec.static_fallback && active_compiles() > 0);
                return true;
            }
            MaskPipelineCheck::Failed { hash, error } => {
                m.set_warming(m.spec.static_fallback && active_compiles() > 0);
                store().record_compile_error(&hash, &error);
                return true;
            }
        };
        let total_pipeline_bytes = self.pipelines.texture_bytes();
        let instant = Instant::now();
        {
            let mut masks = self.masks.masks.lock().unwrap_or_else(|e| e.into_inner());
            let held = total_pipeline_bytes + masks.values().map(Prepared::held).sum::<usize>();
            let prepared = if masks.contains_key(&key) {
                masks.get_mut(&key)
            } else if let Some((pipeline, texture_bytes)) = ready_pipeline {
                prepare_mask_entry(
                    &mut masks,
                    key,
                    m,
                    &c,
                    extent,
                    scale,
                    pipeline,
                    texture_bytes,
                    total_pipeline_bytes,
                    prebuilt,
                )
            } else {
                None
            };
            let Some(prepared) = prepared else {
                m.set_warming(m.spec.static_fallback && active_compiles() > 0);
                return true;
            };
            m.set_warming(false);
            if let Some(blit) = blit {
                let shot = shot(m, &c, scale);
                if let Some(i) = prepared.frozen.iter().position(|f| f.key == shot.key) {
                    let mut frozen = prepared.frozen.remove(i);
                    copy_rest(&mut frozen, &blit, pass, &c, &shot, scale, node.opacity);
                    prepared.frozen.push(frozen);
                    *drawn = true;
                    return true;
                }
                let others = held.saturating_sub(own_rest_bytes(prepared));
                if defer && rest_bytes(&c, &shot, others).is_some() {
                    return false;
                }
            } else if !prepared.frozen.is_empty() {
                // Playing again (or rest frames are off): they are stale memory.
                prepared.frozen.clear();
            }
            let cost = m
                .program
                .compile_cost()
                .runtime_draw_cost(u64::from(c.bounds.width) * u64::from(c.bounds.height), 1);
            if !store().admit_draw(
                c.gpu.generation(),
                m.program.hash(),
                cost,
                animated,
                instant,
            ) {
                return true;
            }
            let now = if animated {
                crate::clock::frame_ms()
            } else {
                0
            };
            // `wake` asks for no frames on events while the line is gone.
            let lineless = m.component
                && m.source == Source::Display
                && m.ui.display.display.with_untracked(|v| v.empty);
            let (events, idle) = if !animated || lineless {
                (REST_EVENTS, REST_IDLE)
            } else {
                event_values_with_idle(m.ui, m.source, now)
            };
            let width = c.bounds.width as f32;
            let height = c.bounds.height as f32;
            let (_, _, draw_width, draw_height) = quad(m, width, height);
            let bytes = effect_uniforms(
                m,
                [c.dest_size[0] as f32, c.dest_size[1] as f32],
                [
                    c.bounds.x as f32 + (width - draw_width) * 0.5,
                    c.bounds.y as f32 + (height - draw_height) * 0.5,
                ],
                width,
                height,
                scale,
                node.opacity,
                stepped(&m.spec, now),
                events,
                idle,
            );
            let pipeline = &prepared.pipeline;
            let binding = prepared.uniforms.binding(
                c.gpu,
                &pipeline.layout,
                &prepared.textures,
                &pipeline.sampler,
                output_key(&c, scale),
                bytes.len(),
                Some(&prepared.slots),
            );
            draw_quad(pass, &c, &pipeline.pipeline, binding, &bytes, None);
            *drawn = true;
        }
        true
    }

    /// Shade a frozen program once into a rest frame, recorded on `encoder`
    /// ahead of the pass that copies it. Charged like one ordinary draw.
    fn bake(
        &self,
        node: &SceneGpuNode,
        c: &SceneGpuPassContext<'_>,
        encoder: &mut wgpu::CommandEncoder,
    ) {
        let Some(m) = material_of(node) else {
            return;
        };
        if playing(&m) || !draws(&m, false, node.opacity) || !REST_FRAMES.load(Ordering::Relaxed) {
            return;
        }
        let (disabled, retired) = {
            let mut policy = store();
            let retired = policy.observe(c.gpu.generation(), Some(c.gpu));
            (policy.is_disabled(m.program.hash()), retired)
        };
        if let Some(retired) = retired {
            self.retire_generation(retired);
        }
        if disabled {
            return;
        }
        let scale = self.scale_of(&m, c);
        let Some((extent, key)) = mask_extent_and_key(&m, c, scale) else {
            return;
        };
        let prebuilt = prebuild_coverage_if_missing(self, &m, c, scale, &key);
        let ready_pipeline = match self.resolve_pipeline_if_missing(&m, c, &key) {
            MaskPipelineCheck::Cached => None,
            MaskPipelineCheck::Ready(pipeline, texture_bytes) => Some((pipeline, texture_bytes)),
            MaskPipelineCheck::Pending => return,
            MaskPipelineCheck::Failed { hash, error } => {
                store().record_compile_error(&hash, &error);
                return;
            }
        };
        let total_pipeline_bytes = self.pipelines.texture_bytes();
        let shot = shot(&m, c, scale);
        let instant = Instant::now();
        {
            let mut masks = self.masks.masks.lock().unwrap_or_else(|e| e.into_inner());
            let held = total_pipeline_bytes + masks.values().map(Prepared::held).sum::<usize>();
            let prepared = if masks.contains_key(&key) {
                masks.get_mut(&key)
            } else if let Some((pipeline, texture_bytes)) = ready_pipeline {
                prepare_mask_entry(
                    &mut masks,
                    key,
                    &m,
                    c,
                    extent,
                    scale,
                    pipeline,
                    texture_bytes,
                    total_pipeline_bytes,
                    prebuilt,
                )
            } else {
                None
            };
            let Some(prepared) = prepared else {
                return;
            };
            if prepared.frozen.iter().any(|f| f.key == shot.key) {
                return;
            }
            let own = own_rest_bytes(prepared);
            let Some(bytes) = rest_bytes(c, &shot, held.saturating_sub(own)) else {
                return;
            };
            if held + bytes > MAX_SHADER_CACHE_BYTES {
                // Older sizes of this material make room for the one in use.
                prepared.frozen.clear();
            }
            let cost = m
                .program
                .compile_cost()
                .runtime_draw_cost(u64::from(shot.size[0]) * u64::from(shot.size[1]), 1);
            if !store().admit_draw(c.gpu.generation(), m.program.hash(), cost, false, instant) {
                return;
            }
            let gpu = c.gpu.wgpu();
            let device = gpu.device();
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("skin rest frame"),
                size: wgpu::Extent3d {
                    width: shot.size[0],
                    height: shot.size[1],
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: c.target_format.wgpu(),
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            let view = texture.create_view(&Default::default());
            // Full opacity: the copy applies the node's.
            let uniforms = effect_uniforms(
                &m,
                [shot.size[0] as f32, shot.size[1] as f32],
                shot.origin,
                c.bounds.width as f32,
                c.bounds.height as f32,
                scale,
                1.,
                0,
                REST_EVENTS,
                REST_IDLE,
            );
            // Reuse the pooled bake_uniforms buffer & BindGroup instead of a throwaway Uniforms::default().
            let bake_key = [
                shot.size[0],
                shot.size[1],
                shot.key[3],
                shot.key[4],
                scale.to_bits(),
            ];
            let binding = prepared.bake_uniforms.binding(
                c.gpu,
                &prepared.pipeline.layout,
                &prepared.textures,
                &prepared.pipeline.sampler,
                bake_key,
                uniforms.len(),
                Some(&prepared.slots),
            );
            gpu.queue().write_buffer(&binding.buffer, 0, &uniforms);
            let mut raw = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("skin rest frame"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            raw.set_pipeline(&prepared.pipeline.pipeline);
            raw.set_bind_group(0, &binding.group, &[]);
            raw.draw(0..6, 0..1);
            drop(raw);
            if let Some(w) = c.gpu_work {
                w.record_realloc();
                w.record_upload(uniforms.len());
                w.record_draw_call();
            }
            if prepared.frozen.len() >= FROZEN_PER_MASK {
                prepared.frozen.remove(0);
            }
            prepared.frozen.push(Frozen {
                key: shot.key,
                view,
                bytes,
                blits: Default::default(),
            });
        }
    }
}

/// Copy a rest frame into `pass` at the node's opacity.
fn copy_rest(
    frozen: &mut Frozen,
    blit: &Blit,
    pass: &mut ScenePass<'_, '_>,
    c: &SceneGpuPassContext<'_>,
    shot: &Shot,
    scale: f32,
    opacity: f32,
) {
    let values = [
        c.dest_size[0] as f32,
        c.dest_size[1] as f32,
        shot.at[0],
        shot.at[1],
        shot.size[0] as f32,
        shot.size[1] as f32,
        opacity,
        0.,
    ];
    let bytes: [u8; 32] = f32_bytes(&values);
    let binding = frozen.blits.binding(
        c.gpu,
        &blit.layout,
        std::slice::from_ref(&frozen.view),
        &blit.sampler,
        output_key(c, scale),
        bytes.len(),
        None,
    );
    draw_quad(pass, c, &blit.pipeline, binding, &bytes, None);
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use super::*;
    use crate::ui::shader_effects::policy::{PolicyStore, Verdict, budget_verdict, stopped};
    use std::time::Duration;

    #[test]
    fn a_program_drawn_on_two_lost_devices_is_disabled() {
        let mut policy = PolicyStore::default();
        let t = Instant::now();
        let lost_once = |at| {
            vec![
                ("loss-culprit".to_owned(), at + Duration::from_secs(4)),
                // Last drawn long before the loss: not a suspect.
                ("loss-bystander".to_owned(), at),
            ]
        };
        policy.strike(lost_once(t));
        assert!(!policy.is_stopped("loss-culprit"), "one loss is not proof");
        assert!(!policy.is_stopped("loss-bystander"));
        policy.strike(lost_once(t));
        assert!(policy.is_disabled("loss-culprit") && !policy.is_stopped("loss-bystander"));
        assert!(
            policy
                .take_notices()
                .iter()
                .any(|n| n.contains("loss-culpri") && n.contains("lost twice")),
        );
        // No draws on the lost device: nobody is charged.
        policy.strike(Vec::<(String, std::time::Instant)>::new());
        let _ = stopped;
    }

    #[test]
    fn the_heaviest_program_is_frozen_then_disabled_over_budget() {
        let spend = |cost, animated| super::super::policy::Spend { cost, animated };
        let mut spent = HashMap::from([
            ("light".to_owned(), spend(10, true)),
            ("heavy".to_owned(), spend(80, true)),
        ]);
        assert_eq!(budget_verdict(&spent, 100), None);
        spent.insert("light".into(), spend(30, true));
        assert_eq!(
            budget_verdict(&spent, 100),
            Some(("heavy", Verdict::Freeze))
        );
        spent.insert("heavy".into(), spend(80, false));
        assert_eq!(
            budget_verdict(&spent, 100),
            Some(("heavy", Verdict::Disable))
        );
        spent.insert("huge".into(), spend(u64::MAX, true));
        assert_eq!(budget_verdict(&spent, 100), Some(("huge", Verdict::Freeze)));
        // Every built-in, at its cost over a 3840×2160 canvas at 60 fps,
        // stays inside the budget.
        let registry = nanatype_skin::SkinRegistry::new(None, "0.1.0");
        for entry in registry.entries() {
            let skin = registry.load(&entry.id).unwrap().skin;
            for program in skin
                .shader_programs
                .values()
                .chain(skin.material_programs.values())
            {
                let frame = program
                    .compile_cost()
                    .runtime_draw_cost(3840 * 2160, 60)
                    .unwrap();
                assert!(
                    frame.get() < super::super::policy::DEFAULT_COST_BUDGET,
                    "{}: {}",
                    entry.id,
                    program.compile_cost().expanded_cost()
                );
            }
        }
    }

    #[test]
    fn border_coverage_leaves_the_center_clear() {
        let surface = Surface {
            fill: Some([0.; 4]),
            border: Some(super::super::super::surface::Border {
                widths: [3.; 4],
                color: [1.; 4],
                ..Default::default()
            }),
            radii: [18.; 4],
            ..Default::default()
        };
        let mask = super::super::super::effects::coverage_for(&surface, [160, 80], 1., true);
        assert_eq!(mask[40 * 160 + 80], 0);
        assert!(mask[160 + 80] > 100);
        assert_eq!(mask[0], 0);
    }

    #[test]
    fn framed_border_masks_do_not_shade_the_nine_slice_center() {
        let path = std::env::temp_dir().join(format!(
            "nanatype-shader-frame-{}-{}.png",
            std::process::id(),
            MATERIALS.next_id()
        ));
        image::RgbaImage::from_pixel(16, 16, image::Rgba([255; 4]))
            .save(&path)
            .unwrap();
        let mut frame = nana_ui_core::BorderImageSpec::from_source(
            nana_ui_core::BackgroundImage::url(crate::assets::file_url(&path)),
        );
        frame.slice = [nana_ui_core::BorderImageSlice::Number(4.); 4];
        frame.fill = true;
        let surface = Surface {
            frame: Some((frame, [4.; 4])),
            ..Default::default()
        };
        let full = super::super::super::effects::coverage_for(&surface, [80, 40], 1., false);
        let edge = super::super::super::effects::coverage_for(&surface, [80, 40], 1., true);
        let _ = std::fs::remove_file(&path);
        assert_eq!(full[20 * 80 + 40], 255);
        assert_eq!(edge[20 * 80 + 40], 0);
        assert_eq!(edge[40], 255);
    }
}
