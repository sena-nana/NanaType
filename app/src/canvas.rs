//! The broadcast canvases a skin draws on and their logical sizes, apart from
//! the native windows that show them.

use nanatype_settings::{NameSide, OverlaySettings, Settings};
use nanatype_theme::Skin;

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

/// Logical size of `canvas` for the current skin and settings.
pub fn size_of(canvas: Canvas, skin: &Skin, s: &Settings) -> (f32, f32) {
    let d = &skin.dialogue;
    let profile = s.skin.personalizations.get(&s.skin.id);
    let region = if profile.is_some() {
        d.region
    } else {
        s.skin.overrides.region.unwrap_or(d.region)
    };
    let pad = d.overscan * 2.0;
    match canvas {
        Canvas::Display => profile
            .map_or(s.overlays.display.size, |p| p.display.size)
            .map(|[w, h]| (w, h))
            .unwrap_or((region[0] + pad, region[1] + pad)),
        Canvas::Lyrics => s
            .overlays
            .lyrics
            .size
            .map(|[w, h]| (w, h))
            .unwrap_or((d.region[0] + pad, d.region[1] + pad)),
        Canvas::History => profile
            .map_or(s.overlays.history.size, |p| p.history.size)
            .map(|[w, h]| (w, h))
            .unwrap_or((skin.history.width, skin.history.height)),
        Canvas::Danmaku => s
            .overlays
            .danmaku
            .size
            .map(|[w, h]| (w, h))
            .unwrap_or((skin.history.width, skin.history.height)),
    }
}
