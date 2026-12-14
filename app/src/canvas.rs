//! The broadcast canvases a skin draws on and their logical sizes, apart from
//! the native windows that show them.

use std::collections::BTreeMap;

use nanatype_settings::{NameSide, OverlaySettings, Settings};
use nanatype_theme::{
    ResolvedTemplate, Skin, TEMPLATE_DANMAKU, TEMPLATE_DIALOGUE, TEMPLATE_HISTORY, TemplateSpec,
    resolve_template,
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

    /// The template this canvas shows when its overlay chooses none: the
    /// skin's dialogue box, or its message log.
    pub fn standard_template(self) -> &'static str {
        match self {
            Self::Display | Self::Lyrics => TEMPLATE_DIALOGUE,
            Self::History => TEMPLATE_HISTORY,
            Self::Danmaku => TEMPLATE_DANMAKU,
        }
    }

    /// The template this canvas renders: its overlay's choice, or the
    /// standard one when none is chosen or the chosen one is not installed.
    pub fn template<'a>(
        self,
        s: &Settings,
        skin: &'a Skin,
        external: Option<&'a BTreeMap<String, TemplateSpec>>,
    ) -> ResolvedTemplate<'a> {
        let overlay = self.overlay(s);
        resolve_window_template(
            overlay.template.as_deref(),
            self.standard_template(),
            skin,
            external,
            overlay.force_universal_template,
        )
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

/// Resolve `template_id` for an overlay against `skin`, `external`, and
/// built-in templates. When `force_universal` is `true`, skin `overrides`
/// templates (such as a skin's custom `now_playing.vue`) are bypassed in
/// favor of the universal external or built-in template.
pub fn resolve_overlay_template<'a>(
    template_id: &str,
    skin: &'a Skin,
    external: Option<&'a BTreeMap<String, TemplateSpec>>,
    force_universal: bool,
) -> Option<ResolvedTemplate<'a>> {
    if !force_universal {
        return resolve_template(template_id, skin, external);
    }
    let ds = skin.effective_design_system();
    let lookup_universal = |id: &str| {
        external
            .and_then(|map| map.get(id))
            .or_else(|| nanatype_theme::builtin_templates().get(id))
            .map(|spec| ResolvedTemplate {
                id: id.to_owned(),
                spec,
                design_system: ds,
                from_skin_override: false,
            })
    };
    if let Some(resolved) = lookup_universal(template_id) {
        return Some(resolved);
    }
    if let Some(spec) = skin.templates.get(template_id) {
        if let Some(base_id) = spec.overrides.as_deref()
            && let Some(resolved) = lookup_universal(base_id)
        {
            return Some(resolved);
        }
        return Some(ResolvedTemplate {
            id: template_id.to_owned(),
            spec,
            design_system: ds,
            from_skin_override: false,
        });
    }
    None
}

/// The overlay's `chosen` template, or `standard` when none is chosen or the
/// chosen one is not installed, honoring `force_universal` to bypass skin
/// override templates when requested. Standard templates are built in, so this
/// always resolves.
pub fn resolve_window_template<'a>(
    chosen: Option<&str>,
    standard: &str,
    skin: &'a Skin,
    external: Option<&'a BTreeMap<String, TemplateSpec>>,
    force_universal: bool,
) -> ResolvedTemplate<'a> {
    chosen
        .filter(|id| !id.is_empty())
        .and_then(|id| resolve_overlay_template(id, skin, external, force_universal))
        .or_else(|| resolve_overlay_template(standard, skin, external, force_universal))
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
    let region = d.region;
    let pad = d.overscan * 2.0;
    let template_size = |id: &str, force_universal: bool| {
        resolve_overlay_template(id, skin, external, force_universal).map(|resolved| {
            let tpad = resolved.spec.overscan * 2.0;
            (
                resolved.spec.default_size[0] + tpad,
                resolved.spec.default_size[1] + tpad,
            )
        })
    };
    // A window takes its template's size once it has one of its own: chosen
    // for the overlay, forced universal, or supplied by the skin.
    let own_template_size = |skin_supplies: bool| {
        let overlay = canvas.overlay(s);
        let force_universal = overlay.force_universal_template;
        overlay
            .template
            .as_deref()
            .filter(|id| !id.is_empty())
            .or_else(|| (!force_universal && skin_supplies).then_some(canvas.standard_template()))
            .and_then(|id| template_size(id, force_universal))
    };
    let supplied = |id: &str| skin.template_override(id).is_some();
    let sized = |size: Option<[f32; 2]>| size.map(|[w, h]| (w, h));
    match canvas {
        Canvas::Display => sized(profile.map_or(s.overlays.display.size, |p| p.display.size))
            .or_else(|| own_template_size(supplied(TEMPLATE_DIALOGUE)))
            .unwrap_or((region[0] + pad, region[1] + pad)),
        Canvas::Lyrics => sized(s.overlays.lyrics.size).unwrap_or_else(|| {
            let spec = canvas.template(s, skin, external).spec;
            let tpad = spec.overscan * 2.0;
            (spec.default_size[0] + tpad, spec.default_size[1] + tpad)
        }),
        Canvas::History => sized(profile.map_or(s.overlays.history.size, |p| p.history.size))
            .or_else(|| own_template_size(supplied(TEMPLATE_HISTORY)))
            .unwrap_or((skin.history.width, skin.history.height)),
        Canvas::Danmaku => sized(s.overlays.danmaku.size)
            .or_else(|| own_template_size(supplied(TEMPLATE_DANMAKU)))
            .unwrap_or((skin.history.width, skin.history.height)),
    }
}

/// Logical size of `canvas` for the current skin and settings.
pub fn size_of(canvas: Canvas, skin: &Skin, s: &Settings) -> (f32, f32) {
    size_of_with_templates(canvas, skin, s, None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use nanatype_theme::{SkinRegistry, TEMPLATE_NOW_PLAYING};

    #[test]
    fn force_universal_template_bypasses_skin_override_template() {
        let registry = SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
        let night = registry.load("nanatype.night").unwrap().skin;
        let builtin_np = nanatype_theme::builtin_templates()
            .get(TEMPLATE_NOW_PLAYING)
            .expect("built-in now_playing exists");

        // Default policy resolves the skin's custom override (`nanatype.night`).
        let overridden =
            resolve_overlay_template(TEMPLATE_NOW_PLAYING, &night, None, false).unwrap();
        assert!(overridden.from_skin_override);
        assert_ne!(overridden.spec, builtin_np);

        // `force_universal_template = true` bypasses the skin override and uses the built-in template.
        let forced = resolve_overlay_template(TEMPLATE_NOW_PLAYING, &night, None, true).unwrap();
        assert!(!forced.from_skin_override);
        assert_eq!(forced.spec, builtin_np);

        // Lyrics overlay resolution honors `overlays.lyrics.force_universal_template`.
        let mut settings = Settings::default();
        settings.overlays.lyrics.template = Some(TEMPLATE_NOW_PLAYING.to_owned());
        let default_lyrics = Canvas::Lyrics.template(&settings, &night, None);
        assert!(default_lyrics.from_skin_override);

        settings.overlays.lyrics.force_universal_template = true;
        let forced_lyrics = Canvas::Lyrics.template(&settings, &night, None);
        assert!(!forced_lyrics.from_skin_override);
        assert_eq!(forced_lyrics.spec, builtin_np);
    }
}
