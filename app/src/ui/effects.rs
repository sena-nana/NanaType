//! Pieces shared by the custom GPU effects (sweep, text light, text
//! scramble, skin shaders).
use nana_ui::DeviceGeneration;
use nana_ui::runtime::view::{AnyView, IntoView, NodeRef, Signal, signal, widget};
use nana_ui::runtime::{
    ComponentView, CustomPassNode, GpuView, MutationQueue, NodeKind, SizeChanged, StableNodeId,
    Stack, UiWorld,
};
use nana_ui::{
    GpuContext, GpuTextureDescriptor, GpuTextureFormat, GpuTextureRegion, GpuTextureUsages,
    SceneGpuPassContext, SceneGpuPrepareContext, SceneGpuRenderContext, ScenePass, wgpu,
};
use nana_ui_core::{LengthSpec, PointerEventsSpec, PositionSpec};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::hash::Hash;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, LazyLock, Mutex, MutexGuard, Weak};
use std::time::SystemTime;

use nanatype_skin::ShapeCommand;

use super::surface::{Surface, SurfaceKind};

/// Unified GPU effect renderer registry used by native windows, OBS output, and snapshot tools.
pub fn renderers() -> nana_ui::SceneGpuRendererRegistry {
    static REGISTRY: LazyLock<nana_ui::SceneGpuRendererRegistry> = LazyLock::new(|| {
        let mut registry = nana_ui::default_scene_gpu_renderers();
        sweep::register(&mut registry);
        super::shader_effects::register(&mut registry);
        super::text_effects::register(&mut registry);
        registry
    });
    REGISTRY.clone()
}

/// Release GPU resources of every custom effect whose material is gone.
pub fn collect_garbage() {
    super::shader_effects::collect_garbage();
    sweep::collect_own_garbage();
    super::text_effects::collect_own_garbage();
}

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

    pub fn retire_generation(&mut self, retired: DeviceGeneration) {
        self.entries.retain(|(g, _, _), _| *g != retired);
    }
}

/// Per-glyph context yielded by [`walk_shaped_glyphs`].
pub(super) struct ShapedGlyphCtx<'a> {
    pub line: &'a nana_text::LineBox,
    pub run: &'a nana_text::ShapedRun,
    pub glyph: &'a nana_text::ShapedGlyph,
    pub vertical: bool,
    pub sideways: bool,
    pub centre: f32,
    pub pen: f32,
}

impl ShapedGlyphCtx<'_> {
    /// Physical-space affine transform mapping font EM units into layout pixels,
    /// handling horizontal, upright vertical, and sideways-rotated vertical runs.
    pub fn transform(&self, unit_scale: f32) -> tiny_skia::Transform {
        if self.sideways {
            tiny_skia::Transform::from_row(
                0.,
                unit_scale,
                unit_scale,
                0.,
                self.centre - (self.run.metrics.ascent_px - self.run.metrics.descent_px) * 0.5
                    + self.glyph.offset_y_px,
                self.pen + self.glyph.offset_x_px,
            )
        } else if self.vertical {
            tiny_skia::Transform::from_row(
                unit_scale,
                0.,
                0.,
                -unit_scale,
                self.centre + self.glyph.offset_x_px,
                self.pen - self.glyph.offset_y_px,
            )
        } else {
            tiny_skia::Transform::from_row(
                unit_scale,
                0.,
                0.,
                -unit_scale,
                self.pen + self.glyph.offset_x_px,
                self.line.metrics.baseline_y_px - self.glyph.offset_y_px,
            )
        }
    }
}

/// Walk every non-object shaped glyph in `layout` with unified vertical/sideways geometry.
pub(super) fn walk_shaped_glyphs(
    layout: &nana_text::TextLayout,
    mut f: impl FnMut(ShapedGlyphCtx<'_>),
) {
    let vertical = layout.is_vertical();
    let physical_w = layout.physical_size().0;
    for line in &layout.lines {
        let centre = layout.physical_x_of_block(line.metrics.baseline_y_px, physical_w);
        for run in layout.line_runs(line) {
            if run.is_object() {
                continue;
            }
            let sideways = vertical && run.orientation == nana_text::RunOrientation::Sideways;
            let mut pen = run.origin_x_px;
            for glyph in &run.glyphs {
                f(ShapedGlyphCtx {
                    line,
                    run,
                    glyph,
                    vertical,
                    sideways,
                    centre,
                    pen,
                });
                pen += glyph.advance_px;
            }
        }
    }
}

/// Static single-channel R8 alpha coverage, built once per physical size and surface revision.
pub(super) fn coverage(surface: &Surface, size: [u32; 2], scale: f32) -> Vec<u8> {
    coverage_for(surface, size, scale, false)
}

pub(super) fn coverage_for(
    surface: &Surface,
    size: [u32; 2],
    scale: f32,
    stroke_only: bool,
) -> Vec<u8> {
    let [w, h] = size;
    let logical = [w as f32 / scale, h as f32 / scale];
    if let SurfaceKind::Frame { widths, .. } = surface.kind() {
        // A failed image decode must not fall through to a rectangular mask.
        let mut mask =
            frame_coverage(surface, size, scale).unwrap_or_else(|| vec![0; (w * h) as usize]);
        if stroke_only {
            let [top, right, bottom, left] = widths.map(|v| v * scale);
            for y in 0..h {
                for x in 0..w {
                    if x as f32 >= left
                        && (x as f32) < w as f32 - right
                        && y as f32 >= top
                        && (y as f32) < h as f32 - bottom
                    {
                        mask[(y * w + x) as usize] = 0;
                    }
                }
            }
        }
        return mask;
    }
    let polygon = surface
        .polygon
        .as_ref()
        .filter(|_| !surface.is_vector())
        .and_then(|points| {
            let mut builder = tiny_skia::PathBuilder::new();
            for (i, [x, y]) in points.iter().copied().enumerate() {
                let (x, y) = (x * w as f32 / 100.0, y * h as f32 / 100.0);
                if i == 0 {
                    builder.move_to(x, y);
                } else {
                    builder.line_to(x, y);
                }
            }
            builder.close();
            let path = builder.finish()?;
            let mut p = tiny_skia::Pixmap::new(w, h)?;
            let mut paint = tiny_skia::Paint::default();
            paint.set_color_rgba8(255, 255, 255, 255);
            p.fill_path(
                &path,
                &paint,
                tiny_skia::FillRule::Winding,
                tiny_skia::Transform::identity(),
                None,
            );
            Some(p.take())
        });
    let mut out = vec![0; (w * h) as usize];
    let mut pixmap = tiny_skia::Pixmap::new(w, h).expect("positive coverage size");
    let mut paint = tiny_skia::Paint::default();
    paint.set_color_rgba8(255, 255, 255, 255);
    let transform = tiny_skia::Transform::from_scale(scale, scale);
    let stroke_alpha = surface
        .border
        .as_ref()
        .map(|b| b.color)
        .or(surface.fill)
        .map_or(0.0, |c| c[3]);
    // Reuse one raster buffer for every part; only ink and opacity differ.
    let mut raster = |path: &tiny_skia::Path, even_odd, stroke: Option<f32>, opacity: f32| {
        pixmap.fill(tiny_skia::Color::TRANSPARENT);
        if let Some(width) = stroke {
            pixmap.stroke_path(
                path,
                &paint,
                &tiny_skia::Stroke {
                    width,
                    line_cap: tiny_skia::LineCap::Round,
                    line_join: tiny_skia::LineJoin::Round,
                    ..Default::default()
                },
                transform,
                None,
            );
        } else {
            pixmap.fill_path(path, &paint, fill_rule(even_odd), transform, None);
        }
        for (i, (target, mask)) in out
            .iter_mut()
            .zip(pixmap.data().as_chunks::<4>().0.iter())
            .enumerate()
        {
            let ink = if stroke.is_some() {
                stroke_alpha
            } else {
                fill_alpha(
                    surface,
                    [
                        ((i as u32 % w) as f32 + 0.5) / scale,
                        ((i as u32 / w) as f32 + 0.5) / scale,
                    ],
                    logical,
                )
            };
            let clip = polygon
                .as_ref()
                .map_or(1.0, |p| f32::from(p[i * 4 + 3]) / 255.0);
            let alpha = (f32::from(mask[3]) / 255.0 * opacity * ink * clip).clamp(0.0, 1.0);
            *target = (alpha * 255.0 + f32::from(*target) * (1.0 - alpha)).round() as u8;
        }
    };
    if let SurfaceKind::Motif(motif) = surface.kind() {
        for part in nanatype_skin::motif_paths(motif, logical) {
            let mut builder = tiny_skia::PathBuilder::new();
            append_path(&mut builder, &part.path);
            if let Some(path) = builder.finish() {
                raster(
                    &path,
                    part.path.even_odd,
                    (!part.fill).then_some(part.stroke_width),
                    part.opacity,
                );
            }
        }
    } else {
        let mut builder = tiny_skia::PathBuilder::new();
        let mut even_odd = false;
        if let Some(shape) = surface.contour_path(logical) {
            even_odd = shape.even_odd;
            append_path(&mut builder, &shape);
        } else {
            let [w, h] = logical;
            let [tl, tr, br, bl] = surface.radii.map(|v| v.max(0.0).min(w.min(h) * 0.5));
            let k = 0.5522848;
            builder.move_to(tl, 0.0);
            builder.line_to(w - tr, 0.0);
            builder.cubic_to(w - tr + k * tr, 0.0, w, tr - k * tr, w, tr);
            builder.line_to(w, h - br);
            builder.cubic_to(w, h - br + k * br, w - br + k * br, h, w - br, h);
            builder.line_to(bl, h);
            builder.cubic_to(bl - k * bl, h, 0.0, h - bl + k * bl, 0.0, h - bl);
            builder.line_to(0.0, tl);
            builder.cubic_to(0.0, tl - k * tl, tl - k * tl, 0.0, tl, 0.0);
            builder.close();
        }
        if let Some(path) = builder.finish() {
            let stroke = stroke_only.then(|| {
                surface
                    .border
                    .as_ref()
                    .map_or(1., |b| b.widths.into_iter().fold(0., f32::max))
            });
            raster(&path, even_odd, stroke, 1.0);
        }
    }
    out
}

fn fill_alpha(surface: &Surface, point: [f32; 2], logical: [f32; 2]) -> f32 {
    let mut alpha = surface.fill.map_or(0.0, |c| c[3]);
    if let Some(nana_ui_core::BackgroundImage::Gradient(gradient)) = &surface.gradient {
        let (at, stops) = match gradient {
            nana_ui_core::CssGradient::Linear(g) => {
                let angle = g.angle_deg.to_radians();
                let dir = [angle.sin(), -angle.cos()];
                let span = dir[0].abs() * logical[0] + dir[1].abs() * logical[1];
                (
                    0.5 + ((point[0] - logical[0] * 0.5) * dir[0]
                        + (point[1] - logical[1] * 0.5) * dir[1])
                        / span.max(0.001),
                    &g.stops,
                )
            }
            nana_ui_core::CssGradient::Radial(g) => {
                let center = g
                    .resolved_center(logical[0], logical[1])
                    .unwrap_or([0.5, 0.5]);
                let center = [center[0] * logical[0], center[1] * logical[1]];
                let (dx, dy) = (
                    center[0].max(logical[0] - center[0]).max(0.1),
                    center[1].max(logical[1] - center[1]).max(0.1),
                );
                let (rx, ry) = if g.circle {
                    let r = dx.hypot(dy);
                    (r, r)
                } else {
                    (dx * 2.0_f32.sqrt(), dy * 2.0_f32.sqrt())
                };
                (
                    ((point[0] - center[0]) / rx).hypot((point[1] - center[1]) / ry),
                    &g.stops,
                )
            }
        };
        let g = gradient_alpha(stops, at);
        alpha = g + alpha * (1.0 - g);
    }
    alpha.clamp(0.0, 1.0)
}

fn fill_rule(even_odd: bool) -> tiny_skia::FillRule {
    if even_odd {
        tiny_skia::FillRule::EvenOdd
    } else {
        tiny_skia::FillRule::Winding
    }
}

fn append_path(builder: &mut tiny_skia::PathBuilder, shape: &nanatype_skin::ShapePath) {
    for command in &shape.commands {
        match *command {
            ShapeCommand::Move([x, y]) => builder.move_to(x, y),
            ShapeCommand::Line([x, y]) => builder.line_to(x, y),
            ShapeCommand::Quad([a, b], [x, y]) => builder.quad_to(a, b, x, y),
            ShapeCommand::Cubic([a, b], [c, d], [x, y]) => builder.cubic_to(a, b, c, d, x, y),
            ShapeCommand::Close => builder.close(),
        }
    }
}

fn gradient_alpha(stops: &[nana_ui_core::GradientStop], t: f32) -> f32 {
    let Some(first) = stops.first() else {
        return 0.0;
    };
    if t <= first.position {
        return first.color.to_srgb()[3];
    }
    for pair in stops.windows(2) {
        if t <= pair[1].position {
            let f = ((t - pair[0].position) / (pair[1].position - pair[0].position).max(0.0001))
                .clamp(0.0, 1.0);
            return pair[0].color.to_srgb()[3] * (1.0 - f) + pair[1].color.to_srgb()[3] * f;
        }
    }
    stops.last().unwrap().color.to_srgb()[3]
}

#[derive(Clone)]
struct CachedAlpha {
    len: u64,
    modified: Option<SystemTime>,
    width: u32,
    height: u32,
    alpha: Arc<[u8]>,
}

static FRAME_ALPHA_CACHE: LazyLock<Mutex<LruMap<PathBuf, CachedAlpha>>> =
    LazyLock::new(|| Mutex::new(LruMap::new(16)));

enum AlphaLookup {
    Loaded(CachedAlpha),
    Oversized,
    Missing,
}

fn load_frame_alpha(path: &Path) -> AlphaLookup {
    let Ok(meta) = std::fs::metadata(path) else {
        return AlphaLookup::Missing;
    };
    let len = meta.len();
    if len > crate::media::MAX_FILE_BYTES {
        return AlphaLookup::Oversized;
    }
    let modified = meta.modified().ok();
    {
        let mut cache = FRAME_ALPHA_CACHE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(entry) = cache.get(&path.to_path_buf())
            && entry.len == len
            && entry.modified == modified
        {
            return AlphaLookup::Loaded(entry.clone());
        }
    }
    let Ok(dimensions) = imagesize::size(path) else {
        return AlphaLookup::Missing;
    };
    if dimensions.width > nanatype_skin::MAX_IMAGE_SIDE
        || dimensions.height > nanatype_skin::MAX_IMAGE_SIDE
    {
        return AlphaLookup::Oversized;
    }
    let Ok(decoded) = image::open(path) else {
        return AlphaLookup::Missing;
    };
    let rgba = decoded.to_rgba8();
    let (width, height) = (rgba.width(), rgba.height());
    let alpha: Arc<[u8]> = rgba.pixels().map(|p| p[3]).collect::<Vec<u8>>().into();
    let entry = CachedAlpha {
        len,
        modified,
        width,
        height,
        alpha,
    };
    FRAME_ALPHA_CACHE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(path.to_path_buf(), entry.clone());
    AlphaLookup::Loaded(entry)
}

fn frame_coverage(surface: &Surface, size: [u32; 2], scale: f32) -> Option<Vec<u8>> {
    let (frame, widths) = surface.frame.as_ref()?;
    let nana_ui_core::BackgroundImage::Url { url, .. } = &frame.source else {
        return None;
    };
    let path = crate::assets::file_path(url)?;
    let image = match load_frame_alpha(path.as_path()) {
        AlphaLookup::Loaded(img) => img,
        AlphaLookup::Oversized => return Some(vec![0; (size[0] * size[1]) as usize]),
        AlphaLookup::Missing => return None,
    };
    if image.width == 0 || image.height == 0 {
        return None;
    }
    let (iw, ih) = (image.width as f32, image.height as f32);
    let slices = [
        frame.slice[0].to_px(ih),
        frame.slice[1].to_px(iw),
        frame.slice[2].to_px(ih),
        frame.slice[3].to_px(iw),
    ];
    let axis = |value: f32, extent: f32, near: f32, far: f32, src: f32, snear: f32, sfar: f32| {
        let factor = (extent / (near + far).max(0.001)).min(1.0);
        let (near, far) = (near * factor, far * factor);
        if value < near {
            value / near.max(0.001) * snear
        } else if value >= extent - far {
            src - sfar + (value - (extent - far)) / far.max(0.001) * sfar
        } else {
            snear
                + (value - near) / (extent - near - far).max(0.001) * (src - snear - sfar).max(0.0)
        }
    };
    let xs: Vec<(u32, bool)> = (0..size[0])
        .map(|x| {
            let sx = axis(
                (x as f32 + 0.5) / scale,
                size[0] as f32 / scale,
                widths[3],
                widths[1],
                iw,
                slices[3],
                slices[1],
            );
            let center = sx >= slices[3] && sx < iw - slices[1];
            ((sx.floor() as u32).min(image.width - 1), center)
        })
        .collect();
    let ys: Vec<(u32, bool)> = (0..size[1])
        .map(|y| {
            let sy = axis(
                (y as f32 + 0.5) / scale,
                size[1] as f32 / scale,
                widths[0],
                widths[2],
                ih,
                slices[0],
                slices[2],
            );
            let center = sy >= slices[0] && sy < ih - slices[2];
            ((sy.floor() as u32).min(image.height - 1), center)
        })
        .collect();
    let mut out = vec![0; (size[0] * size[1]) as usize];
    for (y, &(sy, y_center)) in ys.iter().enumerate() {
        let src_row = &image.alpha[(sy * image.width) as usize..][..image.width as usize];
        let dst_row = &mut out[y * size[0] as usize..][..size[0] as usize];
        for (x, &(sx, x_center)) in xs.iter().enumerate() {
            if frame.fill || !(x_center && y_center) {
                dst_row[x] = src_row[sx as usize];
            }
        }
    }
    Some(out)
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
    let initial_shrink = ui.display.skin.with_untracked(|s| {
        s.dialogue.overflow.unwrapped() && !ui.display.vertical_text(ui.chrome)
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
        let [w, h] = ui.display.size.get();
        let shrink_width = ui.display.skin.with(|s| s.dialogue.overflow.unwrapped())
            && !super::dialogue::vertical_text(ui);
        let height = (!shrink_width && h > w && w > 0.)
            .then(|| LengthSpec::Px(ui.display.text_area_height.get().max(1.)));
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
            Some(nana_ui::runtime::SceneGpuNode::CustomPass(
                CustomPassNode::new(T::RENDERER, self.handle.resource(), 1),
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
    if preview && (!ui.chrome.shader_preview.get_untracked() || !ui.chrome.live_preview.get()) {
        return false;
    }
    if !super::materials::enabled(ui) || ui.chrome.reduced_motion.get_untracked() {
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
                item_ui.chrome.shader_preview == ui.chrome.shader_preview
            } else {
                item_ui.display.display == ui.display.display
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
    // The pass still carries the scissor of whatever was drawn before, such as
    // the picture of an avatar.
    pass.set_scissor(c.clip);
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

/// Dialogue highlight sweep effect folded into the unified effect layer.
///
/// Uses a cached R8 coverage mask and one in-pass draw under the dialogue text.
/// Only 48 uniform bytes change on an animated frame; the retained node and
/// mask stay put.
pub mod sweep {
    use std::collections::HashMap;
    use std::sync::{Arc, LazyLock, Mutex, Weak};

    use nana_ui::runtime::CustomPassNode;
    use nana_ui::runtime::view::{AnyView, IntoView, widget};
    use nana_ui::{
        DeviceGeneration, GpuTextureFormat, SceneGpuNode, SceneGpuPassContext,
        SceneGpuPrepareContext, SceneGpuRenderContext, SceneGpuRenderer, SceneGpuRendererRegistry,
        ScenePass, ScenePresentationProfile, wgpu,
    };
    use nanatype_skin::SweepSpec;

    use super::super::effect_uniforms::{Scales, Uniforms, f32_bytes, output_key};
    use super::super::surface::Surface;
    use super::{
        CustomGpuHandle, DeviceGenerations, FULLSCREEN_QUAD_WGSL, LruMap, Registry, coverage,
        create_premultiplied_pipeline, custom_gpu_view, draw_quad, linear, linear_sampler,
        pass_context, sampler_bgl_entry, texture_bgl_entry, uniform_bgl_entry, upload_gpu_texture,
    };

    pub use super::renderers;

    pub(in crate::ui) fn effective(spec: &SweepSpec) -> bool {
        spec.enabled && spec.intensity > 0.0 && spec.color.a > 0
    }

    pub fn animating(ui: super::super::Stage) -> bool {
        super::super::shader_effects::motion(ui)
            && !ui.display.display.with_untracked(|d| d.empty)
            && ui
                .display
                .skin
                .with_untracked(|s| effective(&s.dialogue.sweep))
    }

    const RENDERER: &str = "nanatype.dialogue-sweep";
    static MATERIALS: LazyLock<Registry<Material>> = LazyLock::new(Default::default);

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
        uniforms: Uniforms,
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
        scales: Scales,
    }
    impl Default for State {
        fn default() -> Self {
            Self {
                generations: DeviceGenerations::default(),
                pipelines: HashMap::new(),
                masks: LruMap::new(32),
                scales: Scales::default(),
            }
        }
    }
    #[derive(Debug, Default)]
    struct SweepRenderer {
        state: Mutex<State>,
    }
    static SHARED: LazyLock<Arc<SweepRenderer>> =
        LazyLock::new(|| Arc::new(SweepRenderer::default()));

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
                let wgsl = format!("{FULLSCREEN_QUAD_WGSL}\n{}", include_str!("sweep.wgsl"));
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
        fn preparation_version(&self, node: &CustomPassNode) -> Option<u64> {
            Some(node.revision)
        }
        fn content_version(&self, _: &CustomPassNode) -> Option<u64> {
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
                let scale =
                    state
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
                (crate::clock::frame_ms() as f64 / 1000.0 / f64::from(material.spec.period_s))
                    .fract() as f32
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
                output_key(&context, scale),
                upload.len(),
                None,
            );
            draw_quad(pass, &context, &prepared.pipeline, binding, &upload, None);
            true
        }
    }

    #[cfg(test)]
    mod tests {
        use super::super::coverage;
        use super::*;

        #[test]
        fn motif_coverage_uses_stroke_ink_and_wins_over_contour_and_polygon() {
            let mut surface = Surface {
                motif: Some(nanatype_template::MotifPreset::Orbit),
                contour: Some(nanatype_template::ContourPreset::Cloud),
                polygon: Some(vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]]),
                border: Some(super::super::super::surface::Border {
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
            let ui = super::super::super::Stage::new(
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
            use super::super::super::surface::nine_slice;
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
