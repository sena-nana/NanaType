use super::render::attr_index;
use super::*;
use crate::ui::{editor_view, effects};

fn hash_f32<H: std::hash::Hasher>(v: f32, state: &mut H) {
    use std::hash::Hash;
    (if v == 0.0 { 0.0f32 } else { v }).to_bits().hash(state);
}

fn hash_effects<H: std::hash::Hasher>(e: &Effects, state: &mut H) {
    use std::hash::Hash;
    e.continuous.len().hash(state);
    for c in &e.continuous {
        (c.kind as u8).hash(state);
        hash_f32(c.amp, state);
        hash_f32(c.speed, state);
    }
    e.entrance.is_some().hash(state);
    if let Some(en) = e.entrance {
        (en.kind as u8).hash(state);
        en.ms.hash(state);
    }
    e.emphasis.map(|em| em.ms).hash(state);
}

fn hash_pace<H: std::hash::Hasher>(p: Pace, state: &mut H) {
    use std::hash::Hash;
    std::mem::discriminant(&p).hash(state);
    match p {
        Pace::Inherit | Pace::Instant => {}
        Pace::Scale(s) => hash_f32(s, state),
        Pace::FixedMs(ms) => ms.hash(state),
    }
}

fn hash_style<H: std::hash::Hasher>(s: &Style, state: &mut H) {
    use std::hash::Hash;
    s.color.hash(state);
    s.size.is_some().hash(state);
    if let Some(sz) = s.size {
        std::mem::discriminant(&sz).hash(state);
        match sz {
            Size::Em(v) | Size::Px(v) => hash_f32(v, state),
        }
    }
    s.bold.hash(state);
    s.italic.hash(state);
    s.underline.hash(state);
    s.strike.hash(state);
    s.stroke.is_some().hash(state);
    if let Some(st) = s.stroke {
        st.color.hash(state);
        hash_f32(st.width_px, state);
    }
    s.shadow.is_some().hash(state);
    if let Some(sh) = s.shadow {
        sh.color.hash(state);
        hash_f32(sh.dx, state);
        hash_f32(sh.dy, state);
        hash_f32(sh.blur, state);
    }
    s.font.hash(state);
}

fn hash_text_run<H: std::hash::Hasher>(r: &TextRun, state: &mut H) {
    use std::hash::Hash;
    r.text.hash(state);
    hash_style(&r.style, state);
    hash_effects(&r.effects, state);
    hash_pace(r.pace, state);
}

fn hash_marker<H: std::hash::Hasher>(m: &Marker, state: &mut H) {
    use std::hash::Hash;
    std::mem::discriminant(m).hash(state);
    match m {
        Marker::Wait { ms } => ms.hash(state),
        Marker::Pause { auto_ms } => auto_ms.hash(state),
        Marker::Page => {}
        Marker::Sound { sound, gain } => {
            sound.hash(state);
            hash_f32(*gain, state);
        }
        Marker::Expression { name, intensity } => {
            name.hash(state);
            intensity.is_some().hash(state);
            if let Some(v) = intensity {
                hash_f32(*v, state);
            }
        }
        Marker::Portrait { variant } => variant.hash(state),
        Marker::ScreenShake { amp, ms } => {
            hash_f32(*amp, state);
            ms.hash(state);
        }
        Marker::Vts(action) => {
            std::mem::discriminant(action).hash(state);
            match action {
                nanatype_model::VtsAction::Hotkey { hotkey } => hotkey.hash(state),
                nanatype_model::VtsAction::Expression { file, active, fade } => {
                    file.hash(state);
                    active.hash(state);
                    fade.is_some().hash(state);
                    if let Some(f) = fade {
                        hash_f32(*f, state);
                    }
                }
                nanatype_model::VtsAction::Param { name, value, ms } => {
                    name.hash(state);
                    hash_f32(*value, state);
                    ms.hash(state);
                }
            }
        }
    }
}

/// Structural 64-bit hash of an [`Inline`] with zero JSON/BLAKE3 allocation.
pub fn hash_inline(inline: &Inline) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    std::mem::discriminant(inline).hash(&mut h);
    match inline {
        Inline::Text(r) => hash_text_run(r, &mut h),
        Inline::Ruby(r) => {
            hash_text_run(&r.base, &mut h);
            r.annotation.hash(&mut h);
        }
        Inline::Atom(a) => {
            a.kind.hash(&mut h);
            a.asset.hash(&mut h);
            hash_f32(a.height_em, &mut h);
            a.alt.hash(&mut h);
            hash_effects(&a.effects, &mut h);
        }
        Inline::Mention(m) => {
            m.user.uid.hash(&mut h);
            m.user.name.hash(&mut h);
            m.user.avatar.hash(&mut h);
            hash_effects(&m.effects, &mut h);
        }
        Inline::Marker(m) => hash_marker(m, &mut h),
    }
    h.finish()
}

/// Non-lossy intern table for editor inline objects (`Atom`, `Mention`,
/// `Marker`). Stored as `Arc<Inline>` keyed by structural hash + equality so
/// `from_rich` round-trips never lose inlines due to cache eviction, and display/
/// history rendering never pollutes or locks it.
#[derive(Default)]
pub(super) struct Objects {
    next: u64,
    pub(super) by_id: HashMap<u64, Arc<Inline>>,
    by_hash: HashMap<u64, Vec<(u64, Arc<Inline>)>>,
}

static OBJECTS: LazyLock<Mutex<Objects>> = LazyLock::new(Default::default);

impl Objects {
    pub(super) fn intern(&mut self, inline: &Inline) -> u64 {
        let key = hash_inline(inline);
        if let Some(bucket) = self.by_hash.get(&key)
            && let Some((id, _)) = bucket
                .iter()
                .find(|(_, existing)| existing.as_ref() == inline)
        {
            return *id;
        }
        self.next += 1;
        let id = self.next;
        let shared = Arc::new(inline.clone());
        self.by_id.insert(id, Arc::clone(&shared));
        self.by_hash.entry(key).or_default().push((id, shared));
        id
    }
}

/// An object id for an atom, mention or marker in the editor; equal inlines
/// share one id and are retained without lossy eviction.
pub fn object_id(inline: &Inline) -> u64 {
    OBJECTS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .intern(inline)
}

pub(super) fn object_of(id: u64) -> Option<Arc<Inline>> {
    OBJECTS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .by_id
        .get(&id)
        .cloned()
}

/// Width over height of an image file, cached in a bounded LRU.
pub(super) fn aspect(url: &str) -> f32 {
    static CACHE: LazyLock<Mutex<effects::LruMap<String, f32>>> =
        LazyLock::new(|| Mutex::new(effects::LruMap::new(4096)));
    if let Some(a) = CACHE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&url.to_owned())
    {
        return *a;
    }
    let a = crate::assets::file_path(url)
        .and_then(|p| imagesize::size(&p).ok())
        .map(|s| s.width as f32 / s.height.max(1) as f32)
        .filter(|a| a.is_finite() && *a > 0.0)
        .unwrap_or(1.0);
    CACHE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(url.to_owned(), a);
    a
}

// ---- document → rich text -----------------------------------------------

pub(super) fn color(c: Rgba8) -> PaintColor {
    PaintColor::srgb(crate::skin_theme::rgba(c))
}

/// Extra letter spacing of an emphasis run, in ems.
pub(super) const EMPHASIS_TRACKING_EM: f32 = 0.2;

pub(super) fn bold_weight(look: &Look) -> u16 {
    700.max(look.weight + 200).min(900)
}

pub(super) fn span_style(
    style: &Style,
    effects: &Effects,
    pace: Pace,
    look: &Look,
    effect_idx: impl FnOnce(&Effects, Pace) -> Option<u16>,
) -> RichSpanStyle {
    let mut s = RichSpanStyle::new();
    if let Some(c) = style.color {
        s = s.color(color(c));
    }
    if let Some(size) = style.size {
        s = match size {
            Size::Em(em) => s.size_em(em),
            Size::Px(px) => s.size(px),
        };
    }
    match style.bold {
        Some(true) => s = s.weight(bold_weight(look)),
        Some(false) => s = s.weight(400.min(look.weight)),
        None if effects.emphasis.is_some() => s = s.weight(bold_weight(look)),
        None => {}
    }
    if effects.emphasis.is_some() {
        s = s.letter_spacing(look.size * EMPHASIS_TRACKING_EM);
    }
    if let Some(i) = style.italic {
        s = s.italic(i);
    }
    if let Some(font) = &style.font {
        s = s.overlay(&look.font_style(font));
    }

    if style.underline == Some(true) {
        s = s.underline();
    }
    if style.strike == Some(true) {
        s = s.line_through();
    }
    let ink = look.ink.as_ref();
    // On the display, a run of its own colour that would not read on the box
    // gets the skin's contrast guard outline (unless it has an outline).
    let stroke = style.stroke.or_else(|| {
        let (ink, c) = (ink?, style.color?);
        ink.guard_stroke(c)
    });
    if let Some(st) = stroke {
        s = s.stroke(
            RichTextStroke::new(st.width_px, color(st.color)).placement(TextStrokePlacement::Under),
        );
    }
    let shadow = match (style.shadow, ink) {
        (Some(sh), Some(ink)) => Some(Some(ink.shadow(sh))),
        (Some(sh), None) => Some(Some(sh)),
        // The skin's tinted text glow follows a run's own colour.
        (None, Some(ink)) => style.color.and_then(|c| {
            ink.shadow.as_ref()?;
            Some(ink.base_shadow_for(c))
        }),
        (None, None) => None,
    };
    // `None` leaves the node's shadow (a neutral drop shadow, or none).
    if let Some(Some(sh)) = shadow {
        s = s.shadow(RichTextShadow::new(
            [sh.dx, sh.dy],
            sh.blur,
            color(sh.color),
        ));
    }
    if let Some(i) = effect_idx(effects, pace) {
        s = s.effect(i);
    }
    s
}

/// Convert `doc` into [`RichText`] alongside its local [`EffectPalette`],
/// without touching global editor effect or object tables.
pub fn to_rich_with_palette(doc: &Document, env: &Env<'_>) -> (RichText, EffectPalette) {
    let mut palette = EffectPalette::new();
    let rich = build_rich(doc, env, |effects, pace| palette.index(effects, pace));
    (rich, palette)
}

/// Convert `doc` into [`RichText`]. When `env.editor` is `true`, effects and
/// inline objects are interned in the editor tables so [`from_rich`] restores
/// them losslessly; rendered views (`env.editor == false`) use a local palette
/// and structural object hashes without touching global tables.
pub fn to_rich(doc: &Document, env: &Env<'_>) -> RichText {
    if env.editor {
        build_rich(doc, env, attr_index)
    } else {
        to_rich_with_palette(doc, env).0
    }
}

fn build_rich(
    doc: &Document,
    env: &Env<'_>,
    mut intern_effect: impl FnMut(&Effects, Pace) -> Option<u16>,
) -> RichText {
    let mut b = RichText::builder();
    // Byte length so far, to style objects after building.
    let mut len = 0usize;
    let mut object_spans: Vec<(usize, RichSpanStyle)> = Vec::new();
    let replacement = nana_ui_core::OBJECT_REPLACEMENT.len_utf8();
    let inline_id = |inline: &Inline| {
        if env.editor {
            object_id(inline)
        } else {
            hash_inline(inline)
        }
    };
    for (pi, para) in doc.paragraphs.iter().enumerate() {
        if pi > 0 {
            b.plain("\n");
            len += 1;
        }
        for inline in &para.inlines {
            match inline {
                Inline::Text(run) => {
                    let s = span_style(
                        &run.style,
                        &run.effects,
                        run.pace,
                        env.look,
                        &mut intern_effect,
                    );
                    let styled = run.style.bold.is_some() || run.effects.emphasis.is_some();
                    if let Some((family, weight)) = &env.look.latin
                        && run.style.font.is_none()
                    {
                        // Keep whole Latin words together for cursive shaping.
                        let mut start = 0;
                        let mut previous = None;
                        for (end, ch) in run
                            .text
                            .char_indices()
                            .chain(std::iter::once((run.text.len(), '\0')))
                        {
                            let latin = ch.is_ascii()
                                || matches!(ch as u32, 0x00c0..=0x024f | 0x0300..=0x036f | 0x1e00..=0x1eff);
                            if previous.is_some_and(|last| last != latin) || end == run.text.len() {
                                let mut part = s.clone();
                                if previous == Some(true) {
                                    part = part.family(family.clone()).family_alias(if styled {
                                        "latin-styled"
                                    } else {
                                        "latin-default"
                                    });
                                    if !styled && !env.editor {
                                        part = part.weight(*weight);
                                    }
                                }
                                b.push(&run.text[start..end], part);
                                start = end;
                            }
                            previous = Some(latin);
                        }
                    } else if s.is_empty() {
                        b.plain(&run.text);
                    } else {
                        b.push(&run.text, s);
                    }
                    len += run.text.len();
                }
                Inline::Ruby(r) => {
                    let s = span_style(
                        &r.base.style,
                        &r.base.effects,
                        r.base.pace,
                        env.look,
                        &mut intern_effect,
                    );
                    b.styled_ruby(&r.base.text, r.annotation.clone(), s);
                    len += r.base.text.len();
                }
                Inline::Atom(a) => {
                    let id = inline_id(inline);
                    // Stickers follow the user's size, in line heights; other
                    // pictures keep their own height.
                    let h = if a.kind == nanatype_model::AtomKind::Sticker {
                        env.look.size * env.look.line_height * env.look.sticker_scale
                    } else {
                        env.look.size * a.height_em
                    };
                    let object = match env.urls.get(&a.asset.to_string()) {
                        Some(url) => {
                            if let Some(animated) = animated_picture(url) {
                                RichObject::texture(
                                    id,
                                    animated.slot,
                                    h * animated.width as f32 / animated.height.max(1) as f32,
                                    h,
                                )
                                .descent(h * 0.15)
                            } else {
                                RichObject::image(id, url.clone(), h * aspect(url), h)
                                    .descent(h * 0.15)
                            }
                        }
                        // Missing picture: keep its place, labelled in the
                        // editor.
                        None if env.editor => {
                            let alt = if a.alt.is_empty() {
                                a.asset.to_string()
                            } else {
                                a.alt.clone()
                            };
                            env.look.mention.markers.object(id, alt, ChipKind::Picture)
                        }
                        None => RichObject::chip(id, a.alt.clone(), 5),
                    };
                    let s = span_style(
                        &Style::default(),
                        &a.effects,
                        Pace::Inherit,
                        env.look,
                        &mut intern_effect,
                    );
                    if !s.is_empty() {
                        object_spans.push((len, s));
                    }
                    b.object(object);
                    len += replacement;
                }
                Inline::Mention(m) => {
                    let id = inline_id(inline);
                    let mut s = span_style(
                        &Style::default(),
                        &m.effects,
                        Pace::Inherit,
                        env.look,
                        &mut intern_effect,
                    );
                    // The label is a solid pill: the line's drop shadow
                    // under its glyphs only blurs them (rpg). A clear
                    // shadow of its own instead; not in the editor, whose
                    // spans convert back exactly.
                    if !env.editor {
                        s = s.shadow(RichTextShadow::new(
                            [0.0, 0.0],
                            0.0,
                            color(Rgba8::rgba(0, 0, 0, 0)),
                        ));
                    }
                    if !s.is_empty() {
                        object_spans.push((len, s));
                    }
                    b.object(env.look.mention.object(id, m, env.urls));
                    len += replacement;
                }
                Inline::Marker(m) => {
                    if env.editor {
                        let id = inline_id(inline);
                        let label = editor_view::marker_label(m, env.locale);
                        b.object(env.look.mention.markers.object(id, label, ChipKind::of(m)));
                        len += replacement;
                    }
                }
            }
        }
    }
    let mut rich = b.build();
    for (i, para) in doc.paragraphs.iter().enumerate() {
        if let Some(align) = para.align {
            rich.set_paragraph_alignment(i, Some(align_to_rich(align)));
        }
    }
    for (start, style) in object_spans {
        rich.set_span(start..start + replacement, style);
    }
    rich
}

// ---- rich text → document -------------------------------------------------

fn style_back(
    s: Option<&RichSpanStyle>,
    look: &Look,
    resolve_effect: &impl Fn(u16) -> (Effects, Pace),
) -> (Style, Effects, Pace) {
    let Some(s) = s else {
        return (Style::default(), Effects::default(), Pace::Inherit);
    };
    let mut style = Style::default();
    if let Some(c) = s.paint.color {
        let [r, g, b, a] = c.to_srgb();
        let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        style.color = Some(Rgba8::rgba(q(r), q(g), q(b), q(a)));
    }
    style.size = s
        .shape
        .size_em
        .map(Size::Em)
        .or_else(|| s.shape.size_px.map(Size::Px));
    let (effects, pace) = s.effect.map(resolve_effect).unwrap_or_default();
    // Emphasis draws bold by itself; only a weight it would not pick is a `[b]`.
    if let Some(w) = s.shape.weight
        && !(effects.emphasis.is_some() && w == bold_weight(look))
    {
        style.bold = Some(w >= 600);
    }
    style.italic = s.shape.italic;
    if let Some(f) = &s.shape.family {
        let f = f.to_string();
        style.font = Some(match s.shape.family_alias.as_deref() {
            Some("body") => FontSlot::Body,
            Some("name") => FontSlot::Name,
            Some("accent") => FontSlot::Accent,
            _ => FontSlot::Family(f),
        });
    }
    if matches!(
        s.shape.family_alias.as_deref(),
        Some("latin-default" | "latin-styled")
    ) {
        style.font = None;
    }
    if let Some(TextDecorationLine {
        underline,
        line_through,
        ..
    }) = s.paint.decoration
    {
        style.underline = underline.then_some(true);
        style.strike = line_through.then_some(true);
    }
    let q = |c: PaintColor| {
        let [r, g, b, a] = c.to_srgb();
        let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        Rgba8::rgba(q(r), q(g), q(b), q(a))
    };
    if let Some(st) = s.paint.stroke.as_ref().filter(|st| st.width_px > 0.0) {
        style.stroke = Some(Stroke {
            color: q(st.color),
            width_px: st.width_px,
        });
    }
    if let Some(sh) = s.paint.shadows.as_ref().and_then(|l| l.first()) {
        style.shadow = Some(Shadow {
            color: q(sh.color),
            dx: sh.offset[0],
            dy: sh.offset[1],
            blur: sh.blur_px,
        });
    }
    (style, effects, pace)
}

/// The document an editor holds. Exact inverse of [`to_rich`] for the editor.
pub fn from_rich(rich: &RichText, look: &Look) -> Document {
    from_rich_with(rich, look, &attr_of)
}

/// Inverse of [`to_rich_with_palette`].
pub fn from_rich_with_palette(rich: &RichText, look: &Look, palette: &EffectPalette) -> Document {
    from_rich_with(rich, look, &|idx| {
        palette.get(idx).cloned().unwrap_or_default()
    })
}

fn from_rich_with(
    rich: &RichText,
    look: &Look,
    resolve_effect: &impl Fn(u16) -> (Effects, Pace),
) -> Document {
    let text = rich.text();
    let objects: HashMap<usize, &RichObject> =
        rich.objects().iter().map(|(o, ob)| (*o, ob)).collect();
    let rubies: Vec<(std::ops::Range<usize>, Arc<str>)> = rich.rubies().to_vec();
    let mut edges: Vec<usize> = vec![0, text.len()];
    for (range, _) in rich.spans().iter() {
        edges.push(range.start);
        edges.push(range.end);
    }
    for (offset, _) in rich.objects() {
        edges.push(*offset);
        edges.push(offset + nana_ui_core::OBJECT_REPLACEMENT.len_utf8());
    }
    for (range, _) in &rubies {
        edges.push(range.start);
        edges.push(range.end);
    }
    for (i, c) in text.char_indices() {
        if c == '\n' {
            edges.push(i);
            edges.push(i + 1);
        }
    }
    edges.sort_unstable();
    edges.dedup();

    let mut paragraphs = vec![Paragraph::default()];
    let mut pos = 0;
    while pos < text.len() {
        let current = paragraphs.last_mut().expect("one paragraph");
        if text[pos..].starts_with('\n') {
            paragraphs.push(Paragraph::default());
            pos += 1;
            continue;
        }
        if let Some(object) = objects.get(&pos) {
            let inline =
                object_of(object.id)
                    .map(|arc| (*arc).clone())
                    .or_else(|| match &object.content {
                        RichObjectContent::Image { source } => {
                            Some(Inline::Atom(nanatype_model::Atom {
                                kind: nanatype_model::AtomKind::Image,
                                asset: nanatype_model::AssetRef::File(
                                    crate::assets::file_path(source).map_or_else(
                                        || source.to_string(),
                                        |p| p.to_string_lossy().into_owned(),
                                    ),
                                ),
                                height_em: object.height_px / look.size.max(1.0),
                                alt: String::new(),
                                effects: Effects::default(),
                            }))
                        }
                        _ => None,
                    });
            if let Some(mut inline) = inline {
                match &mut inline {
                    Inline::Atom(a) => {
                        a.effects = style_back(rich.style_at(pos), look, resolve_effect).1
                    }
                    Inline::Mention(m) => {
                        m.effects = style_back(rich.style_at(pos), look, resolve_effect).1
                    }
                    _ => {}
                }
                current.inlines.push(inline);
            }
            pos += nana_ui_core::OBJECT_REPLACEMENT.len_utf8();
            continue;
        }
        if let Some((range, annotation)) = rubies.iter().find(|(r, _)| r.start == pos) {
            let (style, effects, pace) = style_back(rich.style_at(pos), look, resolve_effect);
            current.inlines.push(Inline::Ruby(RubyGroup {
                base: TextRun {
                    text: text[range.clone()].to_owned(),
                    style,
                    effects,
                    pace,
                },
                annotation: annotation.to_string(),
            }));
            pos = range.end;
            continue;
        }
        let end = edges
            .iter()
            .copied()
            .find(|e| *e > pos)
            .unwrap_or(text.len());
        let (style, effects, pace) = style_back(rich.style_at(pos), look, resolve_effect);
        current.inlines.push(Inline::Text(TextRun {
            text: text[pos..end].to_owned(),
            style,
            effects,
            pace,
        }));
        pos = end;
    }
    for (i, para) in paragraphs.iter_mut().enumerate() {
        para.align = rich.paragraph_alignment(i).and_then(align_from_rich);
    }
    Document { paragraphs }.normalized()
}

// ---- presentation ---------------------------------------------------------

/// The byte offset of each grapheme of a node's text and the unit it shows;
/// the breaks between paragraphs are not units.
pub fn unit_graphemes(text: &str) -> impl Iterator<Item = (usize, Option<u32>)> + '_ {
    let mut unit = 0;
    text.grapheme_indices(true).map(move |(byte, g)| {
        let this = (g != "\n").then(|| {
            unit += 1;
            unit - 1
        });
        (byte, this)
    })
}
