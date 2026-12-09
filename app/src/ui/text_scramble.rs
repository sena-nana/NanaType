//! Character substitution over retained native text geometry. Only draw uniforms
//! change during an animation; shaping, wrapping and the document remain intact.
use super::Stage;
use super::effect_uniforms::{Uniforms, f32_bytes, output_key};
use super::effects::{
    CustomGpuHandle, LruMap, Outline, PlacementCache, Registry, capture_text_bounds,
    create_premultiplied_pipeline, draw_quad, linear, linear_sampler, overlay_scale_and_crop,
    parse_resource_id, pass_context, sampler_bgl_entry, text_effect_active, text_overlay_layer,
    texture_bgl_entry, track_text_animating, uniform_bgl_entry, upload_gpu_texture,
    wrap_text_overlay,
};
use nana_ui::runtime::view::{AnyView, NodeRef};
use nana_ui::runtime::{CustomRenderNode, StableNodeId, TextShaper, UiWorld};
use nana_ui::{
    DeviceGeneration, GpuTextureFormat, SceneGpuNode, SceneGpuPassContext, SceneGpuPrepareContext,
    SceneGpuRenderContext, SceneGpuRenderer, SceneGpuRendererRegistry, ScenePass,
    ScenePresentationProfile, wgpu,
};
use nana_ui_core::{
    MaterialProgram, MaterialRef, PresentationMask, PresentationMaskSpace, TextTransitions,
};
use nanatype_theme::ScrambleSpec;
use std::{
    collections::HashMap,
    sync::{Arc, LazyLock, Mutex, Weak},
    time::Duration,
};
use unicode_segmentation::UnicodeSegmentation;

const RENDERER: &str = "nanatype.text-scramble";
const ATLAS_CELL: [u32; 2] = [40, 64];
const ATLAS_COLUMNS: u32 = 16;
static LIVE: LazyLock<Registry<Scramble>> = LazyLock::new(Default::default);
static MONO_FONT: LazyLock<Mutex<Option<nana_text::font::FontData>>> =
    LazyLock::new(Default::default);

pub fn transitions(
    spec: &ScrambleSpec,
    exit: Option<(u64, u16)>,
    preview: bool,
) -> TextTransitions {
    // The native glyph appears only once substitution finishes, then briefly
    // brightens. Objects use the framework's regular reveal/retirement path.
    let source = format!(
        "fn material(i: MaterialInput) -> vec4<f32> {{ let lock = {}.; let age = i.progress * {}.; let flash = 1. + 0.22 * (1. - clamp((age-lock)/45.,0.,1.)); return vec4<f32>(i.color.rgb * flash, select(0.,1.,age >= lock)); }}",
        spec.entrance_ms,
        u32::from(spec.entrance_ms) + 45
    );
    let entrance = PresentationMask {
        material: MaterialRef::new(MaterialProgram::new(source)),
        space: PresentationMaskSpace::Local,
        start: Duration::ZERO,
        duration: Duration::from_millis(u64::from(spec.entrance_ms) + 45),
    };
    TextTransitions {
        entrance: Some(entrance),
        exit: exit.map(|exit| exit_mask(exit, preview, false)),
        freeze_reveal: exit.filter(|_| !preview).map(|_| Duration::ZERO),
        ..Default::default()
    }
}

/// A second retained text node paints only inline objects during retirement.
/// Its text has transparent paint but exactly the same shaping attributes.
pub fn objects_only(rich: &mut nana_ui_core::RichText) {
    let spans: Vec<_> = rich
        .spans()
        .iter()
        .map(|(range, style)| {
            let mut style = style.clone();
            style.paint = nana_ui_core::RichPaintStyle {
                color: Some(nana_ui_core::PaintColor::srgb([0.; 4])),
                shadows: Some(Arc::from([])),
                ..Default::default()
            };
            (range.clone(), style)
        })
        .collect();
    rich.set_span(
        0..rich.text().len(),
        nana_ui_core::RichSpanStyle::new().color(nana_ui_core::PaintColor::srgb([0.; 4])),
    );
    for (range, style) in spans {
        rich.set_span(range, style);
    }
}

pub fn object_exit(exit: (u64, u16), preview: bool) -> PresentationMask {
    exit_mask(exit, preview, true)
}

fn exit_mask((at, ms): (u64, u16), preview: bool, objects: bool) -> PresentationMask {
    let now = crate::clock::frame_ms();
    let (delay, elapsed) = if preview {
        (at.saturating_sub(now), 0)
    } else {
        (0, now.saturating_sub(at))
    };
    let alpha = match (objects, delay > 0) {
        (true, true) => "select(1.-i.progress,0.,i.progress<=0.)",
        (true, false) => "1.-i.progress",
        (false, true) => "select(0.,1.,i.progress<=0.)",
        (false, false) => "0.",
    };
    let source = format!(
        "fn material(i: MaterialInput) -> vec4<f32> {{ return vec4<f32>(i.color.rgb, {alpha}); }}"
    );
    PresentationMask {
        material: MaterialRef::new(MaterialProgram::new(source)),
        space: PresentationMaskSpace::Target,
        start: Duration::from_millis(delay.saturating_sub(1)),
        duration: Duration::from_millis(u64::from(ms).saturating_sub(elapsed)),
    }
}

fn monospace_font() -> Option<nana_text::font::FontData> {
    if let Some(cached) = MONO_FONT.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        return Some(cached.clone());
    }
    let engine = nana_ui::NanaTextShaper::default().text_engine()?;
    let mut engine = engine.lock().unwrap_or_else(|e| e.into_inner());
    // Resolve the platform's real monospace face through NanaText, including
    // its bundled fallback, rather than depending on a Windows font path.
    let query = nana_text::font::FontQuery {
        families: nana_text::font::FamilyList::parse_css("Consolas, Menlo, monospace"),
        ..Default::default()
    };
    let selected = engine.fonts_mut().select(&query);
    let data = selected.chain().find_map(|f| engine.fonts().face_data(f))?;
    *MONO_FONT.lock().unwrap_or_else(|e| e.into_inner()) = Some(data.clone());
    Some(data)
}

#[derive(Debug, Default)]
struct Geometry {
    revision: u64,
    /// Hash of the cells and atlas the revision was built from.
    key: Option<blake3::Hash>,
    cells: Vec<[f32; 8]>,
    atlas: Arc<Vec<u8>>,
    atlas_size: [u32; 2],
    origin: [f32; 2],
    size: [f32; 2],
}

struct Scramble {
    id: u64,
    ui: Stage,
    text: NodeRef,
    spec: ScrambleSpec,
    color: nanatype_model::Rgba8,
    born: u64,
    times: Vec<(usize, usize, Option<u64>, bool)>,
    seed: u32,
    exit: Option<(u64, u16)>,
    preview: bool,
    geometry: Mutex<Geometry>,
}

impl std::fmt::Debug for Scramble {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Scramble").field("id", &self.id).finish()
    }
}

impl Drop for Scramble {
    fn drop(&mut self) {
        LIVE.remove(self.id);
    }
}

impl Scramble {
    fn active(&self, now: u64) -> bool {
        text_effect_active(self.ui, self.preview, self.exit, now, || {
            self.times.iter().any(|(_, _, at, blank)| {
                !blank
                    && at.is_some_and(|t| {
                        t > 0 && now >= t && now < t + u64::from(self.spec.entrance_ms)
                    })
            })
        })
    }

    fn capture(&self, world: &UiWorld, layer: StableNodeId) {
        let Some((layout, origin, size)) = capture_text_bounds(world, self.text, layer) else {
            return;
        };
        let Some(data) = monospace_font() else {
            return;
        };
        let Some((atlas, atlas_size)) =
            cached_atlas(data.bytes(), data.index(), &self.spec.alphabet)
        else {
            return;
        };

        // Each grapheme owns one slot, even if shaping produces multiple glyphs
        // (combining marks, variation selectors, ZWJ emoji).
        let mut slots: HashMap<usize, [f32; 4]> = HashMap::new();
        let vertical = layout.is_vertical();
        let physical_w = layout.physical_size().0;
        for line in &layout.lines {
            let centre = layout.physical_x_of_block(line.metrics.baseline_y_px, physical_w);
            for run in layout.line_runs(line) {
                if run.is_object() {
                    continue;
                }
                let mut pen = run.origin_x_px;
                for glyph in &run.glyphs {
                    let byte = glyph.cluster as usize;
                    if let Some(index) = self
                        .times
                        .partition_point(|(start, _, _, _)| *start <= byte)
                        .checked_sub(1)
                        && let (_, end, at, blank) = &self.times[index]
                        && byte < *end
                        && !blank
                        && at.is_some_and(|t| self.exit.is_none_or(|(end, _)| t <= end))
                    {
                        let rect = if vertical {
                            [
                                centre - run.font_size_px * 0.5,
                                pen,
                                run.font_size_px,
                                glyph.advance_px.max(1.),
                            ]
                        } else {
                            [
                                pen,
                                line.metrics.baseline_y_px - run.font_size_px * 0.82,
                                glyph.advance_px.max(1.),
                                run.font_size_px,
                            ]
                        };
                        slots
                            .entry(index)
                            .and_modify(|r| {
                                let right = (r[0] + r[2]).max(rect[0] + rect[2]);
                                let bottom = (r[1] + r[3]).max(rect[1] + rect[3]);
                                r[0] = r[0].min(rect[0]);
                                r[1] = r[1].min(rect[1]);
                                r[2] = right - r[0];
                                r[3] = bottom - r[1];
                            })
                            .or_insert(rect);
                    }
                    pen += glyph.advance_px;
                }
            }
        }
        let mut slots: Vec<_> = slots.into_iter().collect();
        slots.sort_unstable_by_key(|(i, _)| *i);
        let ranks = permutation(slots.len(), self.seed);
        let total = slots.len().max(1) as f32;
        let mut cells = Vec::with_capacity(slots.len());
        for ((index, rect), rank) in slots.into_iter().zip(ranks) {
            let at = self.times[index].2.unwrap_or(0);
            let at = if at == 0 {
                -1.
            } else {
                at.saturating_sub(self.born) as f32
            };
            let fitted = fit_cell(rect);
            cells.push([
                fitted[0],
                fitted[1],
                fitted[2],
                fitted[3],
                at,
                rank as f32,
                total,
                index as f32,
            ]);
        }
        // An identical re-projection keeps the revision and the GPU upload.
        let mut hash = blake3::Hasher::new();
        for v in origin.iter().chain(&size).chain(cells.iter().flatten()) {
            hash.update(&v.to_bits().to_le_bytes());
        }
        hash.update(&(Arc::as_ptr(&atlas) as usize).to_le_bytes());
        let key = hash.finalize();
        let mut geometry = self.geometry.lock().unwrap_or_else(|e| e.into_inner());
        if geometry.key == Some(key) {
            return;
        }
        geometry.key = Some(key);
        geometry.origin = origin;
        geometry.size = size;
        geometry.cells = cells;
        geometry.atlas = atlas;
        geometry.atlas_size = atlas_size;
        geometry.revision += 1;
    }
}

type Atlas = (Arc<Vec<u8>>, [u32; 2]);

type AtlasKey = (usize, u32, String);
type AtlasCache = Mutex<LruMap<AtlasKey, Atlas>>;

/// The atlas depends only on the face and alphabet; rasterize it once (1-byte R8).
fn cached_atlas(bytes: &[u8], index: u32, alphabet: &str) -> Option<Atlas> {
    static CACHE: LazyLock<AtlasCache> = LazyLock::new(|| Mutex::new(LruMap::new(8)));
    let key = (bytes.as_ptr() as usize, index, alphabet.to_owned());
    {
        let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(atlas) = cache.get(&key) {
            return Some(atlas.clone());
        }
    }
    let face = ttf_parser::Face::parse(bytes, index).ok()?;
    let (pixels, size) = atlas(&face, alphabet);
    let entry = (Arc::new(pixels), size);
    CACHE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(key, entry.clone());
    Some(entry)
}

// Fit the complete atlas cell uniformly into the retained grapheme advance.
// Narrow letters and punctuation reduce both dimensions instead of squeezing
// a full-height glyph into a sliver. No text layout metrics are modified.
fn fit_cell(slot: [f32; 4]) -> [f32; 4] {
    let scale = (slot[2] / ATLAS_CELL[0] as f32).min(slot[3] / ATLAS_CELL[1] as f32);
    let width = ATLAS_CELL[0] as f32 * scale;
    let height = ATLAS_CELL[1] as f32 * scale;
    [
        slot[0] + (slot[2] - width) * 0.5,
        slot[1] + (slot[3] - height) * 0.5,
        width,
        height,
    ]
}

fn hash(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846ca68b);
    x ^ (x >> 16)
}

fn permutation(n: usize, mut seed: u32) -> Vec<usize> {
    let mut order: Vec<_> = (0..n).collect();
    for i in (1..n).rev() {
        seed = hash(seed.wrapping_add(i as u32));
        order.swap(i, seed as usize % (i + 1));
    }
    let mut ranks = vec![0; n];
    for (rank, index) in order.into_iter().enumerate() {
        ranks[index] = rank;
    }
    ranks
}

fn atlas(face: &ttf_parser::Face<'_>, alphabet: &str) -> (Vec<u8>, [u32; 2]) {
    let rows = (alphabet.len() as u32).div_ceil(ATLAS_COLUMNS).max(1);
    let size = [ATLAS_CELL[0] * ATLAS_COLUMNS, ATLAS_CELL[1] * rows];
    let mut pixmap = tiny_skia::Pixmap::new(size[0], size[1]).unwrap();
    let mut paint = tiny_skia::Paint::default();
    paint.set_color_rgba8(255, 255, 255, 255);
    let em_scale = ATLAS_CELL[1] as f32 / f32::from(face.units_per_em());
    for (i, ch) in alphabet.chars().enumerate() {
        let Some(id) = face.glyph_index(ch) else {
            continue;
        };
        let mut outline = Outline(tiny_skia::PathBuilder::new());
        let Some(bounds) = face.outline_glyph(id, &mut outline) else {
            continue;
        };
        let Some(path) = outline.0.finish() else {
            continue;
        };
        // Ink bounds can overhang the advance or the assumed baseline on a
        // fallback face. Keep every outline inside its own cell, with a filter
        // gutter on all sides so adjacent atlas entries cannot cut or bleed.
        let ink_width = f32::from(bounds.x_max) - f32::from(bounds.x_min);
        let ink_height = f32::from(bounds.y_max) - f32::from(bounds.y_min);
        let scale = em_scale
            .min((ATLAS_CELL[0] as f32 - 4.) / ink_width.max(1.))
            .min((ATLAS_CELL[1] as f32 - 4.) / ink_height.max(1.));
        let x = (i as u32 % ATLAS_COLUMNS * ATLAS_CELL[0]) as f32
            + (ATLAS_CELL[0] as f32 - ink_width * scale) * 0.5
            - f32::from(bounds.x_min) * scale;
        let y = (i as u32 / ATLAS_COLUMNS * ATLAS_CELL[1]) as f32
            + (ATLAS_CELL[1] as f32 - ink_height * scale) * 0.5
            + f32::from(bounds.y_max) * scale;
        pixmap.fill_path(
            &path,
            &paint,
            tiny_skia::FillRule::Winding,
            tiny_skia::Transform::from_row(scale, 0., 0., -scale, x, y),
            None,
        );
    }
    let r8: Vec<u8> = pixmap
        .data()
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| p[3])
        .collect();
    (r8, size)
}

impl CustomGpuHandle for Scramble {
    const RENDERER: &'static str = RENDERER;
    fn id(&self) -> u64 {
        self.id
    }
    fn resource(&self) -> String {
        format!("{RENDERER}:{}", self.id)
    }
    fn on_project(&self, world: &UiWorld, id: StableNodeId) {
        self.capture(world, id);
    }
}

pub fn wrap(
    ui: Stage,
    text: AnyView,
    objects: Option<AnyView>,
    node: NodeRef,
    spec: ScrambleSpec,
    color: nanatype_model::Rgba8,
    schedule: super::text_light::TextSchedule<'_>,
) -> AnyView {
    let super::text_light::TextSchedule {
        at_ms,
        value,
        exit,
        preview,
    } = schedule;
    let now = crate::clock::frame_ms();
    let text = if exit.is_none_or(|(at, _)| now < at) {
        let lock_times: Vec<_> = at_ms
            .iter()
            .map(|t| {
                t.map(|t| {
                    if t == 0 {
                        0
                    } else {
                        t + u64::from(spec.entrance_ms)
                    }
                })
            })
            .collect();
        super::text_light::wrap(
            ui,
            text,
            node,
            nanatype_theme::TextLightSpec {
                color,
                intensity: 0.22,
                radius: 1.,
            },
            super::text_light::TextSchedule {
                at_ms: &lock_times,
                value,
                exit: None,
                preview,
            },
            45,
        )
    } else {
        text
    };
    let id = LIVE.next_id();
    let mut hasher = blake3::Hasher::new();
    hasher.update(value.as_bytes());
    if !preview {
        let display = ui.display.get_untracked();
        hasher.update(
            &display
                .line
                .map_or(display.revision, |id| id.0)
                .to_le_bytes(),
        );
    }
    let seed = u32::from_le_bytes(hasher.finalize().as_bytes()[..4].try_into().unwrap());
    let scramble = Arc::new(Scramble {
        id,
        ui,
        text: node,
        spec,
        color,
        // Keep GPU times close to zero even after days of mirror editing.
        born: now.saturating_sub(2000),
        times: value
            .grapheme_indices(true)
            .zip(at_ms.iter().copied())
            .map(|((byte, g), at)| {
                (
                    byte,
                    byte + g.len(),
                    at,
                    g.chars().all(char::is_whitespace) || g == "\u{fffc}",
                )
            })
            .collect(),
        seed,
        exit,
        preview,
        geometry: Mutex::new(Geometry::default()),
    });
    LIVE.insert(id, &scramble);
    let layer = text_overlay_layer(scramble, 0.);
    wrap_text_overlay(ui, text, objects, layer)
}

pub fn animating(ui: Stage, now: u64) -> bool {
    track_animating(ui, now, false)
}

pub fn preview_animating(ui: Stage, now: u64) -> bool {
    track_animating(ui, now, true)
}

fn track_animating(ui: Stage, now: u64, preview: bool) -> bool {
    track_text_animating(
        &LIVE,
        ui,
        now,
        preview,
        |s| (s.preview, s.ui),
        Scramble::active,
    )
}

pub fn register(registry: &mut SceneGpuRendererRegistry) {
    registry.insert(RENDERER, SHARED.clone());
}

pub fn collect_garbage() {
    let mut state = SHARED.state.lock().unwrap_or_else(|e| e.into_inner());
    state.prepared.retain(|_, p| p.scramble.strong_count() > 0);
    state.placements.retain_live(&LIVE);
}

pub fn cache_counts() -> (usize, usize) {
    let state = SHARED.state.lock().unwrap_or_else(|e| e.into_inner());
    (
        state.prepared.len(),
        state.prepared.values().map(|p| p.bytes).sum(),
    )
}

type PipelineKey = (DeviceGeneration, GpuTextureFormat, ScenePresentationProfile);
type PreparedKey = (PipelineKey, u64, u64);

#[derive(Debug)]
struct Pipeline {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
}

#[derive(Debug)]
struct Prepared {
    scramble: Weak<Scramble>,
    uniforms: Uniforms,
    layout: wgpu::BindGroupLayout,
    atlas: wgpu::TextureView,
    sampler: wgpu::Sampler,
    pipeline: wgpu::RenderPipeline,
    instances: wgpu::Buffer,
    count: u32,
    bytes: usize,
}

#[derive(Debug)]
struct State {
    pipelines: LruMap<PipelineKey, Pipeline>,
    prepared: LruMap<PreparedKey, Prepared>,
    placements: PlacementCache,
}

impl Default for State {
    fn default() -> Self {
        Self {
            pipelines: LruMap::new(16),
            prepared: LruMap::new(32),
            placements: PlacementCache::default(),
        }
    }
}

#[derive(Debug, Default)]
struct Renderer {
    state: Mutex<State>,
}

static SHARED: LazyLock<Arc<Renderer>> = LazyLock::new(|| Arc::new(Renderer::default()));

impl State {
    fn prepare_cells(
        &mut self,
        scramble: &Arc<Scramble>,
        c: &SceneGpuPassContext<'_>,
    ) -> Option<&mut Prepared> {
        use wgpu::util::DeviceExt;
        let geometry = scramble.geometry.lock().unwrap_or_else(|e| e.into_inner());
        if geometry.cells.is_empty() || geometry.atlas.is_empty() {
            return None;
        }
        let pk = (c.gpu.generation(), c.target_format, c.presentation);
        let key = (pk, scramble.id, geometry.revision);
        if self.prepared.contains_key(&key) {
            return self.prepared.get_mut(&key);
        }
        self.prepared.retain(|_, p| p.scramble.strong_count() > 0);
        let instance_bytes = geometry.cells.len() * 32;
        let needed_bytes = instance_bytes + geometry.atlas.len();
        while self.prepared.len() >= 32
            || self.prepared.values().map(|p| p.bytes).sum::<usize>() + needed_bytes
                > 32 * 1024 * 1024
        {
            if self.prepared.evict_oldest().is_none() {
                break;
            }
        }
        let device = c.gpu.wgpu().device();
        if !self.pipelines.contains_key(&pk) {
            let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some(RENDERER),
                entries: &[
                    uniform_bgl_entry(0, wgpu::ShaderStages::VERTEX_FRAGMENT, None),
                    texture_bgl_entry(1, true),
                    sampler_bgl_entry(2, true),
                ],
            });
            let wgsl = format!(
                "{}\n{}",
                super::effects::FULLSCREEN_QUAD_WGSL,
                include_str!("text_scramble.wgsl")
            );
            let attributes = wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4];
            let buffers = [Some(wgpu::VertexBufferLayout {
                array_stride: 32,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &attributes,
            })];
            let pipeline = create_premultiplied_pipeline(
                device,
                RENDERER,
                &layout,
                &wgsl,
                "vertex_main",
                "fragment_main",
                &buffers,
                c.target_format.wgpu(),
            );
            self.pipelines.insert(pk, Pipeline { pipeline, layout });
        }
        let pipeline = self.pipelines.get(&pk)?;
        let atlas = upload_gpu_texture(
            c.gpu,
            "scramble monospace atlas",
            geometry.atlas_size,
            GpuTextureFormat::R8_UNORM,
            &geometry.atlas,
            geometry.atlas_size[0],
        )?;
        let data: Vec<u8> = geometry
            .cells
            .iter()
            .flatten()
            .flat_map(|v| v.to_ne_bytes())
            .collect();
        let instances = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("retained scramble slots"),
            contents: &data,
            usage: wgpu::BufferUsages::VERTEX,
        });
        let bytes = data.len() + geometry.atlas.len();
        if let Some(work) = c.gpu_work {
            work.record_upload(bytes);
            work.record_realloc();
        }
        let sampler = linear_sampler(device, RENDERER);
        self.prepared.insert(
            key,
            Prepared {
                scramble: Arc::downgrade(scramble),
                uniforms: Default::default(),
                layout: pipeline.layout.clone(),
                atlas,
                sampler,
                pipeline: pipeline.pipeline.clone(),
                instances,
                count: geometry.cells.len() as u32,
                bytes,
            },
        );
        self.prepared.get_mut(&key)
    }
}

fn material(node: &SceneGpuNode) -> Option<Arc<Scramble>> {
    LIVE.get(parse_resource_id(&node.custom.resource, RENDERER)?)
}

impl SceneGpuRenderer for Renderer {
    fn preparation_version(&self, node: &CustomRenderNode) -> Option<u64> {
        Some(node.revision)
    }
    fn content_version(&self, _: &CustomRenderNode) -> Option<u64> {
        None
    }
    fn prepare(&self, node: &SceneGpuNode, c: SceneGpuPrepareContext<'_>) {
        if let Some(s) = material(node) {
            self.state
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .placements
                .record(s.id, &c);
        }
    }
    fn render(&self, node: &SceneGpuNode, mut c: SceneGpuRenderContext<'_>) {
        let pc = pass_context(&c);
        c.with_pass(RENDERER, |pass| {
            self.draw_in_pass(node, pass, pc);
        });
    }
    fn draw_in_pass(
        &self,
        node: &SceneGpuNode,
        pass: &mut ScenePass<'_, '_>,
        c: SceneGpuPassContext<'_>,
    ) -> bool {
        let Some(s) = material(node) else {
            return true;
        };
        let now = crate::clock::frame_ms();
        if !s.active(now) || c.bounds.width == 0 || c.bounds.height == 0 {
            return true;
        }
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let (dpi, position, extent) = state.placements.get(s.id, &c, 1.);
        let (origin, size) = {
            let g = s.geometry.lock().unwrap_or_else(|e| e.into_inner());
            (g.origin, g.size)
        };
        let Some((scale, crop)) = overlay_scale_and_crop(&c, dpi, position, extent, size) else {
            return true;
        };
        let Some(p) = state.prepare_cells(&s, &c) else {
            return true;
        };
        let exit = s
            .exit
            .filter(|(at, _)| now >= *at)
            .map_or(-1., |(at, _)| now.saturating_sub(at) as f32);
        let values = [
            c.dest_size[0] as f32,
            c.dest_size[1] as f32,
            c.bounds.x as f32,
            c.bounds.y as f32,
            c.bounds.width as f32,
            c.bounds.height as f32,
            scale,
            node.opacity,
            linear(s.color.r),
            linear(s.color.g),
            linear(s.color.b),
            f32::from(s.color.a) / 255.,
            now.saturating_sub(s.born) as f32,
            f32::from(s.spec.entrance_ms),
            exit,
            f32::from(s.spec.interval_ms),
            origin[0],
            origin[1],
            crop[0],
            crop[1],
            f32::from(s.spec.exit_hold_ms),
            f32::from(s.exit.map_or(s.spec.exit_ms, |(_, ms)| ms)),
            s.spec.alphabet.len() as f32,
            (s.seed & 0xffff) as f32,
        ];
        let upload: [u8; 96] = f32_bytes(&values);
        let binding = p.uniforms.binding(
            c.gpu,
            &p.layout,
            std::slice::from_ref(&p.atlas),
            &p.sampler,
            output_key(&c, scale),
            upload.len(),
            None,
        );
        draw_quad(
            pass,
            &c,
            &p.pipeline,
            binding,
            &upload,
            Some((&p.instances, p.count)),
        );
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn narrow_slots_preserve_the_complete_cells_aspect_ratio() {
        for (width, height) in [(1., 28.), (6., 28.), (14., 28.), (28., 28.), (28., 6.)] {
            let slot = [17., 31., width, height];
            let cell = fit_cell(slot);
            assert!(cell[0] >= slot[0] && cell[1] >= slot[1]);
            assert!(cell[0] + cell[2] <= slot[0] + width + 0.0001);
            assert!(cell[1] + cell[3] <= slot[1] + height + 0.0001);
            assert!((cell[2] / 40. - cell[3] / 64.).abs() < 0.0001);
            assert!((cell[0] + cell[2] * 0.5 - (slot[0] + width * 0.5)).abs() < 0.0001);
            assert!((cell[1] + cell[3] * 0.5 - (slot[1] + height * 0.5)).abs() < 0.0001);
        }
    }

    #[test]
    fn atlas_ink_stays_inside_every_cell_with_a_filter_gutter() {
        let shaper = nana_ui::NanaTextShaper::default();
        let engine = shaper.text_engine().unwrap();
        let mut engine = engine.lock().unwrap();
        let query = nana_text::font::FontQuery {
            families: nana_text::font::FamilyList::parse_css("Consolas, Menlo, monospace"),
            ..Default::default()
        };
        let selected = engine.fonts_mut().select(&query);
        let data = selected
            .chain()
            .find_map(|font| engine.fonts().face_data(font))
            .unwrap();
        let face = ttf_parser::Face::parse(data.bytes(), data.index()).unwrap();
        let alphabet = ScrambleSpec::default().alphabet;
        let (r8, size) = atlas(&face, &alphabet);
        for (i, ch) in alphabet.chars().enumerate() {
            let mut covered = false;
            for y in 0..64 {
                for x in 0..40 {
                    let at = ((i as u32 / 16 * 64 + y) * size[0] + i as u32 % 16 * 40 + x) as usize;
                    let alpha = r8[at];
                    covered |= alpha > 0;
                    if x == 0 || x == 39 || y == 0 || y == 63 {
                        assert_eq!(alpha, 0, "{ch}: ink touches the atlas cell edge");
                    }
                }
            }
            assert!(covered, "{ch}: replacement glyph is missing");
        }
    }

    #[test]
    fn disappearance_is_a_reproducible_permutation() {
        for n in [0, 1, 2, 17, 300, 10000] {
            let ranks = permutation(n, 12345);
            assert_eq!(ranks, permutation(n, 12345));
            let mut sorted = ranks.clone();
            sorted.sort_unstable();
            assert_eq!(sorted, (0..n).collect::<Vec<_>>());
            if n > 2 {
                assert_ne!(ranks, sorted);
            }
        }
    }
}
