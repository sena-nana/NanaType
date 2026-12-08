use super::*;
use crate::ui::effects;

/// Outline badge text through the same registered faces and fallback as body text.
/// SVG image decoding deliberately does not load fonts or external font resources.
pub(super) fn badge_glyph_paths(
    text: &str,
    look: &Look,
    font: f32,
    x: f32,
    baseline: f32,
    fill: &str,
    weight: u16,
) -> String {
    use nana_text::TextEngine;
    use nana_ui::runtime::TextShaper;
    use std::fmt::Write;
    struct Outline(String);
    impl ttf_parser::OutlineBuilder for Outline {
        fn move_to(&mut self, x: f32, y: f32) {
            let _ = write!(self.0, "M{x} {y}");
        }
        fn line_to(&mut self, x: f32, y: f32) {
            let _ = write!(self.0, "L{x} {y}");
        }
        fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
            let _ = write!(self.0, "Q{x1} {y1} {x} {y}");
        }
        fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
            let _ = write!(self.0, "C{x1} {y1} {x2} {y2} {x} {y}");
        }
        fn close(&mut self) {
            self.0.push('Z');
        }
    }
    let Some(engine) = nana_ui::NanaTextShaper::default().text_engine() else {
        return String::new();
    };
    let mut engine = engine.lock().unwrap_or_else(|e| e.into_inner());
    let source = nana_text::TextSource::new(text);
    let style = nana_text::TextStyle {
        font_family: look.body.as_deref().map(Arc::from),
        font_size_px: font,
        font_weight: weight,
        ..Default::default()
    };
    let layout = engine.layout(
        nana_text::TextKind::Label,
        &source,
        &style,
        &Default::default(),
        &mut Default::default(),
    );
    let advance = layout.runs.iter().map(|r| r.advance_px).sum::<f32>();
    let mut out = String::new();
    for run in &layout.runs {
        let Some(data) = engine.fonts().face_data(run.font) else {
            continue;
        };
        let Ok(face) = ttf_parser::Face::parse(data.bytes(), data.index()) else {
            continue;
        };
        let scale = font / f32::from(face.units_per_em());
        let mut pen = x - advance * 0.5 + run.origin_x_px;
        for glyph in &run.glyphs {
            let mut path = Outline(String::new());
            face.outline_glyph(ttf_parser::GlyphId(glyph.glyph_id as u16), &mut path);
            let gx = pen + glyph.offset_x_px;
            let gy = baseline - glyph.offset_y_px;
            let _ = write!(
                out,
                r#"<path fill="{fill}" transform="translate({gx} {gy}) scale({scale} -{scale})" d="{}"/>"#,
                path.0
            );
            pen += glyph.advance_px;
        }
    }
    out
}

pub(super) fn badge_icon_paths(source: &str, width: f32, round: bool) -> Option<String> {
    use std::fmt::Write;
    let path = nana_ui::resolve_background_image_url(source)?;
    if std::fs::metadata(&path).ok()?.len() > 64 * 1024 {
        return None;
    }
    let image =
        crate::assets::decode_image(&std::fs::read(path).ok()?, 1024, 16 * 1024 * 1024).ok()?;
    let side = (width - 4.).round().clamp(8., 32.) as u32;
    let image = image
        .resize_to_fill(side, side, image::imageops::FilterType::Triangle)
        .to_rgba8();
    let radius = if round { width * 0.5 - 2. } else { width * 0.2 };
    let mut svg = format!(
        r#"<defs><clipPath id="avatar"><rect x="2" y="2" width="{}" height="{}" rx="{radius}"/></clipPath></defs><g clip-path="url(#avatar)">"#,
        width - 4.,
        width - 4.
    );
    let step = (width - 4.) / side as f32;
    for (x, y, pixel) in image.enumerate_pixels() {
        let [r, g, b, a] = pixel.0;
        if a == 0 {
            continue;
        }
        let _ = write!(
            svg,
            r#"<rect x="{}" y="{}" width="{}" height="{}" fill="rgb({r},{g},{b})" fill-opacity="{}"/>"#,
            2. + x as f32 * step,
            2. + y as f32 * step,
            step + 0.01,
            step + 0.01,
            a as f32 / 255.
        );
    }
    svg.push_str("</g>");
    Some(svg)
}

/// The engine's label glyph runs are horizontal-only. Preserve a label as
/// one reveal/object unit by drawing its vertical badge as a contained SVG.
/// Ordinary text still uses native vertical shaping and punctuation.
pub fn vertical_objects(rich: &mut RichText, look: &Look, max_inline: f32) {
    static CACHE: LazyLock<Mutex<effects::LruMap<blake3::Hash, RichObject>>> =
        LazyLock::new(|| Mutex::new(effects::LruMap::new(128)));
    let objects = rich.objects().to_vec();
    for (offset, mut object) in objects {
        match &object.content {
            RichObjectContent::Label { label, style } => {
                use nana_ui::runtime::TextShaper;
                let generation = nana_ui::NanaTextShaper::default().font_generation();
                let key = blake3::hash(
                    format!(
                        "{label:?}/{style:?}/{:?}/{}/{max_inline}/{generation}",
                        look.body, look.size
                    )
                    .as_bytes(),
                );
                if let Some(mut cached) = CACHE
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .get(&key)
                    .cloned()
                {
                    cached.id = object.id;
                    rich.set_object(offset, cached);
                    continue;
                }
                let font = look.size * style.scale;
                let width = (font * 1.5).ceil().max(8.);
                let icon_height = if style.icon.is_some() { width } else { 0. };
                let cap = (((max_inline.max(font * 3.) - icon_height - font) / (font * 1.15))
                    as usize)
                    .clamp(1, 24);
                let mut chars: Vec<_> =
                    label.graphemes(true).take(cap).map(str::to_owned).collect();
                if label.graphemes(true).count() > cap {
                    chars.pop();
                    chars.push("…".into());
                }
                let height = (font + icon_height + chars.len() as f32 * font * 1.15).ceil();
                let color = |c: [f32; 4]| {
                    format!(
                        "rgba({},{},{},{})",
                        (c[0] * 255.).round(),
                        (c[1] * 255.).round(),
                        (c[2] * 255.).round(),
                        c[3]
                    )
                };
                let mut svg = format!(
                    r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="{width}" height="{height}"><rect width="{width}" height="{height}" rx="{}" fill="{}"/>"#,
                    width * 0.5,
                    color(style.fill)
                );
                if let Some(icon) = style
                    .icon
                    .as_ref()
                    .and_then(|url| badge_icon_paths(url, width, style.icon_round))
                {
                    svg.push_str(&icon);
                }
                for (i, ch) in chars.iter().enumerate() {
                    let y = icon_height + font + i as f32 * font * 1.15;
                    svg.push_str(&badge_glyph_paths(
                        ch,
                        look,
                        font,
                        width * 0.5,
                        y,
                        &color(style.text),
                        style.weight.unwrap_or(700),
                    ));
                }
                svg.push_str("</svg>");
                // Swap line-relative dimensions: the image's physical badge stays upright.
                object = RichObject::image(
                    object.id,
                    format!(
                        "data:image/svg+xml;base64,{}",
                        crate::assets::base64(svg.as_bytes())
                    ),
                    height,
                    width,
                )
                .descent(width * 0.5);
                let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
                cache.insert(key, object.clone());
            }
            RichObjectContent::Image { .. } | RichObjectContent::HostTexture { .. } => {
                std::mem::swap(&mut object.width_px, &mut object.height_px);
                object.descent_px = object.height_px * 0.5;
            }
            _ => {}
        }
        rich.set_object(offset, object);
    }
}

/// Measure the complete column stack with the same native engine that paints it.
/// The layout box must own this extent: native inline objects use the full stack
/// as their origin, whereas an auto-sized CSS box can be limited to its parent.
pub fn vertical_extent(
    rich: &RichText,
    node: &nana_ui::runtime::NodeStyle,
    height: f32,
    locale: Locale,
) -> f32 {
    use nana_text::{TextEngine, TextSource, TextStyle};
    use nana_ui::runtime::{TextShaper, nana_font_family};
    let l = &node.layout;
    let base = TextStyle {
        font_family: l.text_ext.font_family.as_deref().map(nana_font_family),
        font_size_px: l.font_size.unwrap_or(16.),
        font_weight: l.font_weight.unwrap_or(400),
        line_height: l.line_height,
        letter_spacing_px: l.text_ext.letter_spacing.unwrap_or(0.),
        language: nana_text::font::LanguageTag::new(locale.tag()),
        ..Default::default()
    };
    let mut source = TextSource::new(rich.text());
    source.set_spans(
        rich.spans()
            .iter()
            .filter(|(_, s)| !s.shape.is_empty())
            .map(|(range, s)| {
                let shape = &s.shape;
                let mut style = base.clone();
                if let Some(family) = &shape.family {
                    style.font_family = Some(nana_font_family(family));
                }
                if let Some(size) = shape
                    .size_em
                    .map(|em| em * base.font_size_px)
                    .or(shape.size_px)
                {
                    style.font_size_px = size;
                    if let Some(nana_ui_core::LineHeightSpec::Absolute(h)) = style.line_height {
                        style.line_height = Some(nana_ui_core::LineHeightSpec::Relative(
                            h / base.font_size_px,
                        ));
                    }
                }
                if let Some(weight) = shape.weight {
                    style.font_weight = weight;
                }
                if let Some(italic) = shape.italic {
                    style.italic = italic;
                }
                if let Some(spacing) = shape.letter_spacing_px {
                    style.letter_spacing_px = spacing;
                }
                if let Some(features) = &shape.features {
                    style.features = features.to_vec();
                }
                nana_text::TextSpan {
                    range,
                    style,
                    composition: None,
                }
            })
            .collect(),
    );
    source.set_objects(
        rich.objects()
            .iter()
            .map(|(offset, object)| {
                let [width_px, ascent_px, descent_px] = object.line_box();
                nana_text::InlineObject {
                    offset: *offset,
                    id: object.id,
                    metrics: nana_text::InlineObjectMetrics {
                        width_px,
                        ascent_px,
                        descent_px,
                        align: nana_text::InlineObjectAlign::default(),
                        baseline_shift_px: 0.0,
                        envelope: None,
                    },
                }
            })
            .collect(),
    );
    source.set_rubies(
        rich.rubies()
            .iter()
            .map(|(range, text)| nana_text::RubySpan {
                range: range.clone(),
                text: Arc::clone(text),
            })
            .collect(),
    );
    let mut offset = 0;
    if !rich.paragraph_alignments().is_empty() {
        source.set_paragraph_alignments(
            rich.text()
                .split('\n')
                .enumerate()
                .map(|(i, text)| {
                    let entry = (offset, rich.paragraph_alignment(i));
                    offset += text.len() + 1;
                    entry
                })
                .collect(),
        );
    }
    let mut constraints = nana_text::TextConstraints {
        max_height_px: Some(height.max(1.)),
        wrap: Some(l.text_wrap_break()),
        preserve_lines: true,
        writing_mode: nana_ui_core::WritingModeSpec::VerticalRl,
        text_orientation: nana_ui_core::TextOrientationSpec::Mixed,
        wrap_style: nana_ui_core::TextWrapStyleSpec::Pretty,
        align: match node.text_horizontal_alignment {
            nana_ui::runtime::TextHorizontalAlignment::Start => nana_ui_core::TextAlignSpec::Start,
            nana_ui::runtime::TextHorizontalAlignment::Center => {
                nana_ui_core::TextAlignSpec::Center
            }
            nana_ui::runtime::TextHorizontalAlignment::End => nana_ui_core::TextAlignSpec::End,
        },
        ..Default::default()
    };
    nana_ui::runtime::apply_used_typography(
        &mut constraints,
        l.text_ext
            .text_typography
            .used(matches!(locale, Locale::ZhCn | Locale::JaJp)),
    );
    let engine = nana_ui::NanaTextShaper::default()
        .text_engine()
        .expect("native text engine");
    nana_text::lock_text_engine(&engine)
        .layout(
            nana_text::TextKind::Paragraph,
            &source,
            &base,
            &constraints,
            &mut Default::default(),
        )
        .physical_size()
        .0
        .ceil()
        .max(1.)
}

// ---- effect palettes & editor interned attributes -----------------------

/// Per-document palette of distinct `(Effects, Pace)` combinations.
///
/// Rendered documents (`RichTextView`) use a local `EffectPalette` instead of a
/// process-global append-only table, so `RichSpanStyle.effect` indices stay
/// local to one `RichText` (typically 0-4 entries) with zero global locks,
/// zero `u16` wraparound, and zero full-history effect-table rebuilds.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct EffectPalette {
    entries: Vec<(Effects, Pace)>,
}

impl EffectPalette {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn index(&mut self, effects: &Effects, pace: Pace) -> Option<u16> {
        if effects.is_none() && pace.is_inherit() {
            return None;
        }
        if let Some(i) = self
            .entries
            .iter()
            .position(|(e, p)| e == effects && *p == pace)
        {
            return u16::try_from(i).ok();
        }
        let next = u16::try_from(self.entries.len()).ok()?;
        self.entries.push((effects.clone(), pace));
        Some(next)
    }

    pub fn get(&self, index: u16) -> Option<&(Effects, Pace)> {
        self.entries.get(usize::from(index))
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn chains(&self, defaults: &EffectDefaults, reduced: bool) -> Arc<[GlyphEffectChain]> {
        if self.entries.is_empty() {
            return Arc::from([]);
        }
        self.entries
            .iter()
            .map(|(effects, _)| build_effect_chain(effects, defaults, reduced))
            .collect()
    }
}

fn build_effect_chain(
    effects: &Effects,
    defaults: &EffectDefaults,
    reduced: bool,
) -> GlyphEffectChain {
    GlyphEffectChain::new(if reduced {
        Vec::new()
    } else {
        effects
            .continuous
            .iter()
            .map(|e| glyph_effect(e, defaults))
            .filter(GlyphEffect::is_effective)
            .collect()
    })
}

/// Editor-only `(Effects, Pace)` table shared across `RichTextEditor` commands,
/// `to_rich(..., editor: true)`, and `from_rich`. Display/history/preview views
/// use per-document [`EffectPalette`]s and never touch this table.
#[derive(Default)]
struct EditorAttrs {
    entries: Vec<(Effects, Pace)>,
}

impl EditorAttrs {
    fn intern(&mut self, effects: &Effects, pace: Pace) -> Option<u16> {
        if effects.is_none() && pace.is_inherit() {
            return None;
        }
        if let Some(i) = self
            .entries
            .iter()
            .position(|(e, p)| e == effects && *p == pace)
        {
            return Some(i as u16);
        }
        // Never wrap past `u16::MAX` (would alias an unrelated earlier effect).
        let idx = u16::try_from(self.entries.len()).unwrap_or(u16::MAX);
        if usize::from(idx) == self.entries.len() {
            self.entries.push((effects.clone(), pace));
        }
        Some(idx)
    }

    fn intern_any(&mut self, effects: &Effects, pace: Pace) -> u16 {
        if let Some(i) = self.intern(effects, pace) {
            return i;
        }
        if let Some(i) = self
            .entries
            .iter()
            .position(|(e, p)| e.is_none() && p.is_inherit())
        {
            return i as u16;
        }
        let idx = u16::try_from(self.entries.len()).unwrap_or(u16::MAX);
        if usize::from(idx) == self.entries.len() {
            self.entries.push((Effects::default(), Pace::Inherit));
        }
        idx
    }
}

static EDITOR_ATTRS: LazyLock<Mutex<EditorAttrs>> = LazyLock::new(Default::default);

/// The editor span `effect` index for these effects and pacing (`None` = plain).
pub fn attr_index(effects: &Effects, pace: Pace) -> Option<u16> {
    if effects.is_none() && pace.is_inherit() {
        return None;
    }
    EDITOR_ATTRS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .intern(effects, pace)
}

/// Like [`attr_index`] but always an index, so a toolbar can switch a span
/// back to no effect (span fields can only be overlaid, not removed).
pub fn attr_index_any(effects: &Effects, pace: Pace) -> u16 {
    EDITOR_ATTRS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .intern_any(effects, pace)
}

pub fn attr_of(index: u16) -> (Effects, Pace) {
    EDITOR_ATTRS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .entries
        .get(usize::from(index))
        .cloned()
        .unwrap_or((Effects::default(), Pace::Inherit))
}

fn glyph_effect(e: &nanatype_model::Continuous, d: &EffectDefaults) -> GlyphEffect {
    match e.kind {
        ContinuousKind::Shake => {
            GlyphEffect::shake(d.shake_px * e.amp).frequency(d.shake_hz * e.speed)
        }
        ContinuousKind::Wave => {
            GlyphEffect::wave(d.wave_px * e.amp).frequency(e.speed / d.wave_period_s.max(0.05))
        }
        ContinuousKind::Jump => {
            GlyphEffect::jump(d.jump_px * e.amp).frequency(e.speed / d.jump_period_s.max(0.05))
        }
        ContinuousKind::Pulse => GlyphEffect::pulse(d.pulse_amount * e.amp)
            .frequency(e.speed / d.pulse_period_s.max(0.05)),
        ContinuousKind::Flicker => GlyphEffect::new(
            nana_ui_core::GlyphEffectKind::Flicker,
            d.flicker_amount * e.amp,
            d.flicker_hz * e.speed,
        ),
        ContinuousKind::Rainbow => GlyphEffect::new(
            nana_ui_core::GlyphEffectKind::Rainbow,
            e.amp,
            e.speed / d.rainbow_period_s.max(0.05),
        ),
    }
}

/// Monotonic version of the editor attribute table.
pub fn attr_version() -> usize {
    EDITOR_ATTRS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .entries
        .len()
}

pub(super) struct CachedEffects {
    version: usize,
    defaults: EffectDefaults,
    reduced: bool,
    effects: Arc<[GlyphEffectChain]>,
}
static EDITOR_EFFECTS: Mutex<Vec<CachedEffects>> = Mutex::new(Vec::new());

/// Editor effect chains for `RichTextEditor`. Rendered views use
/// [`to_rich_with_palette`] + [`EffectPalette::chains`] directly.
pub fn effect_table(defaults: &EffectDefaults, reduced: bool) -> Arc<[GlyphEffectChain]> {
    let table = EDITOR_ATTRS.lock().unwrap_or_else(|e| e.into_inner());
    let mut cache = EDITOR_EFFECTS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(found) = cache.iter().find(|c| {
        c.version == table.entries.len() && c.defaults == *defaults && c.reduced == reduced
    }) {
        return found.effects.clone();
    }
    let effects: Arc<[GlyphEffectChain]> = table
        .entries
        .iter()
        .map(|(effects, _)| build_effect_chain(effects, defaults, reduced))
        .collect();
    if cache.len() >= 8 {
        cache.remove(0);
    }
    cache.push(CachedEffects {
        version: table.entries.len(),
        defaults: defaults.clone(),
        reduced,
        effects: effects.clone(),
    });
    effects
}

// ---- inline objects ------------------------------------------------------

/// Reveal times per grapheme of a node's text, on the session clock:
/// `Some(0)` already shown, `None` hidden.
#[derive(Debug, Clone)]
pub struct RevealPlan {
    pub at_ms: Vec<Option<u64>>,
    pub intro: Entrance,
}

impl RevealPlan {
    /// Map a [`Reveal`] over units onto the graphemes of `rich` (which was
    /// built from the same document for a display).
    pub fn new(rich: &RichText, reveal: &Reveal, intro: Entrance) -> Self {
        let mut last = Some(0);
        let at_ms = unit_graphemes(rich.text())
            .map(|(_, unit)| {
                if let Some(unit) = unit {
                    last = reveal.unit_at(unit);
                }
                last
            })
            .collect();
        Self { at_ms, intro }
    }

    /// The schedule relative to a document clock reading `anim_now`, taken
    /// at session time `now_ms`.
    pub fn schedule(&self, anim_now: Duration, now_ms: u64, reduced: bool) -> RevealSchedule {
        let at_s: Vec<f32> = self
            .at_ms
            .iter()
            .map(|at| match at {
                None => 1.0e6,
                Some(0) => -60.0,
                Some(t) => (*t as f64 - now_ms as f64) as f32 / 1000.0,
            })
            .collect();
        let secs = f32::from(self.intro.ms) / 1000.0;
        let intro = match self.intro.kind {
            _ if reduced => GlyphIntro::fade(0.0),
            EntranceKind::None => GlyphIntro::fade(0.0),
            EntranceKind::Fade => GlyphIntro::fade(secs),
            EntranceKind::Pop => GlyphIntro::pop(secs),
            EntranceKind::SlideUp => GlyphIntro::rise(10.0, secs),
        };
        let schedule = RevealSchedule::new(anim_now, at_s).intro(intro);
        // A pause/page boundary hides the unscheduled suffix until Core
        // supplies another segment. It is not an animation lasting 11 days.
        match self.at_ms.iter().position(Option::is_none) {
            Some(limit) => schedule.limit(limit as u32),
            None => schedule,
        }
    }
}

/// One part in a million short of the identity: 0.004 px across a box 4000
/// px wide, and still not a translation.
const RESAMPLE: nana_ui_core::PaintTransform = nana_ui_core::PaintTransform {
    a: 1.0 - 1.0 / 1_048_576.0,
    b: 0.0,
    c: 0.0,
    d: 1.0 - 1.0 / 1_048_576.0,
    e: 0.0,
    f: 0.0,
};

/// The paint transform for `doc`'s rich text node when its glyphs change
/// size on screen (a pulse, a pop entrance), so they are resampled smoothly.
///
/// NanaUI scales such a glyph's quad about its centre in the text vertex
/// stage, but keeps the bitmap rasterized at the glyph's laid-out size, and a
/// run whose transform is a plain translation samples its atlas texels with
/// nearest filtering: only a non-translation run gets `RUN_LINEAR`
/// (`nana-ui` `scene_paint/text/mod.rs`, `prepare_text`). A pulse magnifies the
/// bitmap by up to `1 + amount`, and nearest sampling then doubles whole texel
/// rows and columns: stair-stepped edges that crawl as the glyph breathes. A
/// pop that shrinks it skips texels instead. Under any other transform the run
/// takes the bilinear footprint sampler, which interpolates when magnifying and
/// averages taps when shrinking; at this transform it lands on the same raster
/// step and pixels as no transform at all.
pub fn glyph_resampling(
    doc: &Document,
    presentation: &nana_ui_core::GlyphPresentation,
) -> Option<nana_ui_core::PaintTransform> {
    let pops = presentation
        .reveal
        .as_ref()
        .is_some_and(|r| r.intro.pop && r.intro.duration_s > 0.0);
    // The effect table holds every interned combination, so ask the document
    // whether it pulses and the table whether a pulse survives (reduced motion
    // and a zero amount leave none).
    let pulses = doc_pulses(doc)
        && presentation.effect_chains.iter().any(|chain| {
            chain
                .0
                .iter()
                .any(|e| e.kind == nana_ui_core::GlyphEffectKind::Pulse && e.is_effective())
        });
    (pops || pulses).then_some(RESAMPLE)
}

fn doc_pulses(doc: &Document) -> bool {
    let pulse = |effects: &Effects| {
        effects
            .continuous
            .iter()
            .any(|e| e.kind == ContinuousKind::Pulse && e.amp != 0.0)
    };
    doc.paragraphs.iter().any(|p| {
        p.inlines.iter().any(|i| match i {
            Inline::Text(r) => pulse(&r.effects),
            Inline::Ruby(r) => pulse(&r.base.effects),
            Inline::Mention(m) => pulse(&m.effects),
            // Objects are drawn as images, already filtered.
            Inline::Atom(_) | Inline::Marker(_) => false,
        })
    })
}
