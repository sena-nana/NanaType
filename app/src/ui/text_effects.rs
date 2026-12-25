//! Unified retained text-shader effects (glyph light & character scramble).
//!
//! Both effects share one [`TextEffect`] handle, one `on_project` layout capture,
//! one [`CustomGpuView`](super::effects::CustomGpuView) overlay, one
//! [`SceneGpuRenderer`], and `shader_guard` crash protection keyed by each
//! dedicated WGSL lane's BLAKE3 source hash.
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex, OnceLock, Weak};
use std::time::{Duration, Instant};

use nana_ui::runtime::view::{AnyView, NodeRef};
use nana_ui::runtime::{CustomPassNode, StableNodeId, TextShaper, UiWorld};
use nana_ui::{
    DeviceGeneration, GpuTextureFormat, SceneGpuNode, SceneGpuPassContext, SceneGpuPrepareContext,
    SceneGpuRenderContext, SceneGpuRenderer, SceneGpuRendererRegistry, ScenePass,
    ScenePresentationProfile, wgpu,
};
use nana_ui_core::{
    MaterialProgram, MaterialRef, PresentationMask, PresentationMaskSpace, TextTransitions,
};
use nanatype_skin::{ScrambleSpec, TextLightSpec};
use unicode_segmentation::UnicodeSegmentation;

use super::Stage;
use super::effect_uniforms::{Uniforms, f32_bytes, output_key};
use super::effects::{
    CustomGpuHandle, DeviceGenerations, FULLSCREEN_QUAD_WGSL, LruMap, Outline, PlacementCache,
    Registry, capture_text_bounds, compiler_pool, create_premultiplied_pipeline, draw_quad, linear,
    linear_sampler, overlay_scale_and_crop, parse_resource_id, pass_context, sampler_bgl_entry,
    text_effect_active, text_overlay_layer, texture_bgl_entry, track_text_animating,
    uniform_bgl_entry, upload_gpu_texture, walk_shaped_glyphs, wrap_text_overlay,
};
use super::shader_guard;

const RENDERER: &str = "nanatype.text-effect";
const HIDDEN: u32 = 0xff_ffff;
const ATLAS_CELL: [u32; 2] = [40, 64];
const ATLAS_COLUMNS: u32 = 16;
/// Light masks kept at once: a window of components lights a dozen short texts
/// together, old and new. Their total size has its own limit.
const MASKS: usize = 48;

static LIVE: LazyLock<Registry<TextEffect>> = LazyLock::new(Default::default);
static OFF_THREAD: AtomicBool = AtomicBool::new(false);
static MONO_FONT: LazyLock<Mutex<Option<nana_text::font::FontData>>> =
    LazyLock::new(Default::default);

/// Timing and source shared by retained text effects.
pub struct TextSchedule<'a> {
    pub at_ms: &'a [Option<u64>],
    pub value: &'a str,
    pub exit: Option<(u64, u16)>,
    pub preview: bool,
}

/// Dedicated WGSL shader lane inside the unified text-effect renderer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WgslLane {
    Light,
    Scramble,
}

impl WgslLane {
    /// Complete WGSL source for this lane (shared quad vertex helper + lane shader).
    pub(crate) fn wgsl(self) -> &'static str {
        match self {
            Self::Light => {
                static WGSL: LazyLock<String> = LazyLock::new(|| {
                    format!(
                        "{FULLSCREEN_QUAD_WGSL}\n{}",
                        include_str!("text_light.wgsl")
                    )
                });
                &WGSL
            }
            Self::Scramble => {
                static WGSL: LazyLock<String> = LazyLock::new(|| {
                    format!(
                        "{FULLSCREEN_QUAD_WGSL}\n{}",
                        include_str!("text_scramble.wgsl")
                    )
                });
                &WGSL
            }
        }
    }

    /// BLAKE3 hex hash of this lane's complete WGSL source, used as its
    /// `shader_guard` identity.
    pub fn shader_hash(self) -> &'static str {
        match self {
            Self::Light => {
                static HASH: LazyLock<String> = LazyLock::new(|| {
                    blake3::hash(WgslLane::Light.wgsl().as_bytes())
                        .to_hex()
                        .to_string()
                });
                &HASH
            }
            Self::Scramble => {
                static HASH: LazyLock<String> = LazyLock::new(|| {
                    blake3::hash(WgslLane::Scramble.wgsl().as_bytes())
                        .to_hex()
                        .to_string()
                });
                &HASH
            }
        }
    }
}

#[derive(Debug, Default)]
struct LightGeometry {
    revision: u64,
    /// Hash of what the paths were built from; an identical re-projection
    /// keeps the revision, and with it the rasterized masks.
    key: Option<blake3::Hash>,
    paths: Arc<[(tiny_skia::Path, u32)]>,
    origin: [f32; 2],
    size: [f32; 2],
}

struct LightState {
    spec: TextLightSpec,
    born: u64,
    times: Vec<(usize, Option<u64>)>,
    entrance_ms: u16,
    exit: Option<(u64, u16)>,
    geometry: Mutex<LightGeometry>,
}

impl LightState {
    fn new(spec: TextLightSpec, schedule: &TextSchedule<'_>, entrance_ms: u16) -> Self {
        let frame = crate::clock::frame_ms();
        Self {
            spec,
            born: schedule
                .at_ms
                .iter()
                .flatten()
                .copied()
                .filter(|t| *t > 0)
                .min()
                .unwrap_or(frame)
                .min(frame),
            times: super::overflow::glyphs(schedule.value, schedule.at_ms)
                .into_iter()
                .map(|g| (g.byte, g.at))
                .collect(),
            entrance_ms,
            exit: schedule.exit,
            geometry: Mutex::new(LightGeometry::default()),
        }
    }

    fn active(&self, ui: Stage, preview: bool, now: u64) -> bool {
        if shader_guard::is_blocked(WgslLane::Light.shader_hash()) {
            return false;
        }
        text_effect_active(ui, preview, self.exit, now, || {
            self.times.iter().any(|(_, at)| {
                at.is_some_and(|t| t > 0 && now >= t && now < t + u64::from(self.entrance_ms))
            })
        })
    }

    fn time(&self, byte: usize) -> u32 {
        let end = self.times.partition_point(|(b, _)| *b <= byte);
        let at = end.checked_sub(1).and_then(|i| self.times[i].1);
        match at {
            None => HIDDEN,
            Some(0) => 0,
            Some(at) => (at.saturating_sub(self.born) + 1).min(u64::from(HIDDEN - 1)) as u32,
        }
    }
}

#[derive(Debug, Default)]
struct ScrambleGeometry {
    revision: u64,
    /// Hash of the cells and atlas the revision was built from.
    key: Option<blake3::Hash>,
    cells: Vec<[f32; 8]>,
    atlas: Arc<Vec<u8>>,
    atlas_size: [u32; 2],
    origin: [f32; 2],
    size: [f32; 2],
}

struct ScrambleState {
    spec: ScrambleSpec,
    color: nanatype_model::Rgba8,
    born: u64,
    times: Vec<(usize, usize, Option<u64>, bool)>,
    seed: u32,
    exit: Option<(u64, u16)>,
    geometry: Mutex<ScrambleGeometry>,
}

impl ScrambleState {
    fn new(
        ui: Stage,
        spec: ScrambleSpec,
        color: nanatype_model::Rgba8,
        schedule: &TextSchedule<'_>,
        now: u64,
    ) -> Self {
        let mut hasher = blake3::Hasher::new();
        hasher.update(schedule.value.as_bytes());
        if !schedule.preview {
            let display = ui.display.display.get_untracked();
            hasher.update(
                &display
                    .line
                    .map_or(display.revision, |id| id.0)
                    .to_le_bytes(),
            );
        }
        let seed = u32::from_le_bytes(hasher.finalize().as_bytes()[..4].try_into().unwrap());
        Self {
            spec,
            color,
            // Keep GPU times close to zero even after days of mirror editing.
            born: now.saturating_sub(2000),
            times: schedule
                .value
                .grapheme_indices(true)
                .zip(schedule.at_ms.iter().copied())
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
            exit: schedule.exit,
            geometry: Mutex::new(ScrambleGeometry::default()),
        }
    }

    fn active(&self, ui: Stage, preview: bool, now: u64) -> bool {
        if shader_guard::is_blocked(WgslLane::Scramble.shader_hash()) {
            return false;
        }
        text_effect_active(ui, preview, self.exit, now, || {
            self.times.iter().any(|(_, _, at, blank)| {
                !blank
                    && at.is_some_and(|t| {
                        t > 0 && now >= t && now < t + u64::from(self.spec.entrance_ms)
                    })
            })
        })
    }
}

struct TextEffect {
    id: u64,
    ui: Stage,
    text: NodeRef,
    preview: bool,
    /// Attached to a template's text rather than to a dialogue line.
    component: bool,
    light: Option<LightState>,
    scramble: Option<ScrambleState>,
}

impl std::fmt::Debug for TextEffect {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TextEffect")
            .field("id", &self.id)
            .field("light", &self.light.is_some())
            .field("scramble", &self.scramble.is_some())
            .finish()
    }
}

impl Drop for TextEffect {
    fn drop(&mut self) {
        LIVE.remove(self.id);
    }
}

impl CustomGpuHandle for TextEffect {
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

impl TextEffect {
    /// Single `on_project` capture walking shaped glyphs once for any active
    /// light and/or scramble lane attached to this text node.
    fn capture(&self, world: &UiWorld, layer: StableNodeId) {
        let Some((layout, origin, size)) = capture_text_bounds(world, self.text, layer) else {
            return;
        };

        let engine_arc = if self.light.is_some() {
            nana_ui::NanaTextShaper::default().text_engine()
        } else {
            None
        };
        let scramble_atlas = self.scramble.as_ref().and_then(|s| {
            let data = monospace_font()?;
            cached_atlas(data.bytes(), data.index(), &s.spec.alphabet)
        });

        let mut light_faces = Vec::new();
        let mut light_face_data = Vec::new();
        let mut light_placed: Vec<Placed> = Vec::new();
        let mut scramble_slots: HashMap<usize, [f32; 4]> = HashMap::new();

        {
            let engine = engine_arc
                .as_ref()
                .map(|arc| arc.lock().unwrap_or_else(|e| e.into_inner()));
            walk_shaped_glyphs(&layout, |g| {
                if let (Some(light), Some(engine)) = (&self.light, engine.as_deref()) {
                    let entry = if let Some(&(_, font, scale)) =
                        light_faces.iter().find(|&&(id, _, _)| id == g.run.font)
                    {
                        Some((font, scale))
                    } else if let Some(data) = engine.fonts().face_data(g.run.font)
                        && let Ok(face) = ttf_parser::Face::parse(data.bytes(), data.index())
                    {
                        let font = light_face_data.len();
                        let unit_scale = 1.0 / f32::from(face.units_per_em());
                        light_face_data.push(data);
                        light_faces.push((g.run.font, font, unit_scale));
                        Some((font, unit_scale))
                    } else {
                        None
                    };
                    let at = light.time(g.glyph.cluster as usize);
                    // What a component's old and new text share does not scatter.
                    let stays = self.component && light.exit.is_some() && at == HIDDEN;
                    if let Some((font, base_scale)) = entry
                        && !stays
                    {
                        let scale = g.run.font_size_px * base_scale;
                        light_placed.push(Placed {
                            font,
                            glyph: g.glyph.glyph_id as u16,
                            transform: g.transform(scale),
                            at,
                        });
                    }
                }

                if let Some(scramble) = &self.scramble
                    && scramble_atlas.is_some()
                {
                    let byte = g.glyph.cluster as usize;
                    if let Some(index) = scramble
                        .times
                        .partition_point(|(start, _, _, _)| *start <= byte)
                        .checked_sub(1)
                        && let (_, end, at, blank) = &scramble.times[index]
                        && byte < *end
                        && !blank
                        && at.is_some_and(|t| scramble.exit.is_none_or(|(end, _)| t <= end))
                    {
                        let rect = if g.vertical {
                            [
                                g.centre - g.run.font_size_px * 0.5,
                                g.pen,
                                g.run.font_size_px,
                                g.glyph.advance_px.max(1.),
                            ]
                        } else {
                            [
                                g.pen,
                                g.line.metrics.baseline_y_px - g.run.font_size_px * 0.82,
                                g.glyph.advance_px.max(1.),
                                g.run.font_size_px,
                            ]
                        };
                        scramble_slots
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
                }
            });

            // Ruby follows its base unit's reveal clock for light overlays.
            if let (Some(light), Some(engine)) = (&self.light, engine.as_deref()) {
                for ruby in &layout.rubies {
                    for run in &ruby.runs {
                        let Some(data) = engine.fonts().face_data(run.font) else {
                            continue;
                        };
                        let Ok(face) = ttf_parser::Face::parse(data.bytes(), data.index()) else {
                            continue;
                        };
                        let scale = run.font_size_px / f32::from(face.units_per_em());
                        light_face_data.push(data.clone());
                        let font = light_face_data.len() - 1;
                        for (pen, glyph) in run.glyph_cells() {
                            light_placed.push(Placed {
                                font,
                                glyph: glyph.glyph_id as u16,
                                transform: tiny_skia::Transform::from_row(
                                    scale,
                                    0.,
                                    0.,
                                    -scale,
                                    pen + glyph.offset_x_px,
                                    ruby.baseline_y_px - glyph.offset_y_px,
                                ),
                                at: light.time(ruby.range.start),
                            });
                        }
                    }
                }
            }
        }

        if let Some(light) = &self.light
            && engine_arc.is_some()
        {
            let faces: Vec<_> = light_face_data
                .iter()
                .map(|d| (d.bytes(), d.index()))
                .collect();
            let key = placement_key(origin, size, &faces, &light_placed);
            let mut geometry = light.geometry.lock().unwrap_or_else(|e| e.into_inner());
            if geometry.key != Some(key) {
                geometry.key = Some(key);
                geometry.origin = origin;
                geometry.size = size;
                geometry.paths = outline_all(&faces, &light_placed).into();
                geometry.revision += 1;
            }
        }

        if let (Some(scramble), Some((atlas, atlas_size))) = (&self.scramble, scramble_atlas) {
            let mut slots: Vec<_> = scramble_slots.into_iter().collect();
            slots.sort_unstable_by_key(|(i, _)| *i);
            let ranks = permutation(slots.len(), scramble.seed);
            let total = slots.len().max(1) as f32;
            let mut cells = Vec::with_capacity(slots.len());
            for ((index, rect), rank) in slots.into_iter().zip(ranks) {
                let at = scramble.times[index].2.unwrap_or(0);
                let at = if at == 0 {
                    -1.
                } else {
                    at.saturating_sub(scramble.born) as f32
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
            let mut hash = blake3::Hasher::new();
            for v in origin.iter().chain(&size).chain(cells.iter().flatten()) {
                hash.update(&v.to_bits().to_le_bytes());
            }
            hash.update(&(Arc::as_ptr(&atlas) as usize).to_le_bytes());
            let key = hash.finalize();
            let mut geometry = scramble.geometry.lock().unwrap_or_else(|e| e.into_inner());
            if geometry.key != Some(key) {
                geometry.key = Some(key);
                geometry.origin = origin;
                geometry.size = size;
                geometry.cells = cells;
                geometry.atlas = atlas;
                geometry.atlas_size = atlas_size;
                geometry.revision += 1;
            }
        }
    }
}

/// One glyph to outline: its face (an index into the captured fonts),
/// glyph id, transform and reveal time.
struct Placed {
    font: usize,
    glyph: u16,
    transform: tiny_skia::Transform,
    at: u32,
}

type Faces<'a> = [(&'a [u8], u32)];

fn placement_key(
    origin: [f32; 2],
    size: [f32; 2],
    faces: &Faces<'_>,
    placed: &[Placed],
) -> blake3::Hash {
    let mut hash = blake3::Hasher::new();
    for v in origin.into_iter().chain(size) {
        hash.update(&v.to_bits().to_le_bytes());
    }
    for p in placed {
        let t = p.transform;
        let (bytes, index) = faces[p.font];
        hash.update(&(bytes.as_ptr() as usize).to_le_bytes());
        hash.update(&index.to_le_bytes());
        hash.update(&p.glyph.to_le_bytes());
        for v in [t.sx, t.kx, t.ky, t.sy, t.tx, t.ty] {
            hash.update(&v.to_bits().to_le_bytes());
        }
        hash.update(&p.at.to_le_bytes());
    }
    hash.finalize()
}

fn outline_all(faces: &Faces<'_>, placed: &[Placed]) -> Vec<(tiny_skia::Path, u32)> {
    let mut paths = Vec::with_capacity(placed.len());
    let mut face: Option<(usize, ttf_parser::Face<'_>)> = None;
    for p in placed {
        if face.as_ref().is_none_or(|(at, _)| *at != p.font) {
            let (bytes, index) = faces[p.font];
            face = ttf_parser::Face::parse(bytes, index)
                .ok()
                .map(|f| (p.font, f));
        }
        let Some((_, face)) = &face else {
            continue;
        };
        let mut outline = Outline(tiny_skia::PathBuilder::new());
        face.outline_glyph(ttf_parser::GlyphId(p.glyph), &mut outline);
        if let Some(path) = outline
            .0
            .finish()
            .and_then(|path| path.transform(p.transform))
        {
            paths.push((path, p.at));
        }
    }
    paths
}

fn monospace_font() -> Option<nana_text::font::FontData> {
    if let Some(cached) = MONO_FONT.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        return Some(cached.clone());
    }
    let engine = nana_ui::NanaTextShaper::default().text_engine()?;
    let mut engine = engine.lock().unwrap_or_else(|e| e.into_inner());
    let query = nana_text::font::FontQuery {
        families: nana_text::font::FamilyList::parse_css("Consolas, Menlo, monospace"),
        ..Default::default()
    };
    let selected = engine.fonts_mut().select(&query);
    let data = selected.chain().find_map(|f| engine.fonts().face_data(f))?;
    *MONO_FONT.lock().unwrap_or_else(|e| e.into_inner()) = Some(data.clone());
    Some(data)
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

fn mix_u32(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846ca68b);
    x ^ (x >> 16)
}

fn permutation(n: usize, mut seed: u32) -> Vec<usize> {
    let mut order: Vec<_> = (0..n).collect();
    for i in (1..n).rev() {
        seed = mix_u32(seed.wrapping_add(i as u32));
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

fn raster(
    paths: &[(tiny_skia::Path, u32)],
    origin: [f32; 2],
    size: [u32; 2],
    scale: f32,
) -> Vec<u8> {
    let [w, h] = size;
    let mut out = vec![0; w as usize * h as usize * 4];
    let mut paint = tiny_skia::Paint::default();
    paint.set_color_rgba8(255, 255, 255, 255);
    let transform =
        tiny_skia::Transform::from_row(scale, 0., 0., scale, origin[0] * scale, origin[1] * scale);
    for (path, time) in paths {
        if *time == HIDDEN {
            continue;
        }
        let Some(bounds) = path.bounds().transform(transform) else {
            continue;
        };
        let x0 = (bounds.left().floor() as i32 - 1).max(0) as u32;
        let y0 = (bounds.top().floor() as i32 - 1).max(0) as u32;
        let x1 = (bounds.right().ceil() as u32 + 1).min(w);
        let y1 = (bounds.bottom().ceil() as u32 + 1).min(h);
        if x1 <= x0 || y1 <= y0 {
            continue;
        }
        let mut mask = tiny_skia::Pixmap::new(x1 - x0, y1 - y0).unwrap();
        mask.fill_path(
            path,
            &paint,
            tiny_skia::FillRule::Winding,
            transform.post_translate(-(x0 as f32), -(y0 as f32)),
            None,
        );
        for y in y0..y1 {
            for x in x0..x1 {
                let i = ((y * w + x) * 4) as usize;
                let a = mask.data()[(((y - y0) * (x1 - x0) + (x - x0)) * 4 + 3) as usize];
                if a > out[i + 3] {
                    out[i..i + 4].copy_from_slice(&[
                        (*time & 255) as u8,
                        ((*time >> 8) & 255) as u8,
                        ((*time >> 16) & 255) as u8,
                        a,
                    ]);
                }
            }
        }
    }
    out
}

/// Blur coverage once; propagate the nearest glyph's exact reveal time into
/// transparent pixels, rather than interpolating time bytes in the shader.
fn glow_mask(data: &[u8], size: [u32; 2], radius: f32) -> Vec<u8> {
    let [w, h] = size;
    let alpha = image::GrayImage::from_fn(w, h, |x, y| {
        image::Luma([data[((y * w + x) * 4 + 3) as usize]])
    });
    let blurred = image::imageops::blur(&alpha, radius.max(0.5));
    let n = (w * h) as usize;
    let mut nearest: Vec<u32> = (0..n)
        .map(|i| {
            if data[i * 4 + 3] > 0 {
                i as u32
            } else {
                u32::MAX
            }
        })
        .collect();
    let mut distance: Vec<u32> = nearest
        .iter()
        .map(|i| if *i == u32::MAX { u32::MAX / 2 } else { 0 })
        .collect();
    for y in 0..h as usize {
        for x in 0..w as usize {
            let i = y * w as usize + x;
            for j in [
                x.checked_sub(1).map(|_| i - 1),
                y.checked_sub(1).map(|_| i - w as usize),
            ]
            .into_iter()
            .flatten()
            {
                if distance[j] + 1 < distance[i] {
                    distance[i] = distance[j] + 1;
                    nearest[i] = nearest[j];
                }
            }
        }
    }
    for y in (0..h as usize).rev() {
        for x in (0..w as usize).rev() {
            let i = y * w as usize + x;
            for j in [
                (x + 1 < w as usize).then_some(i + 1),
                (y + 1 < h as usize).then_some(i + w as usize),
            ]
            .into_iter()
            .flatten()
            {
                if distance[j] + 1 < distance[i] {
                    distance[i] = distance[j] + 1;
                    nearest[i] = nearest[j];
                }
            }
        }
    }
    let mut out = vec![0; data.len()];
    for i in 0..n {
        if nearest[i] != u32::MAX {
            let src = nearest[i] as usize * 4;
            out[i * 4..i * 4 + 3].copy_from_slice(&data[src..src + 3]);
            out[i * 4 + 3] = blurred.as_raw()[i];
        }
    }
    out
}

struct RasterResult {
    data: Vec<u8>,
    glow_data: Vec<u8>,
}

fn rasterize_pair(
    paths: &[(tiny_skia::Path, u32)],
    origin: [f32; 2],
    size: [u32; 2],
    scale: f32,
    blur_radius: f32,
) -> RasterResult {
    let data = raster(paths, origin, size, scale);
    let glow_data = glow_mask(&data, size, blur_radius);
    RasterResult { data, glow_data }
}

type PipelineKey = (DeviceGeneration, GpuTextureFormat, ScenePresentationProfile);
type LightMaskKey = (PipelineKey, u64, u64, [u32; 2], u32);
type PendingMaskKey = (u64, u64, [u32; 2], u32);
type ScramblePreparedKey = (PipelineKey, u64, u64);

#[derive(Debug)]
struct Pipeline {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
}

#[derive(Debug)]
struct LightPrepared {
    effect: Weak<TextEffect>,
    uniforms: Uniforms,
    layout: wgpu::BindGroupLayout,
    textures: [wgpu::TextureView; 2],
    sampler: wgpu::Sampler,
    pipeline: wgpu::RenderPipeline,
    bytes: usize,
}

#[derive(Debug)]
struct ScramblePrepared {
    effect: Weak<TextEffect>,
    uniforms: Uniforms,
    layout: wgpu::BindGroupLayout,
    atlas: wgpu::TextureView,
    sampler: wgpu::Sampler,
    pipeline: wgpu::RenderPipeline,
    instances: wgpu::Buffer,
    count: u32,
    bytes: usize,
}

struct LightCache {
    generations: DeviceGenerations,
    pipelines: LruMap<PipelineKey, Arc<OnceLock<Option<Pipeline>>>>,
    masks: LruMap<LightMaskKey, LightPrepared>,
    pending_masks: LruMap<PendingMaskKey, Arc<OnceLock<RasterResult>>>,
}

impl Default for LightCache {
    fn default() -> Self {
        Self {
            generations: DeviceGenerations::default(),
            pipelines: LruMap::new(16),
            masks: LruMap::new(MASKS),
            pending_masks: LruMap::new(MASKS),
        }
    }
}

struct ScrambleCache {
    generations: DeviceGenerations,
    pipelines: LruMap<PipelineKey, Pipeline>,
    prepared: LruMap<ScramblePreparedKey, ScramblePrepared>,
}

impl Default for ScrambleCache {
    fn default() -> Self {
        Self {
            generations: DeviceGenerations::default(),
            pipelines: LruMap::new(16),
            prepared: LruMap::new(32),
        }
    }
}

#[derive(Default)]
struct Renderer {
    placements: Mutex<PlacementCache>,
    light: Mutex<LightCache>,
    scramble: Mutex<ScrambleCache>,
}

impl std::fmt::Debug for Renderer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("TextEffectRenderer")
    }
}

static SHARED: LazyLock<Arc<Renderer>> = LazyLock::new(|| Arc::new(Renderer::default()));

/// Build the light WGSL pipeline on-thread or on the shared 2-worker pool,
/// protected by `shader_guard` using [`WgslLane::Light`]'s BLAKE3 hash.
fn compile_light(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    off_thread: bool,
) -> Arc<OnceLock<Option<Pipeline>>> {
    let slot = Arc::new(OnceLock::new());
    if !shader_guard::watch(WgslLane::Light.shader_hash()) {
        let _ = slot.set(None);
        return slot;
    }
    if off_thread {
        let (done, device) = (Arc::clone(&slot), device.clone());
        compiler_pool().submit(move || {
            let _ = done.set(Some(build_light_pipeline(&device, format)));
        });
        return slot;
    }
    let _ = slot.set(Some(build_light_pipeline(device, format)));
    slot
}

fn build_light_pipeline(device: &wgpu::Device, format: wgpu::TextureFormat) -> Pipeline {
    let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("text light"),
        entries: &[
            uniform_bgl_entry(0, wgpu::ShaderStages::VERTEX_FRAGMENT, None),
            texture_bgl_entry(1, true),
            sampler_bgl_entry(2, true),
            texture_bgl_entry(3, true),
        ],
    });
    let pipeline = create_premultiplied_pipeline(
        device,
        "text light",
        &layout,
        WgslLane::Light.wgsl(),
        "vertex_main",
        "fragment_main",
        &[],
        format,
    );
    let sampler = linear_sampler(device, "text light");
    Pipeline {
        pipeline,
        layout,
        sampler,
    }
}

fn build_scramble_pipeline(device: &wgpu::Device, format: wgpu::TextureFormat) -> Option<Pipeline> {
    if !shader_guard::watch(WgslLane::Scramble.shader_hash()) {
        return None;
    }
    let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("text scramble"),
        entries: &[
            uniform_bgl_entry(0, wgpu::ShaderStages::VERTEX_FRAGMENT, None),
            texture_bgl_entry(1, true),
            sampler_bgl_entry(2, true),
        ],
    });
    let attributes = wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4];
    let buffers = [Some(wgpu::VertexBufferLayout {
        array_stride: 32,
        step_mode: wgpu::VertexStepMode::Instance,
        attributes: &attributes,
    })];
    let pipeline = create_premultiplied_pipeline(
        device,
        "text scramble",
        &layout,
        WgslLane::Scramble.wgsl(),
        "vertex_main",
        "fragment_main",
        &buffers,
        format,
    );
    let sampler = linear_sampler(device, "text scramble");
    Some(Pipeline {
        pipeline,
        layout,
        sampler,
    })
}

impl LightCache {
    fn retire_generation_if_needed(
        &mut self,
        generation: DeviceGeneration,
    ) -> Option<DeviceGeneration> {
        let retired = self.generations.touch(generation)?;
        self.pipelines.retain(|(g, _, _), _| *g != retired);
        self.masks
            .retain(|((g, _, _), _, _, _, _), _| *g != retired);
        Some(retired)
    }

    fn upload_mask(
        &mut self,
        effect: &Arc<TextEffect>,
        c: &SceneGpuPassContext<'_>,
        scale: f32,
        size: [u32; 2],
        revision: u64,
        rasterized: &RasterResult,
    ) -> (Option<DeviceGeneration>, Option<&mut LightPrepared>) {
        let generation = c.gpu.generation();
        let retired = self.retire_generation_if_needed(generation);
        let pk = (generation, c.target_format, c.presentation);
        let key = (pk, effect.id, revision, size, scale.to_bits());
        if self.masks.contains_key(&key) {
            return (retired, self.masks.get_mut(&key));
        }
        self.masks.retain(|_, p| p.effect.strong_count() > 0);
        let needed_bytes = rasterized.data.len() + rasterized.glow_data.len();
        while self.masks.len() >= MASKS
            || self.masks.values().map(|p| p.bytes).sum::<usize>() + needed_bytes > 64 * 1024 * 1024
        {
            if self.masks.evict_oldest().is_none() {
                break;
            }
        }
        let device = c.gpu.wgpu().device();
        let compile = if let Some(slot) = self.pipelines.get(&pk) {
            slot.clone()
        } else {
            let off_thread = OFF_THREAD.load(Ordering::Relaxed);
            let slot = compile_light(device, c.target_format.wgpu(), off_thread);
            self.pipelines.insert(pk, slot.clone());
            slot
        };
        let Some(Some(pipeline)) = compile.get() else {
            return (retired, None);
        };
        let Some(mask) = upload_gpu_texture(
            c.gpu,
            "text light glyph mask",
            size,
            GpuTextureFormat::RGBA8_UNORM,
            &rasterized.data,
            size[0] * 4,
        ) else {
            return (retired, None);
        };
        let Some(glow) = upload_gpu_texture(
            c.gpu,
            "text light blurred mask",
            size,
            GpuTextureFormat::RGBA8_UNORM,
            &rasterized.glow_data,
            size[0] * 4,
        ) else {
            return (retired, None);
        };
        if let Some(work) = c.gpu_work {
            work.record_upload(needed_bytes);
            work.record_realloc();
        }
        let sampler = pipeline.sampler.clone();
        self.masks.insert(
            key,
            LightPrepared {
                effect: Arc::downgrade(effect),
                uniforms: Default::default(),
                layout: pipeline.layout.clone(),
                textures: [mask, glow],
                sampler,
                pipeline: pipeline.pipeline.clone(),
                bytes: needed_bytes,
            },
        );
        (retired, self.masks.get_mut(&key))
    }
}

impl ScrambleCache {
    fn prepare_cells(
        &mut self,
        effect: &Arc<TextEffect>,
        scramble: &ScrambleState,
        c: &SceneGpuPassContext<'_>,
    ) -> (Option<DeviceGeneration>, Option<&mut ScramblePrepared>) {
        use wgpu::util::DeviceExt;
        let geometry = scramble.geometry.lock().unwrap_or_else(|e| e.into_inner());
        if geometry.cells.is_empty() || geometry.atlas.is_empty() {
            return (None, None);
        }
        let generation = c.gpu.generation();
        let retired = self.generations.touch(generation);
        if let Some(retired) = retired {
            self.pipelines.retain(|(g, _, _), _| *g != retired);
            self.prepared.retain(|((g, _, _), _, _), _| *g != retired);
        }
        let pk = (generation, c.target_format, c.presentation);
        let key = (pk, effect.id, geometry.revision);
        if self.prepared.contains_key(&key) {
            return (retired, self.prepared.get_mut(&key));
        }
        self.prepared.retain(|_, p| p.effect.strong_count() > 0);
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
            let Some(pipeline) = build_scramble_pipeline(device, c.target_format.wgpu()) else {
                return (retired, None);
            };
            self.pipelines.insert(pk, pipeline);
        }
        let Some(pipeline) = self.pipelines.get(&pk) else {
            return (retired, None);
        };
        let Some(atlas) = upload_gpu_texture(
            c.gpu,
            "scramble monospace atlas",
            geometry.atlas_size,
            GpuTextureFormat::R8_UNORM,
            &geometry.atlas,
            geometry.atlas_size[0],
        ) else {
            return (retired, None);
        };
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
        let sampler = pipeline.sampler.clone();
        self.prepared.insert(
            key,
            ScramblePrepared {
                effect: Arc::downgrade(effect),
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
        (retired, self.prepared.get_mut(&key))
    }
}

struct LaneDraw<'a> {
    effect: &'a Arc<TextEffect>,
    node: &'a SceneGpuNode,
    c: &'a SceneGpuPassContext<'a>,
    placement: (f32, [f32; 2], [f32; 2]),
    now: u64,
}

impl Renderer {
    fn draw_light_lane(
        &self,
        light: &LightState,
        pass: &mut ScenePass<'_, '_>,
        draw: &LaneDraw<'_>,
    ) {
        let LaneDraw {
            effect,
            node,
            c,
            placement,
            now,
        } = *draw;
        if !light.active(effect.ui, effect.preview, now) {
            return;
        }
        let (revision, paths, origin, logical_size) = {
            let geometry = light.geometry.lock().unwrap_or_else(|e| e.into_inner());
            (
                geometry.revision,
                geometry.paths.clone(),
                geometry.origin,
                geometry.size,
            )
        };
        if paths.is_empty() {
            return;
        }
        let (dpi, position, extent) = placement;
        let Some((scale, crop)) = overlay_scale_and_crop(c, dpi, position, extent, logical_size)
        else {
            return;
        };
        let size = [
            (extent[0] * dpi).ceil().max(1.) as u32,
            (extent[1] * dpi).ceil().max(1.) as u32,
        ];
        if size[0] > 4096 || size[1] > 4096 || u64::from(size[0]) * u64::from(size[1]) > 4_194_304 {
            return;
        }
        let pk = (c.gpu.generation(), c.target_format, c.presentation);
        let mask_key = (pk, effect.id, revision, size, scale.to_bits());
        let cached_or_pending = {
            let mut cache = self.light.lock().unwrap_or_else(|e| e.into_inner());
            if cache.masks.contains_key(&mask_key) {
                Some(None)
            } else {
                let off_thread = OFF_THREAD.load(Ordering::Relaxed);
                if !cache.pipelines.contains_key(&pk) {
                    let slot =
                        compile_light(c.gpu.wgpu().device(), c.target_format.wgpu(), off_thread);
                    cache.pipelines.insert(pk, slot);
                }
                if off_thread {
                    let pkey = (effect.id, revision, size, scale.to_bits());
                    let slot = if let Some(existing) = cache.pending_masks.get(&pkey) {
                        existing.clone()
                    } else {
                        let slot = Arc::new(OnceLock::new());
                        cache.pending_masks.insert(pkey, slot.clone());
                        let done = Arc::clone(&slot);
                        let blur = light.spec.radius * scale * 0.35;
                        let paths = paths.clone();
                        compiler_pool().submit(move || {
                            let res = rasterize_pair(&paths, origin, size, scale, blur);
                            let _ = done.set(res);
                        });
                        slot
                    };
                    if slot.get().is_some() {
                        Some(Some(slot))
                    } else {
                        return;
                    }
                } else {
                    None
                }
            }
        };

        // Outside cache lock: build synchronous raster result if off_thread is disabled.
        let inline_raster = match cached_or_pending {
            Some(Some(_)) | Some(None) => None,
            None => Some(rasterize_pair(
                &paths,
                origin,
                size,
                scale,
                light.spec.radius * scale * 0.35,
            )),
        };

        let retired = {
            let mut cache = self.light.lock().unwrap_or_else(|e| e.into_inner());
            let (retired, p) = if cache.masks.contains_key(&mask_key) {
                (None, cache.masks.get_mut(&mask_key))
            } else if let Some(ref res) = inline_raster {
                cache.upload_mask(effect, c, scale, size, revision, res)
            } else {
                let pkey = (effect.id, revision, size, scale.to_bits());
                let Some(slot) = cache.pending_masks.get(&pkey).cloned() else {
                    return;
                };
                let Some(res) = slot.get() else {
                    return;
                };
                cache.upload_mask(effect, c, scale, size, revision, res)
            };
            if let Some(p) = p
                && shader_guard::draw(WgslLane::Light.shader_hash(), Instant::now())
            {
                let exit = light
                    .exit
                    .filter(|(at, _)| now >= *at)
                    .map_or(-1., |(at, ms)| {
                        now.saturating_sub(at) as f32 / f32::from(ms.max(1))
                    });
                let color = light.spec.color;
                let values = [
                    c.dest_size[0] as f32,
                    c.dest_size[1] as f32,
                    c.bounds.x as f32,
                    c.bounds.y as f32,
                    c.bounds.width as f32,
                    c.bounds.height as f32,
                    scale,
                    node.opacity * light.spec.intensity,
                    linear(color.r),
                    linear(color.g),
                    linear(color.b),
                    f32::from(color.a) / 255.,
                    now.saturating_sub(light.born) as f32,
                    f32::from(light.entrance_ms.max(1)),
                    exit,
                    light.spec.radius,
                    origin[0],
                    origin[1],
                    crop[0],
                    crop[1],
                ];
                let upload: [u8; 80] = f32_bytes(&values);
                let binding = p.uniforms.binding(
                    c.gpu,
                    &p.layout,
                    &p.textures,
                    &p.sampler,
                    output_key(c, scale),
                    upload.len(),
                    None,
                );
                draw_quad(pass, c, &p.pipeline, binding, &upload, None);
            }
            retired
        };
        if let Some(retired) = retired {
            self.placements
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .retire_generation(retired);
        }
    }

    fn draw_scramble_lane(
        &self,
        scramble: &ScrambleState,
        pass: &mut ScenePass<'_, '_>,
        draw: &LaneDraw<'_>,
    ) {
        let LaneDraw {
            effect,
            node,
            c,
            placement,
            now,
        } = *draw;
        if !scramble.active(effect.ui, effect.preview, now) {
            return;
        }
        let (dpi, position, extent) = placement;
        let (origin, size) = {
            let g = scramble.geometry.lock().unwrap_or_else(|e| e.into_inner());
            (g.origin, g.size)
        };
        let Some((scale, crop)) = overlay_scale_and_crop(c, dpi, position, extent, size) else {
            return;
        };
        let retired = {
            let mut cache = self.scramble.lock().unwrap_or_else(|e| e.into_inner());
            let (retired, prepared) = cache.prepare_cells(effect, scramble, c);
            if let Some(p) = prepared
                && shader_guard::draw(WgslLane::Scramble.shader_hash(), Instant::now())
            {
                let exit = scramble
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
                    linear(scramble.color.r),
                    linear(scramble.color.g),
                    linear(scramble.color.b),
                    f32::from(scramble.color.a) / 255.,
                    now.saturating_sub(scramble.born) as f32,
                    f32::from(scramble.spec.entrance_ms),
                    exit,
                    f32::from(scramble.spec.interval_ms),
                    origin[0],
                    origin[1],
                    crop[0],
                    crop[1],
                    f32::from(scramble.spec.exit_hold_ms),
                    f32::from(scramble.exit.map_or(scramble.spec.exit_ms, |(_, ms)| ms)),
                    scramble.spec.alphabet.len() as f32,
                    (scramble.seed & 0xffff) as f32,
                ];
                let upload: [u8; 96] = f32_bytes(&values);
                let binding = p.uniforms.binding(
                    c.gpu,
                    &p.layout,
                    std::slice::from_ref(&p.atlas),
                    &p.sampler,
                    output_key(c, scale),
                    upload.len(),
                    None,
                );
                draw_quad(
                    pass,
                    c,
                    &p.pipeline,
                    binding,
                    &upload,
                    Some((&p.instances, p.count)),
                );
            }
            retired
        };
        if let Some(retired) = retired {
            self.placements
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .retire_generation(retired);
        }
    }
}

fn material(node: &SceneGpuNode) -> Option<Arc<TextEffect>> {
    LIVE.get(parse_resource_id(&node.custom.resource, RENDERER)?)
}

impl SceneGpuRenderer for Renderer {
    fn preparation_version(&self, node: &CustomPassNode) -> Option<u64> {
        Some(node.revision)
    }
    fn content_version(&self, _: &CustomPassNode) -> Option<u64> {
        None
    }
    fn prepare(&self, node: &SceneGpuNode, c: SceneGpuPrepareContext<'_>) {
        if let Some(effect) = material(node) {
            self.placements
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .record(effect.id, &c);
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
        let Some(effect) = material(node) else {
            return true;
        };
        if c.bounds.width == 0 || c.bounds.height == 0 {
            return true;
        }
        let now = crate::clock::frame_ms();
        let placement = self
            .placements
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(effect.id, &c, 1.);
        let draw = LaneDraw {
            effect: &effect,
            node,
            c: &c,
            placement,
            now,
        };
        if let Some(light) = &effect.light {
            self.draw_light_lane(light, pass, &draw);
        }
        if let Some(scramble) = &effect.scramble {
            self.draw_scramble_lane(scramble, pass, &draw);
        }
        true
    }
}

pub fn register(registry: &mut SceneGpuRendererRegistry) {
    registry.insert(RENDERER, SHARED.clone());
}

pub(super) fn collect_own_garbage() {
    {
        let mut light = SHARED.light.lock().unwrap_or_else(|e| e.into_inner());
        light.masks.retain(|_, m| m.effect.strong_count() > 0);
        light
            .pending_masks
            .retain(|(id, _, _, _), _| LIVE.contains(*id));
    }
    {
        let mut scramble = SHARED.scramble.lock().unwrap_or_else(|e| e.into_inner());
        scramble.prepared.retain(|_, p| p.effect.strong_count() > 0);
    }
    SHARED
        .placements
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .retain_live(&LIVE);
}

fn mount_effect(
    ui: Stage,
    text: AnyView,
    objects: Option<AnyView>,
    node: NodeRef,
    preview: bool,
    light: Option<LightState>,
    scramble: Option<ScrambleState>,
) -> AnyView {
    let pad = light.as_ref().map_or(0., |l| l.spec.radius * 2.);
    let id = LIVE.next_id();
    let effect = Arc::new(TextEffect {
        id,
        ui,
        text: node,
        preview,
        component: false,
        light,
        scramble,
    });
    LIVE.insert(id, &effect);
    let layer = text_overlay_layer(effect, pad);
    wrap_text_overlay(ui, text, objects, layer)
}

/// Finite glyph-light lane facade (`crate::ui::text_light`).
pub mod light {
    use super::*;

    pub use super::TextSchedule;

    pub fn wrap(
        ui: Stage,
        text: AnyView,
        node: NodeRef,
        spec: TextLightSpec,
        schedule: TextSchedule<'_>,
        entrance_ms: u16,
    ) -> AnyView {
        let preview = schedule.preview;
        let light = LightState::new(spec, &schedule, entrance_ms);
        mount_effect(ui, text, None, node, preview, Some(light), None)
    }

    fn track_animating(ui: Stage, now: u64, preview: bool) -> bool {
        track_text_animating(
            &LIVE,
            ui,
            now,
            preview,
            |e| (e.preview, e.ui),
            |e, now| {
                !e.component
                    && e.light
                        .as_ref()
                        .is_some_and(|l| l.active(e.ui, e.preview, now))
            },
        )
    }

    /// The light of a template's own text `node`: a layer to mount beside it
    /// in a relatively positioned box.
    pub fn component_layer(
        ui: Stage,
        node: NodeRef,
        spec: TextLightSpec,
        schedule: TextSchedule<'_>,
        entrance_ms: u16,
    ) -> AnyView {
        let pad = spec.radius * 2.;
        let id = LIVE.next_id();
        let effect = Arc::new(TextEffect {
            id,
            ui,
            text: node,
            preview: false,
            component: true,
            light: Some(LightState::new(spec, &schedule, entrance_ms)),
            scramble: None,
        });
        LIVE.insert(id, &effect);
        text_overlay_layer(effect, pad)
    }

    /// Whether any template text of this stage is still gathering or scattering.
    pub fn component_animating(ui: Stage, now: u64) -> bool {
        LIVE.snapshot().into_iter().any(|e| {
            e.component
                && e.ui.display.display == ui.display.display
                && e.light
                    .as_ref()
                    .is_some_and(|l| l.active(e.ui, e.preview, now))
        })
    }

    pub fn animating(ui: Stage, now: u64) -> bool {
        track_animating(ui, now, false)
    }

    pub fn preview_animating(ui: Stage, now: u64) -> bool {
        track_animating(ui, now, true)
    }

    /// Compile the light's pipeline and rasterize masks off the UI/render thread
    /// from now on: the driver and CPU blur take a noticeable moment the first
    /// time a light is drawn, and that frame would stall every window. For the
    /// hosted app, whose frames keep coming while a light plays; offscreen renders
    /// build synchronously on the frame that draws it.
    pub fn compile_off_thread() {
        OFF_THREAD.store(true, Ordering::Relaxed);
    }

    pub fn cache_counts() -> (usize, usize) {
        let s = SHARED.light.lock().unwrap_or_else(|e| e.into_inner());
        (s.masks.len(), s.masks.values().map(|p| p.bytes).sum())
    }

    /// Masks belonging to one stage, independent of other stages' renders.
    pub fn cache_counts_for(ui: Stage) -> (usize, usize) {
        let s = SHARED.light.lock().unwrap_or_else(|e| e.into_inner());
        s.masks
            .values()
            .filter(|p| {
                p.effect
                    .upgrade()
                    .is_some_and(|e| e.ui.display.display == ui.display.display)
            })
            .fold((0, 0), |(count, bytes), p| (count + 1, bytes + p.bytes))
    }

    pub fn shader_hash() -> &'static str {
        WgslLane::Light.shader_hash()
    }
}

/// Character-substitution scramble lane facade (`crate::ui::text_scramble`).
pub mod scramble {
    use super::*;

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

    pub fn wrap(
        ui: Stage,
        text: AnyView,
        objects: Option<AnyView>,
        node: NodeRef,
        spec: ScrambleSpec,
        color: nanatype_model::Rgba8,
        schedule: TextSchedule<'_>,
    ) -> AnyView {
        let now = crate::clock::frame_ms();
        let lock_flash = if schedule.exit.is_none_or(|(at, _)| now < at) {
            let lock_times: Vec<_> = schedule
                .at_ms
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
            let flash_schedule = TextSchedule {
                at_ms: &lock_times,
                value: schedule.value,
                exit: None,
                preview: schedule.preview,
            };
            Some(LightState::new(
                TextLightSpec {
                    color,
                    intensity: 0.22,
                    radius: 1.,
                },
                &flash_schedule,
                45,
            ))
        } else {
            None
        };
        let preview = schedule.preview;
        let scramble = ScrambleState::new(ui, spec, color, &schedule, now);
        mount_effect(ui, text, objects, node, preview, lock_flash, Some(scramble))
    }

    fn track_animating(ui: Stage, now: u64, preview: bool) -> bool {
        track_text_animating(
            &LIVE,
            ui,
            now,
            preview,
            |e| (e.preview, e.ui),
            |e, now| {
                e.scramble
                    .as_ref()
                    .is_some_and(|s| s.active(e.ui, e.preview, now))
            },
        )
    }

    pub fn animating(ui: Stage, now: u64) -> bool {
        track_animating(ui, now, false)
    }

    pub fn preview_animating(ui: Stage, now: u64) -> bool {
        track_animating(ui, now, true)
    }

    pub fn cache_counts() -> (usize, usize) {
        let state = SHARED.scramble.lock().unwrap_or_else(|e| e.into_inner());
        (
            state.prepared.len(),
            state.prepared.values().map(|p| p.bytes).sum(),
        )
    }

    pub fn shader_hash() -> &'static str {
        WgslLane::Scramble.shader_hash()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wgsl_lanes_have_distinct_blake3_source_hashes() {
        let light_hash = WgslLane::Light.shader_hash();
        let scramble_hash = WgslLane::Scramble.shader_hash();
        assert_eq!(light_hash.len(), 64);
        assert_eq!(scramble_hash.len(), 64);
        assert_ne!(light_hash, scramble_hash);
        assert_eq!(
            light_hash,
            blake3::hash(WgslLane::Light.wgsl().as_bytes())
                .to_hex()
                .as_str()
        );
        assert_eq!(
            scramble_hash,
            blake3::hash(WgslLane::Scramble.wgsl().as_bytes())
                .to_hex()
                .as_str()
        );
    }

    #[test]
    fn off_thread_the_pipeline_arrives_later_and_in_place_at_once() {
        let painter = nana_ui_devtools::offscreen::OffscreenSnapshots::new().unwrap();
        let device = painter.gpu.wgpu().device();
        let format = wgpu::TextureFormat::Bgra8Unorm;
        assert!(
            compile_light(device, format, false)
                .get()
                .is_some_and(Option::is_some),
            "an offscreen render compiles on the frame that draws the light"
        );
        let slot = compile_light(device, format, true);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while slot.get().is_none() {
            assert!(
                std::time::Instant::now() < deadline,
                "the pipeline never arrived"
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(slot.get().is_some_and(Option::is_some));
    }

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
