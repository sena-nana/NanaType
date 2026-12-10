//! The broadcast canvases a skin draws on and their logical sizes, apart from
//! the native windows that show them.

use std::collections::BTreeMap;

use nanatype_settings::{LyricsDisplayMode, NameSide, OverlaySettings, Settings};
use nanatype_theme::{
    ResolvedTemplate, Skin, TEMPLATE_DIALOGUE, TEMPLATE_HISTORY, TEMPLATE_LYRICS,
    TEMPLATE_NOW_PLAYING, TemplateSpec, resolve_template,
};

/// A surface the skin renderer lays out: the dialogue box, the history panel,
/// or the separate viewer danmaku panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Canvas {
    Display,
    Lyrics,
    History,
    Danmaku,
}

impl Canvas {
    /// The overlay settings of the window that shows this canvas.
    pub fn overlay(self, s: &Settings) -> &OverlaySettings {
        match self {
            Self::Display => &s.overlays.display,
            Self::Lyrics => &s.overlays.lyrics,
            Self::History => &s.overlays.history,
            Self::Danmaku => &s.overlays.danmaku,
        }
    }

    /// Vertical writing is the window's own switch; the skin only has to support it.
    pub fn vertical_text(self, s: &Settings, skin: &Skin) -> bool {
        skin.dialogue.responsive.is_some() && self.overlay(s).vertical_text
    }

    /// Whether the name plate closes vertical text on the left instead of
    /// heading it on the right.
    pub fn name_on_left(self, s: &Settings, skin: &Skin) -> bool {
        self.vertical_text(s, skin) && self.overlay(s).vertical_name_side == NameSide::Left
    }
}

/// Resolve the active template for the independent Lyrics window from
/// `overlays.lyrics.template`, else `lyrics.display_mode` (Classic is the
/// skin's dialogue box template).
pub fn resolve_lyrics_template<'a>(
    s: &Settings,
    skin: &'a Skin,
    external: Option<&'a BTreeMap<String, TemplateSpec>>,
) -> ResolvedTemplate<'a> {
    let standard = match s.lyrics.display_mode {
        LyricsDisplayMode::Classic => TEMPLATE_DIALOGUE,
        LyricsDisplayMode::NowPlaying => TEMPLATE_NOW_PLAYING,
        LyricsDisplayMode::Lyrics => TEMPLATE_LYRICS,
    };
    resolve_window_template(s.overlays.lyrics.template.as_deref(), standard, skin, external)
}

/// The overlay's `chosen` template, or `standard` when none is chosen or the
/// chosen one is not installed. Standard templates are built in, so this
/// always resolves.
pub fn resolve_window_template<'a>(
    chosen: Option<&str>,
    standard: &str,
    skin: &'a Skin,
    external: Option<&'a BTreeMap<String, TemplateSpec>>,
) -> ResolvedTemplate<'a> {
    chosen
        .filter(|id| !id.is_empty())
        .and_then(|id| resolve_template(id, skin, external))
        .or_else(|| resolve_template(standard, skin, external))
        .expect("standard templates are built in")
}

/// Logical size of `canvas` for the current skin, settings, and external
/// template registry.
pub fn size_of_with_templates(
    canvas: Canvas,
    skin: &Skin,
    s: &Settings,
    external: Option<&BTreeMap<String, TemplateSpec>>,
) -> (f32, f32) {
    let d = &skin.dialogue;
    let profile = s.skin.personalizations.get(&s.skin.id);
    let region = if profile.is_some() {
        d.region
    } else {
        s.skin.overrides.region.unwrap_or(d.region)
    };
    let pad = d.overscan * 2.0;
    let template_size = |id: &str| {
        resolve_template(id, skin, external).map(|resolved| {
            let tpad = resolved.spec.overscan * 2.0;
            (
                resolved.spec.default_size[0] + tpad,
                resolved.spec.default_size[1] + tpad,
            )
        })
    };
    match canvas {
        Canvas::Display => profile
            .map_or(s.overlays.display.size, |p| p.display.size)
            .map(|[w, h]| (w, h))
            .or_else(|| {
                s.overlays
                    .display
                    .template
                    .as_deref()
                    .filter(|id| !id.is_empty())
                    .or_else(|| {
                        skin.template_override_explicit(TEMPLATE_DIALOGUE)
                            .map(|_| TEMPLATE_DIALOGUE)
                    })
                    .and_then(template_size)
            })
            .unwrap_or((region[0] + pad, region[1] + pad)),
        Canvas::Lyrics => s
            .overlays
            .lyrics
            .size
            .map(|[w, h]| (w, h))
            .unwrap_or_else(|| {
                let spec = resolve_lyrics_template(s, skin, external).spec;
                let tpad = spec.overscan * 2.0;
                (spec.default_size[0] + tpad, spec.default_size[1] + tpad)
            }),
        Canvas::History => profile
            .map_or(s.overlays.history.size, |p| p.history.size)
            .map(|[w, h]| (w, h))
            .or_else(|| {
                s.overlays
                    .history
                    .template
                    .as_deref()
                    .filter(|id| !id.is_empty())
                    .or_else(|| {
                        skin.template_override_explicit(TEMPLATE_HISTORY)
                            .map(|_| TEMPLATE_HISTORY)
                    })
                    .and_then(template_size)
            })
            .unwrap_or((skin.history.width, skin.history.height)),
        Canvas::Danmaku => s
            .overlays
            .danmaku
            .size
            .map(|[w, h]| (w, h))
            .or_else(|| {
                s.overlays
                    .danmaku
                    .template
                    .as_deref()
                    .filter(|id| !id.is_empty())
                    .and_then(template_size)
            })
            .unwrap_or((skin.history.width, skin.history.height)),
    }
}

/// Logical size of `canvas` for the current skin and settings.
pub fn size_of(canvas: Canvas, skin: &Skin, s: &Settings) -> (f32, f32) {
    size_of_with_templates(canvas, skin, s, None)
}
