//! NanaType documents ⇄ NanaUI rich text.
//!
//! The dialogue box, the history bubbles and the editor are all NanaUI rich
//! text nodes. A [`Document`] becomes one `RichText`: runs become spans,
//! ruby groups become annotations, stickers become inline image objects,
//! mentions of chat viewers become styled labels with their avatar, and (in
//! the editor only) markers become labelled chips in the chrome's colours. Effects and pacing
//! have no rich-text field of their own, so each distinct combination is
//! interned in a table and the span carries its index as `effect`; the same
//! table yields the glyph effects the display plays. Converting back
//! ([`from_rich`]) restores the exact document the editor holds.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;

use crate::i18n::Locale;
use nana_ui_core::{
    GlyphEffect, GlyphEffectChain, GlyphIntro, PaintColor, RevealSchedule, RichLabelStyle,
    RichObject, RichObjectContent, RichSpanStyle, RichText, RichTextShadow, RichTextStroke,
    TextDecorationLine, TextStrokePlacement,
};
use nanatype_core::Reveal;
use nanatype_model::{
    ContinuousKind, Document, Effects, Entrance, EntranceKind, FontSlot, Inline, Marker, Pace,
    Paragraph, Rgba8, RubyGroup, Shadow, Size, Stroke, Style, TextRun,
};
use nanatype_theme::EffectDefaults;
use unicode_segmentation::UnicodeSegmentation;

mod convert;
mod render;
#[cfg(test)]
mod tests;

pub use convert::*;
pub use render::*;

/// How a document is drawn: the node's base text look.
#[derive(Debug, Clone, PartialEq)]
pub struct Look {
    pub size: f32,
    pub color: Rgba8,
    pub weight: u16,
    pub line_height: f32,
    /// Stickers' height in line heights (`size * line_height`).
    pub sticker_scale: f32,
    pub body: Option<String>,
    pub name: Option<String>,
    pub accent: Option<String>,
    pub latin: Option<(String, u16)>,
    pub mention: MentionLook,
    /// The box the text is drawn on, for the display's skin-aware text
    /// effects. `None` in the editor, whose spans must convert back exactly.
    pub ink: Option<BoxInk>,
}

impl Look {
    /// Resolve the authored font identically for toolbar edits and rendering.
    pub fn font_style(&self, font: &FontSlot) -> RichSpanStyle {
        let (family, alias) = match font {
            FontSlot::Body => (self.body.as_ref(), Some("body")),
            FontSlot::Name => (self.name.as_ref(), Some("name")),
            FontSlot::Accent => (self.accent.as_ref(), Some("accent")),
            FontSlot::Family(f) => (Some(f), None),
        };
        let style = RichSpanStyle::new().family(family.cloned().unwrap_or_default());
        match alias {
            Some(alias) => style.family_alias(alias),
            None => style,
        }
    }
}

/// What a run's own colour, glow and the skin's text shadow are measured
/// against on the display: the box colour and the skin's inks.
#[derive(Debug, Clone, PartialEq)]
pub struct BoxInk {
    /// The box fill (opaque enough to judge contrast against).
    pub fill: Rgba8,
    /// `effects.contrast_guard`: runs under this ratio against `fill` get a
    /// 1.5px outline. `0` = off.
    pub guard: f32,
    /// The skin's darkest and lightest ink, for that outline.
    pub dark: Rgba8,
    pub light: Rgba8,
    /// The skin's base text shadow, which a run with its own colour takes in
    /// that colour instead when the shadow is a tinted glow.
    pub shadow: Option<nanatype_theme::TextShadowSpec>,
}

/// Width of the contrast guard's outline (logical px).
pub const GUARD_STROKE: f32 = 1.5;
/// A glow on a light box: at most this alpha (55%) …
const LIGHT_GLOW_ALPHA: u8 = 140;
/// … and at least this blur, so it reads as light, not a smudge.
const LIGHT_GLOW_BLUR: f32 = 10.0;

impl BoxInk {
    /// For text on a box filled `fill` in `skin`; `None` when the fill is too
    /// transparent to judge contrast against.
    pub fn new(
        skin: &nanatype_theme::Skin,
        fill: Rgba8,
        base: &nanatype_theme::TextSpec,
    ) -> Option<Self> {
        if fill.a < 128 {
            return None;
        }
        let inks = [
            base.color,
            skin.dialogue.text.color,
            skin.chrome.text,
            skin.dialogue.box_.border_color,
        ]
        .map(|c| c.with_alpha(255));
        let l = |c: &Rgba8| crate::skin_theme::lightness(*c);
        let dark = inks.iter().min_by(|a, b| l(a).total_cmp(&l(b)));
        let light = inks.iter().max_by(|a, b| l(a).total_cmp(&l(b)));
        Some(Self {
            fill: fill.with_alpha(255),
            guard: skin.effects.contrast_guard.max(0.0),
            dark: dark.copied().unwrap_or(Rgba8::BLACK),
            light: light.copied().unwrap_or(Rgba8::WHITE),
            shadow: base.shadow.clone(),
        })
    }

    fn light_box(&self) -> bool {
        crate::skin_theme::lightness(self.fill) > 60.0
    }

    /// The 1.5px outline a run in `color` needs to read on the box, if any:
    /// whichever ink stands further from the run.
    pub fn guard_stroke(&self, color: Rgba8) -> Option<Stroke> {
        use crate::skin_theme::contrast;
        if self.guard <= 0.0 || color.a < 64 {
            return None;
        }
        let color = color.with_alpha(255);
        if contrast(color, self.fill) >= self.guard {
            return None;
        }
        let ink = if contrast(self.dark, color) >= contrast(self.light, color) {
            self.dark
        } else {
            self.light
        };
        Some(Stroke {
            color: ink,
            width_px: GUARD_STROKE,
        })
    }

    /// A run's own shadow as drawn: a glow (no offset) on a light box keeps
    /// its hue but at most 55% alpha and at least 10px blur.
    pub fn shadow(&self, s: Shadow) -> Shadow {
        if s.dx == 0.0 && s.dy == 0.0 && s.blur > 0.0 && self.light_box() {
            return Shadow {
                color: s.color.with_alpha(s.color.a.min(LIGHT_GLOW_ALPHA)),
                blur: s.blur.max(LIGHT_GLOW_BLUR),
                ..s
            };
        }
        s
    }

    /// The skin's text shadow under a run of its own `color`: a tinted glow
    /// (terminal's green, night's blue) takes the run's colour at the same
    /// alpha; a neutral drop shadow stays as it is (`None`).
    pub fn base_shadow_for(&self, color: Rgba8) -> Option<Shadow> {
        let s = self.shadow.as_ref()?;
        if crate::skin_theme::chroma(s.color) < 0.15 {
            return None;
        }
        Some(Shadow {
            color: color.with_alpha(s.color.a),
            dx: s.dx,
            dy: s.dy,
            blur: s.blur,
        })
    }
}

/// How a mentioned chat viewer is drawn: the skin's `[mention]`. It also
/// carries the editor's marker chips, the other inline labels a skin colours.
#[derive(Debug, Clone, PartialEq)]
pub struct MentionLook {
    pub fill: [f32; 4],
    pub text: [f32; 4],
    pub scale: f32,
    pub avatar: bool,
    pub markers: MarkerLook,
}

/// How the editor draws markers: chips in the skin's chrome colours (an
/// accent wash with readable ink), each kind told apart by a glyph and a
/// coloured stripe rather than by its fill alone.
#[derive(Debug, Clone, PartialEq)]
pub struct MarkerLook {
    pub fill: Rgba8,
    pub text: Rgba8,
}

impl MarkerLook {
    pub fn from_skin(skin: &nanatype_theme::Skin) -> Self {
        let c = &skin.chrome;
        let fill = c
            .surface
            .with_alpha(255)
            .mix(c.accent.with_alpha(255), 0.16);
        Self {
            fill,
            text: crate::skin_theme::on(fill),
        }
    }

    /// A marker (or a missing picture) as a chip: the label after its kind's
    /// glyph and stripe.
    pub fn object(&self, id: u64, label: impl Into<Arc<str>>, kind: ChipKind) -> RichObject {
        RichObject::label(
            id,
            label,
            RichLabelStyle {
                fill: crate::skin_theme::rgba(self.fill),
                text: crate::skin_theme::rgba(self.text),
                scale: 0.62,
                weight: Some(600),
                radius_px: Some(4.0),
                icon: Some(kind.icon(self.text)),
                icon_round: false,
            },
        )
    }
}

/// What a marker chip stands for: its glyph and the hue of its stripe.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ChipKind {
    /// `[wait]`: a clock.
    Wait,
    /// `[pause]`: wait for continue, a play mark.
    Continue,
    /// `[page]`: a page break.
    Page,
    /// `[se]`: a note.
    Sound,
    /// `[expr]`, portraits and VTube Studio: a face.
    Expression,
    /// `[screenshake]`: a zigzag.
    Shake,
    /// A sticker or picture whose file is missing.
    Picture,
    /// `[at]`: a mention.
    Mention,
}

impl ChipKind {
    pub fn of(m: &Marker) -> Self {
        match m {
            Marker::Wait { .. } => Self::Wait,
            Marker::Pause { .. } => Self::Continue,
            Marker::Page => Self::Page,
            Marker::Sound { .. } => Self::Sound,
            Marker::Expression { .. } | Marker::Portrait { .. } | Marker::Vts(_) => {
                Self::Expression
            }
            Marker::ScreenShake { .. } => Self::Shake,
        }
    }

    /// The stripe's hue: pacing orange, sounds green, faces purple, shake
    /// pink, pictures slate, mentions blue.
    pub fn hue(self) -> Rgba8 {
        match self {
            Self::Wait | Self::Continue | Self::Page => Rgba8::rgb(237, 140, 51),
            Self::Sound => Rgba8::rgb(56, 168, 140),
            Self::Expression => Rgba8::rgb(140, 102, 217),
            Self::Shake => Rgba8::rgb(224, 97, 140),
            Self::Picture => Rgba8::rgb(115, 128, 148),
            Self::Mention => Rgba8::rgb(61, 133, 235),
        }
    }

    /// The glyph, as 24-unit SVG strokes (Tabler's grid).
    fn glyph(self) -> &'static str {
        match self {
            Self::Wait => r#"<circle cx="12" cy="12" r="8.5"/><path d="M12 7.5V12l3 2"/>"#,
            Self::Continue => r#"<path d="M8 5.5v13l10-6.5z" fill="INK"/>"#,
            Self::Page => r#"<path d="M5 4.5h14M5 19.5h14M12 8v8M9 13l3 3 3-3"/>"#,
            Self::Sound => {
                r#"<circle cx="7.5" cy="17" r="2.5"/><circle cx="17" cy="15" r="2.5"/><path d="M10 17V6l9.5-2v11"/>"#
            }
            Self::Expression => {
                r#"<circle cx="12" cy="12" r="8.5"/><path d="M9 10h.01M15 10h.01M9 14.5a4 4 0 0 0 6 0"/>"#
            }
            Self::Shake => r#"<path d="M3 12l3-5 4 10 4-10 4 10 3-5"/>"#,
            Self::Picture => {
                r#"<rect x="4" y="4" width="16" height="16" rx="2"/><path d="M4 16l5-5 5 5M14 14l2-2 4 4"/>"#
            }
            Self::Mention => {
                r#"<circle cx="12" cy="12" r="3.5"/><path d="M15.5 12v1.5a2.5 2.5 0 0 0 5 0V12a8.5 8.5 0 1 0-3.5 6.9"/>"#
            }
        }
    }

    /// The chip's picture: the hue as a stripe down its left edge and the
    /// glyph in `ink` beside it, as an SVG data URL.
    pub fn icon(self, ink: Rgba8) -> Arc<str> {
        type IconCache = Mutex<HashMap<(ChipKind, Rgba8), Arc<str>>>;
        static CACHE: LazyLock<IconCache> = LazyLock::new(Default::default);
        let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
        Arc::clone(cache.entry((self, ink)).or_insert_with(|| {
            let rgb = |c: Rgba8| format!("rgb({},{},{})", c.r, c.g, c.b);
            let (ink, hue) = (rgb(ink), rgb(self.hue()));
            let glyph = self.glyph().replace("INK", &ink);
            Arc::from(format!(
                "data:image/svg+xml,<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"48\" height=\"48\" viewBox=\"0 0 24 24\">\
                 <rect x=\"0\" y=\"0\" width=\"3\" height=\"24\" rx=\"1\" fill=\"{hue}\"/>\
                 <g transform=\"translate(6.5 3) scale(0.75)\" fill=\"none\" stroke=\"{ink}\" stroke-width=\"2.4\" stroke-linecap=\"round\" stroke-linejoin=\"round\">{glyph}</g></svg>"
            ))
        }))
    }
}

/// The smallest contrast between the `@` label's ink and its fill.
pub const MENTION_MIN: f32 = 4.5;

/// The `@` label's fill and ink. The skin's ink (white on the accent by
/// default) always stays: dark ink on a light accent turned into a smudge
/// under the line's drop shadow (rpg, night). When the ink does not reach
/// [`MENTION_MIN`] on the fill, the fill is deepened instead, toward the ink
/// that reads best on the label's own ink, just far enough that it does.
pub fn mention_colors(skin: &nanatype_theme::Skin) -> (Rgba8, Rgba8) {
    use crate::skin_theme::{accent_fg, contrast, on};
    let m = &skin.mention;
    let fill = skin.color(m.fill);
    let text = skin.color(m.text_color).with_alpha(255);
    let solid = fill.with_alpha(255);
    if contrast(text, solid) >= MENTION_MIN {
        return (fill, text);
    }
    let deeper = accent_fg(solid, text, on(text), MENTION_MIN);
    // Opaque: the ratio holds whatever the label is drawn over.
    (deeper.with_alpha(255), text)
}

impl Default for MentionLook {
    fn default() -> Self {
        Self::from_skin(&nanatype_theme::Skin::default())
    }
}

impl MentionLook {
    /// Inline labels in operator panels use the application palette.
    pub fn for_ui(chrome: impl Into<crate::ui::kit::theme::Chrome>) -> Self {
        let p = crate::ui::kit::theme::palette(chrome);
        let fill = crate::skin_theme::rgba8(p.surface);
        let accent = crate::skin_theme::rgba8(p.accent);
        let fill = fill.mix(accent, 0.16);
        let text = crate::skin_theme::on(fill);
        Self {
            fill: crate::skin_theme::rgba(fill),
            text: crate::skin_theme::rgba(text),
            scale: 0.82,
            avatar: true,
            markers: MarkerLook { fill, text },
        }
    }

    pub fn from_skin(skin: &nanatype_theme::Skin) -> Self {
        let m = &skin.mention;
        let (fill, text) = mention_colors(skin);
        Self {
            fill: crate::skin_theme::rgba(fill),
            text: crate::skin_theme::rgba(text),
            scale: if m.scale.is_finite() {
                m.scale.clamp(0.3, 2.0)
            } else {
                0.82
            },
            avatar: m.avatar,
            markers: MarkerLook::from_skin(skin),
        }
    }

    /// The label for `mention`, with its avatar when one has a URL.
    pub fn object(
        &self,
        id: u64,
        mention: &nanatype_model::Mention,
        urls: &HashMap<String, String>,
    ) -> RichObject {
        let icon = self
            .avatar
            .then_some(mention.user.avatar.as_ref())
            .flatten()
            .and_then(|a| urls.get(&a.to_string()))
            .map(|u| Arc::<str>::from(u.as_str()));
        RichObject::label(
            id,
            mention.alt(),
            RichLabelStyle {
                fill: self.fill,
                text: self.text,
                scale: self.scale,
                weight: Some(700),
                icon,
                ..RichLabelStyle::default()
            },
        )
    }
}

/// A picture the product animates itself, drawn from a host texture slot.
#[derive(Debug, Clone, PartialEq)]
pub struct AnimatedPicture {
    pub slot: String,
    pub width: u32,
    pub height: u32,
}

static ANIMATED: std::sync::RwLock<Option<HashMap<String, AnimatedPicture>>> =
    std::sync::RwLock::new(None);

/// Replace the pictures that animate (NanaType's decoded stickers), by URL.
/// Every other picture is a still image.
pub fn publish_animated(pictures: HashMap<String, AnimatedPicture>) {
    *ANIMATED.write().unwrap_or_else(|e| e.into_inner()) = Some(pictures);
}

fn animated_picture(url: &str) -> Option<AnimatedPicture> {
    ANIMATED
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()?
        .get(url)
        .cloned()
}

/// What converting a document needs to know about its surroundings.
pub struct Env<'a> {
    pub look: &'a Look,
    pub urls: &'a HashMap<String, String>,
    /// The editor's text: markers as labelled tags (which take room, so
    /// the editor may break a line where the display does not).
    pub editor: bool,
    pub locale: Locale,
}

pub fn align_to_rich(align: nanatype_model::ParagraphAlign) -> nana_ui_core::TextAlignSpec {
    match align {
        nanatype_model::ParagraphAlign::Start => nana_ui_core::TextAlignSpec::Start,
        nanatype_model::ParagraphAlign::Center => nana_ui_core::TextAlignSpec::Center,
        nanatype_model::ParagraphAlign::End => nana_ui_core::TextAlignSpec::End,
    }
}

pub fn align_from_rich(
    align: nana_ui_core::TextAlignSpec,
) -> Option<nanatype_model::ParagraphAlign> {
    match align {
        nana_ui_core::TextAlignSpec::Start | nana_ui_core::TextAlignSpec::Left => {
            Some(nanatype_model::ParagraphAlign::Start)
        }
        nana_ui_core::TextAlignSpec::Center => Some(nanatype_model::ParagraphAlign::Center),
        nana_ui_core::TextAlignSpec::End | nana_ui_core::TextAlignSpec::Right => {
            Some(nanatype_model::ParagraphAlign::End)
        }
        _ => None,
    }
}
