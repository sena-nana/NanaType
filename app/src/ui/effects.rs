//! Pieces shared by the custom GPU effects (sweep, text light, text
//! scramble, skin shaders).
use nana_ui::DeviceGeneration;
use nana_ui::runtime::view::{AnyView, IntoView, NodeRef, Signal, signal, widget};
use nana_ui::runtime::{
    ComponentView, CustomRenderNode, GpuView, MutationQueue, NodeKind, SizeChanged, StableNodeId,
    Stack, UiWorld,
};
use nana_ui::{
    GpuContext, GpuTextureDescriptor, GpuTextureFormat, GpuTextureRegion, GpuTextureUsages,
    SceneGpuPassContext, SceneGpuPrepareContext, SceneGpuRenderContext, ScenePass, wgpu,
};
use nana_ui_core::{LengthSpec, PointerEventsSpec, PositionSpec};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::hash::Hash;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, LazyLock, Mutex, MutexGuard, Weak};

/// The live materials of one effect. A view owns its material; renderers find
/// it by id from the scene node, and a dropped material simply disappears.
pub(super) struct Registry<T> {
    next: AtomicU64,
    count: AtomicUsize,
    live: Mutex<HashMap<u64, Weak<T>>>,
}

impl<T> Default for Registry<T> {
    fn default() -> Self {
        Self {
            next: AtomicU64::new(1),
            count: AtomicUsize::new(0),
            live: Mutex::default(),
        }
    }
}

impl<T> Registry<T> {
    pub fn next_id(&self) -> u64 {
        self.next.fetch_add(1, Ordering::Relaxed)
    }
    pub fn is_empty(&self) -> bool {
        self.count.load(Ordering::Acquire) == 0
    }
    fn live(&self) -> MutexGuard<'_, HashMap<u64, Weak<T>>> {
        self.live.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub fn insert(&self, id: u64, material: &Arc<T>) {
        if self.live().insert(id, Arc::downgrade(material)).is_none() {
            self.count.fetch_add(1, Ordering::Release);
        }
    }
    /// For the material's `Drop`.
    pub fn remove(&self, id: u64) {
        if self.live().remove(&id).is_some() {
            self.count.fetch_sub(1, Ordering::Release);
        }
    }
    pub fn get(&self, id: u64) -> Option<Arc<T>> {
        self.live().get(&id)?.upgrade()
    }
    pub fn contains(&self, id: u64) -> bool {
        self.live().contains_key(&id)
    }
    /// Strong references to every live material, taken with the lock released
    /// before the caller looks at them: reading signals, or dropping the last
    /// reference (whose `Drop` calls [`remove`](Self::remove)), must never
    /// happen under it.
    pub fn snapshot(&self) -> Vec<Arc<T>> {
        if self.is_empty() {
            return Vec::new();
        }
        self.live().values().filter_map(Weak::upgrade).collect()
    }
}

/// Bounded O(log N) LRU cache replacing `.clear()`-all cliffs.
#[derive(Debug)]
pub(super) struct LruMap<K, V> {
    max_entries: usize,
    clock: u64,
    map: HashMap<K, (u64, V)>,
    order: BTreeMap<u64, K>,
}

impl<K: Clone + Eq + Hash, V> LruMap<K, V> {
    pub fn new(max_entries: usize) -> Self {
        Self {
            max_entries: max_entries.max(1),
            clock: 0,
            map: HashMap::new(),
            order: BTreeMap::new(),
        }
    }
    pub fn len(&self) -> usize {
        self.map.len()
    }
    pub fn contains_key(&self, key: &K) -> bool {
        self.map.contains_key(key)
    }
    pub fn get(&mut self, key: &K) -> Option<&V> {
        if !self.map.contains_key(key) {
            return None;
        }
        self.touch_stamp(key);
        self.map.get(key).map(|(_, v)| v)
    }
    pub fn get_mut(&mut self, key: &K) -> Option<&mut V> {
        if !self.map.contains_key(key) {
            return None;
        }
        self.touch_stamp(key);
        self.map.get_mut(key).map(|(_, v)| v)
    }
    fn touch_stamp(&mut self, key: &K) {
        self.clock += 1;
        let next = self.clock;
        if let Some((stamp, _)) = self.map.get_mut(key) {
            let old = *stamp;
            *stamp = next;
            self.order.remove(&old);
            self.order.insert(next, key.clone());
        }
    }
    pub fn insert(&mut self, key: K, value: V) {
        if let Some((old_stamp, old_val)) = self.map.get_mut(&key) {
            let old = *old_stamp;
            self.clock += 1;
            *old_stamp = self.clock;
            *old_val = value;
            self.order.remove(&old);
            self.order.insert(self.clock, key);
            return;
        }
        while self.map.len() >= self.max_entries {
            if self.evict_oldest().is_none() {
                break;
            }
        }
        self.clock += 1;
        let stamp = self.clock;
        self.order.insert(stamp, key.clone());
        self.map.insert(key, (stamp, value));
    }
    pub fn evict_oldest(&mut self) -> Option<(K, V)> {
        let (&stamp, _) = self.order.iter().next()?;
        let key = self.order.remove(&stamp)?;
        let (_, value) = self.map.remove(&key)?;
        Some((key, value))
    }
    pub fn retain(&mut self, mut keep: impl FnMut(&K, &mut V) -> bool) {
        let order = &mut self.order;
        self.map.retain(|k, (stamp, v)| {
            let ok = keep(k, v);
            if !ok {
                order.remove(stamp);
            }
            ok
        });
    }
    pub fn values(&self) -> impl Iterator<Item = &V> {
        self.map.values().map(|(_, v)| v)
    }
}

/// Tracks up to 4 active GPU device generations, retiring the oldest.
#[derive(Debug, Default)]
pub(super) struct DeviceGenerations(Vec<DeviceGeneration>);

impl DeviceGenerations {
    pub fn touch(&mut self, generation: DeviceGeneration) -> Option<DeviceGeneration> {
        if self.0.contains(&generation) {
            return None;
        }
        self.0.push(generation);
        (self.0.len() > 4).then(|| self.0.remove(0))
    }
    pub fn contains(&self, generation: DeviceGeneration) -> bool {
        self.0.contains(&generation)
    }
}

/// Shared persistent 2-worker compilation / rasterization pool.
/// Replaces per-compile 16 MiB OS thread spawns across `shader_effects` and `text_light`.
pub(super) struct CompilerPool {
    queue: Mutex<VecDeque<Box<dyn FnOnce() + Send>>>,
    wake: Condvar,
    active: AtomicUsize,
}

static COMPILER_POOL: LazyLock<Arc<CompilerPool>> = LazyLock::new(|| CompilerPool::start(2));

pub(super) fn compiler_pool() -> &'static Arc<CompilerPool> {
    &COMPILER_POOL
}

impl CompilerPool {
    fn start(workers: usize) -> Arc<Self> {
        let pool = Arc::new(Self {
            queue: Mutex::new(VecDeque::new()),
            wake: Condvar::new(),
            active: AtomicUsize::new(0),
        });
        for i in 0..workers {
            let shared = Arc::clone(&pool);
            let spawned = std::thread::Builder::new()
                .name(format!("nanatype-gpu-worker-{i}"))
                .stack_size(16 << 20)
                .spawn(move || {
                    loop {
                        let task = {
                            let mut queue = shared.queue.lock().unwrap_or_else(|e| e.into_inner());
                            loop {
                                if let Some(task) = queue.pop_front() {
                                    break task;
                                }
                                queue = shared.wake.wait(queue).unwrap_or_else(|e| e.into_inner());
                            }
                        };
                        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(task));
                    }
                });
            if let Err(err) = spawned {
                nanatype_diag::report!(crate::diag::WORKER_UNAVAILABLE; "gpu-worker-{i}: {err}");
            }
        }
        pool
    }

    pub fn active_slots(&self) -> usize {
        self.active.load(Ordering::Relaxed)
    }

    /// Try to acquire one of the 2 bounded slots (non-blocking).
    /// Returns `false` if both slots are busy.
    pub fn try_submit(&self, task: impl FnOnce() + Send + 'static) -> bool {
        loop {
            let cur = self.active.load(Ordering::Relaxed);
            if cur >= 2 {
                return false;
            }
            if self
                .active
                .compare_exchange(cur, cur + 1, Ordering::Relaxed, Ordering::Relaxed)
                .is_ok()
            {
                break;
            }
        }
        let active_ref = Arc::clone(&COMPILER_POOL);
        let mut queue = self.queue.lock().unwrap_or_else(|e| e.into_inner());
        queue.push_back(Box::new(move || {
            struct Slot<'a>(&'a AtomicUsize);
            impl Drop for Slot<'_> {
                fn drop(&mut self) {
                    self.0.fetch_sub(1, Ordering::Relaxed);
                }
            }
            let _slot = Slot(&active_ref.active);
            task();
        }));
        self.wake.notify_one();
        true
    }

    /// Submit background GPU/CPU work without slot refusal.
    pub fn submit(&self, task: impl FnOnce() + Send + 'static) {
        let mut queue = self.queue.lock().unwrap_or_else(|e| e.into_inner());
        queue.push_back(Box::new(task));
        self.wake.notify_one();
    }
}

type PlacementKey = (DeviceGeneration, u64, [u32; 2]);
type PlacementEntry = (f32, [f32; 2], [f32; 2]);

/// Shared glyph-layout capture & viewport placement cache for `text_light` and `text_scramble`.
#[derive(Debug)]
pub(super) struct PlacementCache {
    entries: LruMap<PlacementKey, PlacementEntry>,
}

impl Default for PlacementCache {
    fn default() -> Self {
        Self {
            entries: LruMap::new(128),
        }
    }
}

impl PlacementCache {
    pub fn record(&mut self, id: u64, c: &SceneGpuPrepareContext<'_>) {
        self.entries.insert(
            (c.gpu.generation(), id, c.dest_size),
            (
                c.scale_factor,
                [c.bounds.x, c.bounds.y],
                [c.bounds.width, c.bounds.height],
            ),
        );
    }

    pub fn get(
        &mut self,
        id: u64,
        c: &SceneGpuPassContext<'_>,
        fallback_dpi: f32,
    ) -> (f32, [f32; 2], [f32; 2]) {
        self.entries
            .get(&(c.gpu.generation(), id, c.dest_size))
            .copied()
            .unwrap_or((
                fallback_dpi,
                [
                    c.bounds.x as f32 / fallback_dpi,
                    c.bounds.y as f32 / fallback_dpi,
                ],
                [
                    c.bounds.width as f32 / fallback_dpi,
                    c.bounds.height as f32 / fallback_dpi,
                ],
            ))
    }

    pub fn retain_live<T>(&mut self, registry: &Registry<T>) {
        self.entries.retain(|(_, id, _), _| registry.contains(*id));
    }
}

/// Computes `(scale, crop)` for a retained text overlay in `draw_in_pass`.
pub(super) fn overlay_scale_and_crop(
    c: &SceneGpuPassContext<'_>,
    dpi: f32,
    position: [f32; 2],
    extent: [f32; 2],
    logical_size: [f32; 2],
) -> Option<(f32, [f32; 2])> {
    let scale = extent[0] * dpi / logical_size[0].max(1.);
    if !scale.is_finite() || scale <= 0. {
        return None;
    }
    let crop = [
        (c.bounds.x as f32 - position[0] * dpi) / scale,
        (c.bounds.y as f32 - position[1] * dpi) / scale,
    ];
    Some((scale, crop))
}

/// Snapshot the shaped text layout and relative `[origin, size]` against the overlay layer.
pub(super) fn capture_text_bounds(
    world: &UiWorld,
    text_node: NodeRef,
    layer: StableNodeId,
) -> Option<(Arc<nana_text::TextLayout>, [f32; 2], [f32; 2])> {
    let text = text_node.get_untracked()?;
    let (_, layout) = world.text_layout(text)?;
    let (tb, lb) = (world.layout_box(text)?, world.layout_box(layer)?);
    Some((
        layout.clone(),
        [tb.x - lb.x, tb.y - lb.y],
        [lb.width, lb.height],
    ))
}

/// Wrap a text node and an effect overlay layer in a shared responsive container.
pub(super) fn wrap_text_overlay(
    ui: super::Stage,
    text: AnyView,
    objects: Option<AnyView>,
    layer: AnyView,
) -> AnyView {
    let initial_shrink = ui.skin.with_untracked(|s| {
        s.dialogue.overflow.unwrapped()
            && !ui.settings.with_untracked(|settings| {
                crate::canvas::Canvas::Display.vertical_text(settings, s)
            })
    });
    widget(
        Stack::column(0.)
            .width(if initial_shrink {
                LengthSpec::Shrink
            } else {
                LengthSpec::Fill
            })
            .with_layout(|l| {
                l.position = PositionSpec::Relative;
                l.min_width = Some(LengthSpec::Px(0.));
            }),
    )
    .bind(move |v: &mut Stack| {
        let [w, h] = ui.display_size.get();
        let shrink_width = ui.skin.with(|s| s.dialogue.overflow.unwrapped())
            && !super::dialogue::vertical_text(ui);
        let height = (!shrink_width && h > w && w > 0.)
            .then(|| LengthSpec::Px(ui.text_area_height.get().max(1.)));
        super::restyle(v, |l| {
            l.width = Some(if shrink_width {
                LengthSpec::Shrink
            } else {
                LengthSpec::Fill
            });
            l.height = height;
        });
    })
    .children((text, objects, layer))
    .into_any()
}

/// Apply standard absolute overlay layout (100% + `pad` on each side).
pub(super) fn style_overlay_gpu(base: &mut GpuView, pad: f32) {
    let l = Arc::make_mut(&mut base.style.layout);
    l.position = PositionSpec::Absolute;
    l.offset_left = Some(LengthSpec::Px(-pad));
    l.offset_top = Some(LengthSpec::Px(-pad));
    if pad == 0.0 {
        l.width = Some(LengthSpec::Percent(100.));
        l.height = Some(LengthSpec::Percent(100.));
    } else {
        l.width = Some(super::surface::calc(100., pad * 2.));
        l.height = Some(super::surface::calc(100., pad * 2.));
    }
    l.pointer_events = Some(PointerEventsSpec::None);
}

/// Handle backed by a custom [`SceneGpuRenderer`] and mounted via [`CustomGpuView`].
pub(super) trait CustomGpuHandle: Send + Sync + 'static {
    const RENDERER: &'static str;
    fn id(&self) -> u64;
    fn resource(&self) -> String {
        self.id().to_string()
    }
    fn on_project(&self, _world: &UiWorld, _id: StableNodeId) {}
}

/// Shared `ComponentView` wrapper for custom GPU overlay handles.
pub(super) struct CustomGpuView<T: CustomGpuHandle> {
    pub base: GpuView,
    pub handle: Arc<T>,
    pub size: [u32; 2],
}

impl<T: CustomGpuHandle> Clone for CustomGpuView<T> {
    fn clone(&self) -> Self {
        Self {
            base: self.base.clone(),
            handle: Arc::clone(&self.handle),
            size: self.size,
        }
    }
}

impl<T: CustomGpuHandle> PartialEq for CustomGpuView<T> {
    fn eq(&self, other: &Self) -> bool {
        self.base == other.base && self.handle.id() == other.handle.id() && self.size == other.size
    }
}

impl<T: CustomGpuHandle> ComponentView for CustomGpuView<T> {
    fn share_layouts(&mut self, share: &mut dyn FnMut(&mut Arc<nana_ui_core::LayoutStyle>)) {
        self.base.share_layouts(share);
    }
    fn node_kind(&self) -> NodeKind {
        self.base.node_kind()
    }
    fn project(&self, id: StableNodeId, world: &UiWorld, mutations: &mut MutationQueue) {
        self.base.project(id, world, mutations);
        self.handle.on_project(world, id);
        mutations.set_custom_render(
            id,
            Some(CustomRenderNode::new(
                T::RENDERER,
                self.handle.resource(),
                1,
            )),
        );
    }
}

/// Construct a positioned [`CustomGpuView`] overlay with `pad` logical expansion.
pub(super) fn custom_gpu_view<T: CustomGpuHandle>(handle: Arc<T>, pad: f32) -> CustomGpuView<T> {
    let mut base = GpuView::new(handle.id());
    style_overlay_gpu(&mut base, pad);
    CustomGpuView {
        base,
        handle,
        size: [0; 2],
    }
}

/// Parse `"<prefix>:<id>"` resource string into `u64`.
pub(super) fn parse_resource_id(resource: &str, prefix: &str) -> Option<u64> {
    resource
        .strip_prefix(prefix)?
        .strip_prefix(':')?
        .parse()
        .ok()
}

/// Wire `SizeChanged` + `bind` onto an overlay component view.
pub(super) fn bind_overlay_layer<V>(
    view: V,
    size: Signal<[u32; 2]>,
    bind: impl Fn(&mut V) + Send + 'static,
) -> AnyView
where
    V: ComponentView + Clone + PartialEq + 'static,
{
    widget(view)
        .on(move |e: &SizeChanged| {
            size.set_if_changed([e.width.to_bits(), e.height.to_bits()]);
        })
        .bind(bind)
        .into_any()
}

/// Build a `SizeChanged`-bound overlay layer for text-attached GPU effects.
pub(super) fn text_overlay_layer<T: CustomGpuHandle>(handle: Arc<T>, pad: f32) -> AnyView {
    let size = signal([0u32; 2]);
    let view = custom_gpu_view(handle, pad);
    bind_overlay_layer(view, size, move |v: &mut CustomGpuView<T>| {
        v.size = size.get();
    })
}

/// Shared gating for retained text effects (`text_light`, `text_scramble`).
pub(super) fn text_effect_active(
    ui: super::Stage,
    preview: bool,
    exit: Option<(u64, u16)>,
    now: u64,
    has_active_entrance: impl FnOnce() -> bool,
) -> bool {
    if preview && (!ui.shader_preview.get_untracked() || !ui.live_preview.get()) {
        return false;
    }
    if !super::materials::enabled(ui) || ui.reduced_motion.get_untracked() {
        return false;
    }
    if let Some((at, ms)) = exit
        && now >= at
    {
        return now < at + u64::from(ms);
    }
    has_active_entrance()
}

/// Snapshot `live` outside signal reads and check whether any matching handle is animating.
pub(super) fn track_text_animating<T>(
    live: &Registry<T>,
    ui: super::Stage,
    now: u64,
    preview: bool,
    meta: impl Fn(&T) -> (bool, super::Stage),
    active: impl Fn(&T, u64) -> bool,
) -> bool {
    live.snapshot().into_iter().any(|item| {
        let (item_preview, item_ui) = meta(&item);
        item_preview == preview
            && if preview {
                item_ui.shader_preview == ui.shader_preview
            } else {
                item_ui.display == ui.display
            }
            && active(&item, now)
    })
}

pub(super) fn pass_context<'a>(c: &SceneGpuRenderContext<'a>) -> SceneGpuPassContext<'a> {
    SceneGpuPassContext {
        gpu: c.gpu,
        target_format: c.target_format,
        presentation: c.presentation,
        bounds: c.bounds,
        clip: c.clip,
        dest_size: c.dest_size,
        gpu_work: c.gpu_work,
    }
}

pub(super) fn uniform_bgl_entry(
    binding: u32,
    visibility: wgpu::ShaderStages,
    min_binding_size: Option<u64>,
) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: min_binding_size.and_then(std::num::NonZeroU64::new),
        },
        count: None,
    }
}

pub(super) fn texture_bgl_entry(binding: u32, filterable: bool) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

pub(super) fn sampler_bgl_entry(binding: u32, filtering: bool) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Sampler(if filtering {
            wgpu::SamplerBindingType::Filtering
        } else {
            wgpu::SamplerBindingType::NonFiltering
        }),
        count: None,
    }
}

pub(super) fn linear_sampler(device: &wgpu::Device, label: &'static str) -> wgpu::Sampler {
    device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some(label),
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        ..Default::default()
    })
}

#[allow(clippy::too_many_arguments)]
pub(super) fn create_premultiplied_pipeline(
    device: &wgpu::Device,
    label: &'static str,
    layout: &wgpu::BindGroupLayout,
    wgsl: &str,
    vertex_entry: &'static str,
    fragment_entry: &'static str,
    vertex_buffers: &[Option<wgpu::VertexBufferLayout<'_>>],
    format: wgpu::TextureFormat,
) -> wgpu::RenderPipeline {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(label),
        source: wgpu::ShaderSource::Wgsl(wgsl.into()),
    });
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some(label),
        bind_group_layouts: &[Some(layout)],
        immediate_size: 0,
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(&pipeline_layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some(vertex_entry),
            buffers: vertex_buffers,
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some(fragment_entry),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        primitive: Default::default(),
        depth_stencil: None,
        multisample: Default::default(),
        multiview_mask: None,
        cache: None,
    })
}

pub(super) fn upload_gpu_texture(
    gpu: &GpuContext,
    label: &'static str,
    size: [u32; 2],
    format: GpuTextureFormat,
    bytes: &[u8],
    bytes_per_row: u32,
) -> Option<wgpu::TextureView> {
    let texture = gpu
        .create_texture(&GpuTextureDescriptor {
            label: Some(label),
            width: size[0],
            height: size[1],
            format,
            usage: GpuTextureUsages::SAMPLED | GpuTextureUsages::COPY_DST,
        })
        .ok()?;
    gpu.write_texture(
        &texture,
        GpuTextureRegion {
            x: 0,
            y: 0,
            width: size[0],
            height: size[1],
        },
        bytes,
        bytes_per_row,
    )
    .ok()?;
    Some(texture.wgpu_view().clone())
}

pub(super) fn draw_quad(
    pass: &mut ScenePass<'_, '_>,
    c: &SceneGpuPassContext<'_>,
    pipeline: &wgpu::RenderPipeline,
    binding: &super::effect_uniforms::Binding,
    upload: &[u8],
    instances: Option<(&wgpu::Buffer, u32)>,
) {
    c.gpu
        .wgpu()
        .queue()
        .write_buffer(&binding.buffer, 0, upload);
    if let Some(work) = c.gpu_work {
        work.record_upload(upload.len());
        work.record_draw_call();
    }
    let raw = pass.wgpu();
    raw.set_pipeline(pipeline);
    raw.set_bind_group(0, &binding.group, &[]);
    let instance_count = if let Some((buffer, count)) = instances {
        raw.set_vertex_buffer(0, buffer.slice(..));
        count
    } else {
        1
    };
    raw.draw(0..6, 0..instance_count);
}

/// Shared WGSL fullscreen quad vertex helper (6-vertex triangle pair).
pub(super) const FULLSCREEN_QUAD_WGSL: &str = r#"
fn fullscreen_quad_uv(i: u32) -> vec2<f32> {
    let points = array<vec2<f32>, 6>(
        vec2(0., 0.), vec2(1., 0.), vec2(0., 1.),
        vec2(0., 1.), vec2(1., 0.), vec2(1., 1.)
    );
    return points[i];
}
"#;

/// An sRGB channel in linear light.
pub(super) fn linear(v: u8) -> f32 {
    let v = f32::from(v) / 255.0;
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

/// Collects a glyph outline as a tiny-skia path.
pub(super) struct Outline(pub tiny_skia::PathBuilder);
impl ttf_parser::OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to(x, y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.line_to(x, y);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.0.quad_to(x1, y1, x, y);
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.0.cubic_to(x1, y1, x2, y2, x, y);
    }
    fn close(&mut self) {
        self.0.close();
    }
}

#[cfg(test)]
mod tests {
    use super::Registry;
    use std::sync::Arc;

    #[test]
    fn registry_tracks_emptiness_across_insert_reinsert_and_remove() {
        let reg = Registry::default();
        assert!(reg.is_empty());
        assert!(reg.snapshot().is_empty());

        let first = Arc::new(1u32);
        let second = Arc::new(2u32);
        reg.insert(10, &first);
        reg.insert(10, &second);
        assert!(!reg.is_empty());
        assert_eq!(reg.snapshot().len(), 1);

        reg.remove(99);
        assert!(!reg.is_empty());

        reg.remove(10);
        assert!(reg.is_empty());
        assert!(reg.snapshot().is_empty());
    }
}
