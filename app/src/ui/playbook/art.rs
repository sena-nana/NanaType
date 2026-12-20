//! Pure-vector step illustrations for the Playbook: one small diagram per
//! step, drawn in the chrome palette so they follow light/dark, accent and
//! high contrast. No `<text>`: resvg loads no fonts, and the caption under
//! each tile carries the words.

use crate::ui::kit::theme::{Chrome, palette};

/// The viewBox every step illustration is drawn in.
pub const ART_W: f32 = 112.0;
pub const ART_H: f32 = 64.0;

/// Hex strings of the palette roles the illustrations draw with.
pub struct Pal {
    surface: String,
    subtle: String,
    border: String,
    border_strong: String,
    text: String,
    muted: String,
    faint: String,
    accent: String,
    selected: String,
    success: String,
    warning: String,
    danger: String,
}

fn hex(color: nana_ui::theme::SemanticColor) -> String {
    let c = crate::skin_theme::rgba8(color);
    format!("#{:02x}{:02x}{:02x}", c.r, c.g, c.b)
}

/// `top` laid over `under` at `alpha`, as an opaque hex colour.
fn blend(
    top: nana_ui::theme::SemanticColor,
    under: nana_ui::theme::SemanticColor,
    alpha: f32,
) -> String {
    let (t, u) = (
        crate::skin_theme::rgba8(top),
        crate::skin_theme::rgba8(under),
    );
    let mix = |a: u8, b: u8| (a as f32 * alpha + b as f32 * (1.0 - alpha)).round() as u8;
    format!(
        "#{:02x}{:02x}{:02x}",
        mix(t.r, u.r),
        mix(t.g, u.g),
        mix(t.b, u.b)
    )
}

impl Pal {
    pub fn new(chrome: Chrome) -> Self {
        let p = palette(chrome);
        Self {
            surface: hex(p.surface),
            subtle: hex(p.subtle),
            border: hex(p.border),
            border_strong: hex(p.border_strong),
            text: hex(p.text),
            muted: hex(p.muted),
            faint: hex(p.faint),
            accent: hex(p.accent),
            // A highlight that still shows on the tile's subtle fill.
            selected: if chrome.high_contrast {
                hex(p.selected)
            } else {
                blend(p.accent, p.subtle, 0.22)
            },
            success: hex(p.success),
            warning: hex(p.warning),
            danger: hex(p.danger),
        }
    }
}

/// One step's drawing: the SVG body inside the shared viewBox.
pub type Art = fn(&Pal) -> String;

/// The full SVG document for `art` in `chrome`'s palette.
pub fn svg(art: Art, chrome: Chrome) -> String {
    let body = art(&Pal::new(chrome));
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {ART_W} {ART_H}" fill="none">{body}</svg>"##,
        w = ART_W * 2.0,
        h = ART_H * 2.0,
    )
}

/// `svg` as a `data:` URL for a background image.
pub fn data_url(art: Art, chrome: Chrome) -> String {
    format!(
        "data:image/svg+xml;base64,{}",
        crate::assets::base64(svg(art, chrome).as_bytes())
    )
}

// ---------------------------------------------------------------- pieces

/// A mouse pointer whose tip is at (`x`, `y`).
fn cursor(p: &Pal, x: f32, y: f32) -> String {
    let Pal { text, surface, .. } = p;
    format!(
        r##"<path transform="translate({x} {y}) scale(0.8)" d="M 0 0 L 0 14 L 3.3 10.7 L 5.8 15.9 L 8 14.8 L 5.5 9.6 L 10.2 9.6 Z" fill="{text}" stroke="{surface}" stroke-width="1.3" stroke-linejoin="round"/>"##
    )
}

/// The composer bar along the bottom edge.
fn composer(p: &Pal, y: f32, h: f32) -> String {
    let Pal {
        surface, border, ..
    } = p;
    format!(
        r##"<rect x="8" y="{y}" width="96" height="{h}" rx="5" fill="{surface}" stroke="{border}"/>"##
    )
}

/// A rounded text placeholder bar.
fn bar(x: f32, y: f32, w: f32, fill: &str) -> String {
    format!(r##"<rect x="{x}" y="{y}" width="{w}" height="3" rx="1.5" fill="{fill}"/>"##)
}

/// A round smiley sticker centred on (`cx`, `cy`).
fn smiley(p: &Pal, cx: f32, cy: f32, r: f32) -> String {
    let Pal { warning, text, .. } = p;
    let e = r * 0.32;
    let ey = cy - r * 0.18;
    let my = cy + r * 0.25;
    format!(
        r##"<circle cx="{cx}" cy="{cy}" r="{r}" fill="{warning}"/><circle cx="{lx}" cy="{ey}" r="{er}" fill="{text}"/><circle cx="{rx}" cy="{ey}" r="{er}" fill="{text}"/><path d="M {ml} {my} Q {cx} {mb} {mr} {my}" stroke="{text}" stroke-width="1.2" stroke-linecap="round"/>"##,
        lx = cx - e,
        rx = cx + e,
        er = r * 0.15,
        ml = cx - r * 0.42,
        mr = cx + r * 0.42,
        mb = my + r * 0.42,
    )
}

/// A plain "game" screen with hills and a sun, for the quick-input steps.
fn game_screen(p: &Pal) -> String {
    let Pal {
        text,
        border,
        faint,
        warning,
        ..
    } = p;
    format!(
        r##"<rect x="8" y="6" width="96" height="52" rx="5" fill="{text}" fill-opacity="0.08" stroke="{border}"/><circle cx="88" cy="17" r="5" fill="{warning}" fill-opacity="0.75"/><polygon points="10,54 10,48 30,32 46,44 62,28 92,52 102,52 102,54" fill="{faint}" fill-opacity="0.55"/>"##
    )
}

// -------------------------------------------------------------- stickers

pub fn stickers_open(p: &Pal) -> String {
    let Pal {
        surface,
        subtle,
        border,
        accent,
        selected,
        ..
    } = p;
    let mut cells = String::new();
    for (i, (x, y)) in [(19, 11), (33, 11), (47, 11), (19, 22), (33, 22), (47, 22)]
        .into_iter()
        .enumerate()
    {
        let fill = if i == 0 { accent } else { selected };
        cells.push_str(&format!(
            r##"<rect x="{x}" y="{y}" width="12" height="9" rx="2.5" fill="{fill}"/>"##
        ));
    }
    format!(
        r##"<rect x="14" y="6" width="52" height="30" rx="5" fill="{surface}" stroke="{border}"/>{cells}{composer}<rect x="13" y="44" width="8" height="8" rx="2" fill="{subtle}"/><rect x="23" y="44" width="8" height="8" rx="2" fill="{accent}"/><rect x="33" y="44" width="8" height="8" rx="2" fill="{subtle}"/>{cur}"##,
        composer = composer(p, 40.0, 16.0),
        cur = cursor(p, 28.0, 49.0),
    )
}

pub fn stickers_formats(p: &Pal) -> String {
    let Pal {
        surface,
        border,
        accent,
        danger,
        faint,
        ..
    } = p;
    let tile = |x: f32| {
        format!(
            r##"<rect x="{x}" y="12" width="26" height="26" rx="6" fill="{surface}" stroke="{border}"/>"##
        )
    };
    format!(
        r##"{t1}{face}{t2}<path d="M 56 18 L 58.6 23.6 L 64.6 24.2 L 60 28.2 L 61.4 34.2 L 56 31 L 50.6 34.2 L 52 28.2 L 47.4 24.2 L 53.4 23.6 Z" fill="{accent}"/><path d="M 66 20 H 69 M 66 25 H 70 M 66 30 H 69" stroke="{accent}" stroke-width="1.2" stroke-linecap="round" opacity="0.6"/>{t3}<path d="M 89 34 C 80 28 80 20 85 19.5 C 87.3 19.3 88.6 21 89 22.3 C 89.4 21 90.7 19.3 93 19.5 C 98 20 98 28 89 34 Z" fill="{danger}"/><circle cx="98" cy="14" r="4.5" fill="{accent}"/><path d="M 96.6 12 L 100 14 L 96.6 16 Z" fill="#ffffff"/>{b1}{b2}{b3}"##,
        t1 = tile(10.0),
        face = smiley(p, 23.0, 25.0, 8.0),
        t2 = tile(43.0),
        t3 = tile(76.0),
        b1 = bar(16.0, 45.0, 14.0, faint),
        b2 = bar(49.0, 45.0, 14.0, faint),
        b3 = bar(82.0, 45.0, 14.0, faint),
    )
}

pub fn stickers_insert(p: &Pal) -> String {
    let Pal {
        surface,
        border,
        muted,
        faint,
        accent,
        ..
    } = p;
    format!(
        r##"<path d="M 18 10 H 82 A 8 8 0 0 1 90 18 V 36 A 8 8 0 0 1 82 44 H 24 L 16 50 L 18 43.6 A 8 8 0 0 1 10 36 V 18 A 8 8 0 0 1 18 10 Z" fill="{surface}" stroke="{border}"/>{b1}{b2}{face}<path d="M 95 21 Q 99 27 95 33 M 99.5 17 Q 106 27 99.5 37" stroke="{accent}" stroke-width="1.6" stroke-linecap="round"/>"##,
        b1 = bar(18.0, 20.0, 34.0, muted),
        b2 = bar(18.0, 30.0, 24.0, faint),
        face = smiley(p, 70.0, 27.0, 8.5),
    )
}

// --------------------------------------------------------------- effects

pub fn effects_select(p: &Pal) -> String {
    let Pal {
        surface,
        border,
        muted,
        accent,
        selected,
        ..
    } = p;
    format!(
        r##"<rect x="10" y="37" width="20" height="5" rx="2.5" fill="{muted}"/><rect x="33" y="33" width="40" height="13" rx="3" fill="{selected}"/><path d="M 36 39.5 Q 40 35 44 39.5 T 52 39.5 T 60 39.5 T 68 39.5" stroke="{accent}" stroke-width="2" stroke-linecap="round"/><rect x="76" y="37" width="26" height="5" rx="2.5" fill="{muted}"/><rect x="34" y="6" width="42" height="20" rx="5" fill="{surface}" stroke="{border}"/><rect x="38" y="10" width="16" height="12" rx="3" fill="{accent}"/><path d="M 40.5 16 Q 42.5 13 44.5 16 T 48.5 16 T 52 16" stroke="#ffffff" stroke-width="1.4" stroke-linecap="round"/><path d="M 59 18 L 62 13 L 65 18 L 68 13 L 71 18" stroke="{muted}" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/>{cur}"##,
        cur = cursor(p, 47.0, 18.0),
    )
}

pub fn effects_pause(p: &Pal) -> String {
    let Pal {
        surface,
        border,
        text,
        muted,
        accent,
        selected,
        ..
    } = p;
    format!(
        r##"<line x1="8" y1="30" x2="104" y2="30" stroke="{border}" stroke-width="1.2"/><rect x="8" y="22" width="30" height="16" rx="4" fill="{selected}" stroke="{accent}"/><rect x="74" y="22" width="30" height="16" rx="4" fill="{selected}" stroke="{accent}"/><circle cx="56" cy="30" r="9" fill="{surface}" stroke="{border}"/><rect x="52.3" y="26" width="2.6" height="8" rx="1" fill="{text}"/><rect x="57.1" y="26" width="2.6" height="8" rx="1" fill="{text}"/><path d="M 42 45 V 48 H 70 V 45" stroke="{muted}" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round"/>{b1}{b2}"##,
        b1 = bar(13.0, 28.5, 20.0, accent),
        b2 = bar(79.0, 28.5, 20.0, accent),
    )
}

pub fn effects_slash(p: &Pal) -> String {
    let Pal {
        surface,
        border,
        muted,
        faint,
        accent,
        selected,
        ..
    } = p;
    format!(
        r##"<rect x="12" y="4" width="58" height="35" rx="5" fill="{surface}" stroke="{border}"/><rect x="15" y="7" width="52" height="9" rx="3" fill="{selected}"/><rect x="18" y="9.5" width="4" height="4" rx="1" fill="{accent}"/>{b1}<rect x="18" y="20.5" width="4" height="4" rx="1" fill="{faint}"/>{b2}<rect x="18" y="30" width="4" height="4" rx="1" fill="{faint}"/>{b3}{composer}<path d="M 15 54 L 19 47" stroke="{accent}" stroke-width="2" stroke-linecap="round"/><line x1="23" y1="46.5" x2="23" y2="54.5" stroke="{accent}" stroke-width="1.2"/>"##,
        b1 = bar(25.0, 10.0, 28.0, accent),
        b2 = bar(25.0, 21.0, 22.0, muted),
        b3 = bar(25.0, 30.5, 30.0, faint),
        composer = composer(p, 43.0, 15.0),
    )
}

// --------------------------------------------------------------- danmaku

pub fn danmaku_connect(p: &Pal) -> String {
    let Pal {
        surface,
        border,
        muted,
        accent,
        ..
    } = p;
    format!(
        r##"<rect x="8" y="22" width="70" height="18" rx="5" fill="{surface}" stroke="{border}"/><rect x="13" y="28" width="10" height="6" rx="3" stroke="{accent}" stroke-width="1.5"/><rect x="19" y="28" width="10" height="6" rx="3" stroke="{accent}" stroke-width="1.5"/>{b}<rect x="82" y="22" width="22" height="18" rx="5" fill="{accent}"/><path d="M 88 31 L 91.5 34.5 L 98 27.5" stroke="#ffffff" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/>{cur}"##,
        b = bar(34.0, 29.5, 36.0, muted),
        cur = cursor(p, 96.0, 33.0),
    )
}

pub fn danmaku_feed(p: &Pal) -> String {
    let Pal {
        surface,
        border,
        muted,
        accent,
        warning,
        success,
        selected,
        ..
    } = p;
    let bubble = |y: f32, w: f32, dot: &str, bw: f32| {
        format!(
            r##"<rect x="8" y="{y}" width="{w}" height="10" rx="5" fill="{surface}" stroke="{border}"/><circle cx="13.5" cy="{cy}" r="2.6" fill="{dot}"/>{b}"##,
            cy = y + 5.0,
            b = bar(19.0, y + 3.5, bw, muted),
        )
    };
    format!(
        r##"{a}{b}{c}<rect x="86" y="6" width="18" height="16" rx="4" fill="{selected}"/><path d="M 91 16 L 95 12 L 99 16" stroke="{accent}" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/>{composer}"##,
        a = bubble(5.0, 56.0, accent, 34.0),
        b = bubble(17.0, 70.0, warning, 46.0),
        c = bubble(29.0, 48.0, success, 24.0),
        composer = composer(p, 44.0, 14.0),
    )
}

pub fn danmaku_reply(p: &Pal) -> String {
    let Pal {
        surface,
        border,
        muted,
        faint,
        accent,
        warning,
        ..
    } = p;
    format!(
        r##"<rect x="8" y="5" width="70" height="16" rx="5" fill="{surface}" stroke="{border}"/><circle cx="15" cy="13" r="3.2" fill="{warning}"/>{b1}<circle cx="90" cy="13" r="7.5" fill="{accent}"/><path d="M 93.5 16.5 Q 93.5 10.5 87 10.5 M 89.5 8 L 87 10.5 L 89.5 13" stroke="#ffffff" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/><path d="M 40 23 Q 34 32 24 39" stroke="{accent}" stroke-width="1.3" stroke-dasharray="2.5 2.5" stroke-linecap="round"/>{composer}<rect x="12" y="44" width="3" height="11" rx="1.5" fill="{accent}"/>{b2}{b3}"##,
        b1 = bar(22.0, 11.5, 44.0, muted),
        composer = composer(p, 40.0, 19.0),
        b2 = bar(19.0, 45.0, 36.0, faint),
        b3 = bar(19.0, 51.0, 24.0, muted),
    )
}

// ----------------------------------------------------------------- voice

pub fn voice_mic(p: &Pal) -> String {
    let Pal { muted, accent, .. } = p;
    format!(
        r##"<rect x="48" y="8" width="16" height="28" rx="8" fill="{accent}"/><path d="M 41 27 Q 41 43 56 43 Q 71 43 71 27" stroke="{muted}" stroke-width="2.2" stroke-linecap="round"/><path d="M 56 43 V 52 M 48 53 H 64" stroke="{muted}" stroke-width="2.2" stroke-linecap="round"/><path d="M 33 16 Q 28 24 33 32 M 26 11 Q 18 24 26 37 M 79 16 Q 84 24 79 32 M 86 11 Q 94 24 86 37" stroke="{accent}" stroke-width="1.8" stroke-linecap="round" opacity="0.7"/>"##
    )
}

pub fn voice_autosend(p: &Pal) -> String {
    let Pal { muted, accent, .. } = p;
    let mut wave = String::new();
    for (i, h) in [8.0f32, 16.0, 24.0, 12.0, 20.0, 28.0, 14.0, 6.0]
        .into_iter()
        .enumerate()
    {
        let x = 10.0 + i as f32 * 5.0;
        let y = 30.0 - h / 2.0;
        wave.push_str(&format!(
            r##"<rect x="{x}" y="{y}" width="3" height="{h}" rx="1.5" fill="{accent}"/>"##
        ));
    }
    format!(
        r##"{wave}<line x1="52" y1="30" x2="72" y2="30" stroke="{muted}" stroke-width="1.6" stroke-dasharray="2.5 3" stroke-linecap="round"/><circle cx="90" cy="30" r="12" fill="{accent}"/><path d="M 83.5 30 L 97 23.5 L 92 37 L 89.4 31.6 Z" fill="#ffffff" stroke="#ffffff" stroke-width="0.8" stroke-linejoin="round"/>"##
    )
}

pub fn voice_tts(p: &Pal) -> String {
    let Pal {
        surface,
        border,
        muted,
        faint,
        accent,
        ..
    } = p;
    format!(
        r##"<rect x="8" y="14" width="48" height="32" rx="6" fill="{surface}" stroke="{border}"/>{b1}{b2}{b3}<path d="M 60 30 H 68 M 65 27 L 68 30 L 65 33" stroke="{muted}" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/><path d="M 73 25 H 79 L 87 18 V 42 L 79 35 H 73 Z" fill="{accent}" stroke="{accent}" stroke-linejoin="round"/><path d="M 92 24 Q 96 30 92 36 M 97 19 Q 104 30 97 41" stroke="{accent}" stroke-width="1.8" stroke-linecap="round"/>"##,
        b1 = bar(14.0, 21.0, 34.0, muted),
        b2 = bar(14.0, 28.5, 28.0, faint),
        b3 = bar(14.0, 36.0, 32.0, faint),
    )
}

// ---------------------------------------------------------------- script

pub fn script_import(p: &Pal) -> String {
    let Pal {
        surface,
        border,
        muted,
        faint,
        accent,
        selected,
        ..
    } = p;
    let mut lines = String::new();
    for (i, w) in [22.0, 18.0, 24.0, 14.0, 20.0, 16.0].into_iter().enumerate() {
        lines.push_str(&bar(15.0, 13.0 + i as f32 * 6.5, w, faint));
    }
    let pill = |y: f32, fill: &str, stroke: &str, bw: f32, bc: &str| {
        format!(
            r##"<rect x="64" y="{y}" width="40" height="10" rx="5" fill="{fill}" stroke="{stroke}"/>{b}"##,
            b = bar(70.0, y + 3.5, bw, bc),
        )
    };
    format!(
        r##"<rect x="9" y="6" width="34" height="50" rx="4" fill="{surface}" stroke="{border}"/>{lines}<path d="M 48 31 H 58 M 55 28 L 58 31 L 55 34" stroke="{accent}" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/>{a}{b}{c}"##,
        a = pill(11.0, selected, accent, 24.0, accent),
        b = pill(26.0, surface, border, 20.0, muted),
        c = pill(41.0, surface, border, 26.0, muted),
    )
}

pub fn script_enter(p: &Pal) -> String {
    let Pal {
        surface,
        border,
        border_strong,
        text,
        faint,
        accent,
        selected,
        ..
    } = p;
    format!(
        r##"<rect x="8" y="6" width="58" height="10" rx="5" fill="{selected}" opacity="0.6"/>{b0}<rect x="8" y="22" width="58" height="14" rx="5" fill="{surface}" stroke="{accent}" stroke-width="1.5"/>{b1}<rect x="8" y="42" width="58" height="10" rx="5" fill="{surface}" stroke="{border}"/>{b2}<path d="M 72 29 Q 76 18 72 11" stroke="{accent}" stroke-width="1.4" stroke-linecap="round"/><path d="M 69.5 13.5 L 72 11 L 74.5 13.8" stroke="{accent}" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/><rect x="80" y="18" width="24" height="24" rx="4" fill="{surface}" stroke="{border_strong}" stroke-width="1.2"/><path d="M 98 24 V 33 H 87 M 90 30 L 87 33 L 90 36" stroke="{text}" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/>"##,
        b0 = bar(14.0, 9.5, 30.0, faint),
        b1 = bar(14.0, 27.5, 38.0, accent),
        b2 = bar(14.0, 45.5, 28.0, faint),
    )
}

pub fn script_jump(p: &Pal) -> String {
    let Pal {
        surface,
        subtle,
        border,
        muted,
        faint,
        accent,
        selected,
        ..
    } = p;
    let mut rows = String::new();
    for (i, w) in [44.0f32, 52.0, 38.0, 48.0].into_iter().enumerate() {
        let y = 19.0 + i as f32 * 10.0;
        let current = i == 2;
        if current {
            rows.push_str(&format!(
                r##"<rect x="13" y="{ry}" width="76" height="9" rx="3" fill="{selected}"/>"##,
                ry = y - 3.0,
            ));
        }
        let dot = if current { accent } else { faint };
        let line = if current { accent } else { muted };
        rows.push_str(&format!(
            r##"<circle cx="19" cy="{cy}" r="1.8" fill="{dot}"/>"##,
            cy = y + 1.5,
        ));
        rows.push_str(&bar(25.0, y, w, line));
    }
    format!(
        r##"<rect x="8" y="4" width="96" height="56" rx="5" fill="{surface}" stroke="{border}"/><path d="M 8.5 13 V 9 A 4.5 4.5 0 0 1 13 4.5 H 99 A 4.5 4.5 0 0 1 103.5 9 V 13 Z" fill="{subtle}"/><circle cx="14" cy="9" r="1.5" fill="{faint}"/><circle cx="19" cy="9" r="1.5" fill="{faint}"/>{rows}<path d="M 92 20 Q 101 28 93 37" stroke="{accent}" stroke-width="1.4" stroke-linecap="round"/><path d="M 92.5 33.5 L 93 37 L 96.5 36.2" stroke="{accent}" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/>"##
    )
}

// ---------------------------------------------------------------- avatar

/// A round face centred on (`cx`, `cy`), mouth drawn by the caller.
fn face(p: &Pal, cx: f32, cy: f32, r: f32) -> String {
    let Pal {
        surface, border, ..
    } = p;
    format!(
        r##"<circle cx="{cx}" cy="{cy}" r="{r}" fill="{surface}" stroke="{border}" stroke-width="1.2"/>"##
    )
}

pub fn avatar_link(p: &Pal) -> String {
    let Pal {
        border,
        text,
        accent,
        success,
        ..
    } = p;
    format!(
        r##"<rect x="8" y="18" width="26" height="26" rx="7" fill="{accent}"/><path d="M 14 25 H 28 A 2 2 0 0 1 30 27 V 33 A 2 2 0 0 1 28 35 H 19 L 15.5 38 L 16.3 35 H 14 A 2 2 0 0 1 12 33 V 27 A 2 2 0 0 1 14 25 Z" fill="#ffffff"/><path d="M 36 31 H 76" stroke="{border}" stroke-width="1.4" stroke-dasharray="3 3"/><rect x="46" y="25" width="20" height="12" rx="6" fill="{accent}"/><circle cx="60" cy="31" r="4.4" fill="#ffffff"/>{face}<circle cx="85.5" cy="28.5" r="1.4" fill="{text}"/><circle cx="94.5" cy="28.5" r="1.4" fill="{text}"/><path d="M 86 34.5 Q 90 37.5 94 34.5" stroke="{text}" stroke-width="1.2" stroke-linecap="round"/><circle cx="101" cy="19" r="5" fill="{success}"/><path d="M 98.6 19 L 100.4 20.8 L 103.4 17.5" stroke="#ffffff" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/>"##,
        face = face(p, 90.0, 31.0, 13.0),
    )
}

pub fn avatar_lipsync(p: &Pal) -> String {
    let Pal {
        text,
        muted,
        accent,
        danger,
        ..
    } = p;
    format!(
        r##"{face}<ellipse cx="29" cy="27" rx="2" ry="2.4" fill="{text}"/><ellipse cx="43" cy="27" rx="2" ry="2.4" fill="{text}"/><ellipse cx="36" cy="39.5" rx="5" ry="4" fill="{danger}"/><path d="M 61 25 Q 57 32 61 39 M 66 21 Q 60 32 66 43" stroke="{accent}" stroke-width="1.6" stroke-linecap="round" opacity="0.7"/><rect x="70" y="26" width="26" height="5" rx="2.5" fill="{muted}"/><line x1="99.5" y1="23" x2="99.5" y2="34" stroke="{accent}" stroke-width="1.6" stroke-linecap="round"/>"##,
        face = face(p, 36.0, 32.0, 20.0),
    )
}

pub fn avatar_expr(p: &Pal) -> String {
    let Pal {
        text,
        muted,
        accent,
        selected,
        danger,
        ..
    } = p;
    format!(
        r##"<rect x="6" y="22" width="36" height="18" rx="5" fill="{selected}" stroke="{accent}"/><path d="M 14 26 H 11.5 V 36 H 14 M 34 26 H 36.5 V 36 H 34" stroke="{accent}" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/>{b}<path d="M 47 31 H 56 M 53 28 L 56 31 L 53 34" stroke="{muted}" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/>{face}<path d="M 72 29 Q 75 25.5 78 29 M 84 29 Q 87 25.5 90 29" stroke="{text}" stroke-width="1.4" stroke-linecap="round"/><ellipse cx="71.5" cy="35" rx="3" ry="1.8" fill="{danger}" opacity="0.35"/><ellipse cx="90.5" cy="35" rx="3" ry="1.8" fill="{danger}" opacity="0.35"/><path d="M 75 37 Q 81 43 87 37" stroke="{text}" stroke-width="1.4" stroke-linecap="round"/><path d="M 103 6 L 104.4 10.6 L 109 12 L 104.4 13.4 L 103 18 L 101.6 13.4 L 97 12 L 101.6 10.6 Z" fill="{accent}"/>"##,
        b = bar(17.0, 29.5, 14.0, accent),
        face = face(p, 81.0, 32.0, 20.0),
    )
}

// -------------------------------------------------------------- profiles

pub fn profiles_save(p: &Pal) -> String {
    let Pal {
        surface,
        border,
        muted,
        faint,
        accent,
        warning,
        success,
        ..
    } = p;
    let card = |x: f32, rot: f32, band: &str| {
        format!(
            r##"<g transform="rotate({rot} {cx} 34)"><rect x="{x}" y="12" width="34" height="42" rx="5" fill="{surface}" stroke="{border}"/><path d="M {x1} 17 A 4.5 4.5 0 0 1 {x2} 12.5 H {x3} A 4.5 4.5 0 0 1 {x4} 17 V 22 H {x1} Z" fill="{band}"/>{b1}{b2}{b3}</g>"##,
            cx = x + 17.0,
            x1 = x + 0.5,
            x2 = x + 5.0,
            x3 = x + 29.0,
            x4 = x + 33.5,
            b1 = bar(x + 5.0, 28.0, 22.0, muted),
            b2 = bar(x + 5.0, 35.0, 16.0, faint),
            b3 = bar(x + 5.0, 42.0, 20.0, faint),
        )
    };
    format!(
        "{}{}{}",
        card(12.0, -9.0, warning),
        card(66.0, 9.0, success),
        card(39.0, 0.0, accent),
    )
}

pub fn profiles_summon(p: &Pal) -> String {
    let Pal {
        surface,
        border_strong,
        muted,
        accent,
        ..
    } = p;
    format!(
        r##"{screen}<rect x="22" y="23" width="70" height="14" rx="7" fill="{surface}" stroke="{accent}" stroke-width="1.5"/>{b}<line x1="61" y1="26.5" x2="61" y2="33.5" stroke="{accent}" stroke-width="1.3" stroke-linecap="round"/><rect x="11" y="42" width="20" height="16" rx="3.5" fill="{surface}" stroke="{border_strong}" stroke-width="1.2"/><path d="M 22.5 45 L 17.5 51 H 21 L 19.5 55.5 L 24.5 49.2 H 21 Z" fill="{accent}"/>"##,
        screen = game_screen(p),
        b = bar(29.0, 28.5, 28.0, muted),
    )
}

pub fn profiles_autohide(p: &Pal) -> String {
    let Pal { muted, accent, .. } = p;
    format!(
        r##"{screen}<rect x="22" y="23" width="70" height="14" rx="7" stroke="{muted}" stroke-width="1.2" stroke-dasharray="3 3" opacity="0.7"/><path d="M 76 21 Q 82 12 90 10" stroke="{accent}" stroke-width="1.2" stroke-dasharray="2 2.5" stroke-linecap="round"/><path d="M 88 8.5 L 100 4.5 L 96 16 L 93.5 11.5 Z" fill="{accent}" stroke="{accent}" stroke-width="0.8" stroke-linejoin="round"/>"##,
        screen = game_screen(p),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use nanatype_settings::ChromeAccent;

    pub const ALL: [Art; 21] = [
        stickers_open,
        stickers_formats,
        stickers_insert,
        effects_select,
        effects_pause,
        effects_slash,
        danmaku_connect,
        danmaku_feed,
        danmaku_reply,
        voice_mic,
        voice_autosend,
        voice_tts,
        script_import,
        script_enter,
        script_jump,
        avatar_link,
        avatar_lipsync,
        avatar_expr,
        profiles_save,
        profiles_summon,
        profiles_autohide,
    ];

    #[test]
    fn every_step_art_is_text_free_well_formed_svg() {
        for dark in [false, true] {
            for accent in [ChromeAccent::Blue, ChromeAccent::Pink] {
                for high_contrast in [false, true] {
                    let chrome = Chrome {
                        dark,
                        accent,
                        high_contrast,
                    };
                    for (i, art) in ALL.iter().enumerate() {
                        let svg = svg(*art, chrome);
                        assert!(svg.starts_with("<svg ") && svg.ends_with("</svg>"), "#{i}");
                        assert!(!svg.contains("<text"), "resvg loads no fonts (#{i})");
                        assert!(!svg.contains('{'), "unfilled placeholder in #{i}: {svg}");
                        assert_eq!(svg.matches('"').count() % 2, 0, "#{i} unbalanced quote");
                        assert_eq!(
                            svg.matches('<').count(),
                            svg.matches('>').count(),
                            "#{i} unbalanced tag"
                        );
                        let opens = svg.matches("<g").count();
                        assert_eq!(opens, svg.matches("</g>").count(), "#{i} unclosed group");
                        assert!(
                            svg.contains(&Pal::new(chrome).accent),
                            "#{i} ignores accent"
                        );
                    }
                }
            }
        }
    }
}
