//! Skin preparation and the colour maths skins and chrome share. The
//! application theme itself lives in [`crate::ui::kit::theme`]: only content
//! boxes use skin colours; operator controls use the app's tokens.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use nana_ui::theme::SemanticColor;
use nanatype_model::Rgba8;
use nanatype_settings::{ChromeMode, SkinOverrides};
use nanatype_skin::{FontSpec, PreparedSkin, Skin, SkinLoweringOptions, SurfaceTextOverrides};

fn lowering_options(
    profile: Option<&nanatype_settings::SkinPersonalization>,
) -> SkinLoweringOptions {
    let Some(p) = profile else {
        return SkinLoweringOptions::default();
    };
    let text = |surface: &nanatype_settings::SurfacePersonalization| SurfaceTextOverrides {
        font_family: p.font_family.clone(),
        text_size: surface.text_size,
        line_height: surface.line_height,
        text_color: p.palette.text,
    };
    SkinLoweringOptions {
        box_color: p.palette.surface,
        name_color: p.palette.secondary,
        accent: p.palette.accent,
        overflow: p.overflow,
        overflow_auto_ms: p.overflow_auto_ms,
        params: (!p.params.is_empty()).then(|| p.params.clone()),
        name_visible: p.name_visible,
        name_scale: p.name_scale,
        decor_scale: p.decor_scale,
        display_text: text(p.display()),
        history_text: text(p.history()),
    }
}

/// The colours and overflow skin `id`'s profile sets over it.
pub fn overrides_for(settings: &nanatype_settings::Settings, id: &str) -> SkinOverrides {
    settings
        .skin
        .personalizations
        .get(id)
        .map(|p| p.overrides())
        .unwrap_or_default()
}

/// `skin` with the typography a component set for itself, `surface`, on both
/// its dialogue and history text. The shared font family stays whatever the
/// profile already applied.
pub fn with_surface(
    skin: &PreparedSkin,
    surface: &nanatype_settings::SurfacePersonalization,
) -> Option<PreparedSkin> {
    if surface.is_empty() {
        return None;
    }
    let opts = SkinLoweringOptions {
        display_text: SurfaceTextOverrides {
            font_family: None,
            text_size: surface.text_size,
            line_height: surface.line_height,
            text_color: None,
        },
        history_text: SurfaceTextOverrides {
            font_family: None,
            text_size: surface.text_size,
            line_height: surface.line_height,
            text_color: None,
        },
        ..Default::default()
    };
    Some(nanatype_skin::lower_skin(skin, &opts, env!("CARGO_PKG_VERSION")).0)
}

/// The skin with the palette and overflow of `o` applied.
pub fn with_overrides(skin: &PreparedSkin, o: &SkinOverrides) -> PreparedSkin {
    if o.is_empty() {
        return skin.clone();
    }
    let text = SurfaceTextOverrides {
        text_color: o.palette.text,
        ..Default::default()
    };
    let opts = SkinLoweringOptions {
        box_color: o.palette.surface,
        name_color: o.palette.secondary,
        accent: o.palette.accent,
        overflow: o.overflow,
        overflow_auto_ms: o.overflow_auto_ms,
        display_text: text.clone(),
        history_text: text,
        ..Default::default()
    };
    nanatype_skin::lower_skin(skin, &opts, env!("CARGO_PKG_VERSION")).0
}

/// Resolve dialogue layout for `size` via [`PreparedSkin::resolve_dialogue`] and apply
/// user overrides once after layout selection, without cloning the full [`PreparedSkin`]
/// or looping over `responsive.layouts_mut()`. The name plate's visibility and
/// scale come from `skin`, which [`personalized`] gave its own skin's values.
pub fn resolve_dialogue(
    skin: &PreparedSkin,
    size: (f32, f32),
    o: &SkinOverrides,
) -> nanatype_skin::ResolvedDialogue {
    let mut resolved = skin.resolve_dialogue(size);
    let single_line = skin.dialogue.overflow.unwrapped();
    let nameplate_from_responsive = skin.dialogue.responsive.as_ref().is_some_and(|spec| {
        if single_line {
            return spec.single_line.nameplate.is_some();
        }
        let portrait = nanatype_skin::dialogue_is_portrait(skin, [size.0, size.1]);
        let variant = if portrait {
            &spec.portrait
        } else {
            &spec.landscape
        };
        variant.nameplate.is_some()
            || spec.rules.iter().any(|rule| {
                size.0 <= rule.max_width
                    && size.1 <= rule.max_height
                    && rule.portrait.is_none_or(|v| v == portrait)
                    && rule.layout.nameplate.is_some()
            })
    });
    let d = &mut resolved.dialogue;
    if let Some(c) = o.palette.surface {
        d.box_.color = c;
        d.box_.shape.gradient = None;
        d.box_.shape.material = None;
        d.box_.frame = None;
        d.shader_effects
            .retain(|e| e.target != nanatype_pkg::ShaderTarget::Artwork);
    }
    if let Some(c) = o.palette.secondary {
        d.nameplate.color = c;
        d.nameplate.shape.gradient = None;
    }
    if let Some(c) = o.palette.accent {
        d.continue_.color = c;
    }
    if skin.speaker_decor_hidden {
        d.nameplate.visible = false;
    }
    if nameplate_from_responsive && let Some(k) = skin.name_scale {
        nanatype_skin::scale_nameplate(&mut d.nameplate, k);
    }
    if single_line {
        d.nameplate.visible = false;
        d.portrait.visible = false;
        d.reply.visible = false;
    }
    resolved
}

/// Resolve one skin's saved body settings without changing its source manifest.
pub fn personalized(
    base: &PreparedSkin,
    settings: &nanatype_settings::Settings,
    id: &str,
) -> PreparedSkin {
    personalized_with_diagnostics(base, settings, id).0
}

/// [`personalized`], with warnings for saved param values the skin refused.
/// Param values, overrides, and profile text settings are lowered in one pure
/// Stage-2 pass via [`nanatype_skin::lower_skin`].
pub fn personalized_with_diagnostics(
    base: &PreparedSkin,
    settings: &nanatype_settings::Settings,
    id: &str,
) -> (PreparedSkin, Vec<nanatype_pkg::SkinDiagnostic>) {
    let profile = settings.skin.personalizations.get(id);
    let opts = lowering_options(profile);
    nanatype_skin::lower_skin(base, &opts, env!("CARGO_PKG_VERSION"))
}

/// `skin` as a window draws it: a single-line subtitle bar (ticker overflow,
/// which picks the skin's `responsive.single_line` layout) when the window's
/// template asks for one (`<DisplayTrack single-line>`), else with `restore`,
/// the overflow the skin has for every other template. Unchanged skins are
/// shared, not cloned.
pub fn for_window(
    skin: std::sync::Arc<PreparedSkin>,
    single_line: bool,
    restore: nanatype_model::Overflow,
) -> std::sync::Arc<PreparedSkin> {
    let want = if single_line {
        nanatype_model::Overflow::Ticker
    } else {
        restore
    };
    if skin.dialogue.overflow == want {
        return skin;
    }
    let mut next = (*skin).clone();
    next.dialogue.overflow = want;
    std::sync::Arc::new(next)
}

/// The skin as drawn: the user's personalisation applied, and each font
/// role's family resolved. `bundled` are the families registered from the
/// skin's own font files (body, name, accent), which always come first.
/// `language` is the UI locale tag: roles the skin leaves at the default
/// stack take that language's system stack, and roles with their own stack
/// keep it first and fall back to the language's faces after it.
pub fn prepare(
    base: &PreparedSkin,
    overrides: &SkinOverrides,
    bundled: &[Option<String>; 3],
    language: &str,
) -> PreparedSkin {
    let mut skin = with_overrides(base, overrides);
    if let Some(latin) = &mut skin.fonts.latin {
        if let Some(family) = latin
            .file
            .as_deref()
            .and_then(nanatype_skin::builtin_font)
            .and_then(nanatype_skin::font_family)
        {
            if latin.families.first() != Some(&family) {
                latin.families.insert(0, family);
            }
        } else if latin
            .file
            .as_deref()
            .is_none_or(nanatype_skin::is_builtin_font)
            && let Some(i) = latin.families.iter().position(|f| installed(f))
        {
            let family = latin.families.remove(i);
            latin.families.insert(0, family);
        }
    }
    let locale_stack = FontSpec::locale_families(language);
    for (spec, family) in skin.fonts.roles_mut().into_iter().zip(bundled) {
        if spec.is_default_stack() {
            spec.families = locale_stack.clone();
        } else {
            for f in &locale_stack {
                if !spec.families.iter().any(|g| g.eq_ignore_ascii_case(f)) {
                    spec.families.push(f.clone());
                }
            }
        }
        if let Some(family) = family {
            // Registered just now, so the installed cache may not know it
            // yet; it always comes first.
            spec.families.insert(0, family.clone());
            continue;
        }
        // NanaUI takes a single family name, so the fallback list is resolved
        // here: the first installed family goes first.
        if let Some(i) = spec.families.iter().position(|f| installed(f))
            && i > 0
        {
            let family = spec.families.remove(i);
            spec.families.insert(0, family);
        }
    }
    skin
}

/// Whether the skin's dialogue text will be drawn in a stand-in font: it
/// names its own body families, none of them is available ([`available`]),
/// and it brings no font file this build can use (its own, or an embedded
/// `builtin:` one). Skins on the default system stack never are.
pub fn uses_fallback_font(skin: &Skin) -> bool {
    let body = &skin.fonts.body;
    if body.is_default_stack() {
        return false;
    }
    // A manifest path is only intent, not proof that register_fonts accepted
    // the bytes. The prepared family list is the runtime registration result;
    // use it to detect malformed/missing custom fonts and show the fallback
    // notice instead of silently relying on an unrelated system face.
    !body.families.iter().any(|f| available(f))
}

/// The families NanaUI embeds itself (its UI face), always there to shape
/// with whatever is installed.
pub const NANA_UI_FAMILIES: &[&str] = &[nana_ui_core::fonts::UI_FONT_FAMILY];

/// Single bounded process-wide cache of whether a font family resolves to itself
/// when shaped (rather than falling back to another face).
static FONT_AVAILABILITY: LazyLock<Mutex<HashMap<String, bool>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// Whether text asked for in `family` is drawn in that family: one NanaUI
/// embeds ([`NANA_UI_FAMILIES`]), or one installed on this system.
pub fn available(family: &str) -> bool {
    let trimmed = family.trim();
    if trimmed.is_empty() {
        return false;
    }
    NANA_UI_FAMILIES
        .iter()
        .any(|f| f.eq_ignore_ascii_case(trimmed))
        || installed(trimmed)
}

/// Whether the text engine shapes with `family` itself rather than a
/// fallback. Cached in [`FONT_AVAILABILITY`]: the answer only changes when
/// fonts are installed.
fn installed(family: &str) -> bool {
    const MAX_ENTRIES: usize = 256;
    let key = family.to_lowercase();
    let mut cache = FONT_AVAILABILITY.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(found) = cache.get(&key) {
        return *found;
    }
    // Family names can come from skin metadata. Bound this process-lifetime
    // cache so arbitrary names cannot grow it forever; clearing also lets a
    // newly registered font be observed after the next lookup cycle.
    if cache.len() >= MAX_ENTRIES {
        cache.clear();
    }
    let found = nana_ui::shaped_face_families(family, "Aa字")
        .iter()
        .any(|f| f.eq_ignore_ascii_case(family));
    cache.insert(key, found);
    found
}

pub fn rgba(c: Rgba8) -> [f32; 4] {
    [
        f32::from(c.r) / 255.0,
        f32::from(c.g) / 255.0,
        f32::from(c.b) / 255.0,
        f32::from(c.a) / 255.0,
    ]
}

/// WCAG contrast ratio between two opaque colours.
pub fn contrast(a: Rgba8, b: Rgba8) -> f32 {
    a.contrast(b)
}

/// The foreground that reads best on `bg`: the dark ink or white, whichever
/// has the higher contrast ratio. Mid-tone backgrounds where the soft ink
/// cannot reach 4.5:1 fall back to pure black, which always can.
pub fn on(bg: Rgba8) -> Rgba8 {
    let ink = Rgba8::rgb(16, 22, 32);
    let (dark, light) = (contrast(ink, bg), contrast(Rgba8::WHITE, bg));
    if dark < light {
        Rgba8::WHITE
    } else if dark >= 4.5 {
        ink
    } else {
        Rgba8::BLACK
    }
}

/// The accent as a foreground on `surface` (focus rings, soft-fill text,
/// slider and switch marks): the accent itself when it already reaches
/// `min`:1, otherwise mixed toward `text` just far enough that it does.
pub fn accent_fg(accent: Rgba8, surface: Rgba8, text: Rgba8, min: f32) -> Rgba8 {
    if contrast(accent, surface) >= min {
        return accent;
    }
    (1..=20)
        .map(|i| accent.mix(text, i as f32 / 20.0))
        .find(|c| contrast(*c, surface) >= min)
        .unwrap_or(text)
}

pub fn rgba8(c: SemanticColor) -> Rgba8 {
    let b = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    Rgba8::rgb(b(c.r), b(c.g), b(c.b))
}

pub fn rgba8_from_f32([r, g, b, a]: [f32; 4]) -> Rgba8 {
    let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    Rgba8::rgba(q(r), q(g), q(b), q(a)) // design-tokens: data
}

pub fn dark_mode(mode: ChromeMode, system_dark: bool) -> bool {
    match mode {
        ChromeMode::System => system_dark,
        ChromeMode::Light => false,
        ChromeMode::Dark => true,
    }
}

/// CIE L* (0–100) of an opaque colour: the lightness step a reader sees.
pub fn lightness(c: Rgba8) -> f32 {
    let y = c.luminance();
    if y > 216.0 / 24389.0 {
        116.0 * y.cbrt() - 16.0
    } else {
        y * 24389.0 / 27.0
    }
}

/// How far a colour is from grey, 0–1 (sRGB channel spread).
pub fn chroma(c: Rgba8) -> f32 {
    let hi = c.r.max(c.g).max(c.b);
    let lo = c.r.min(c.g).min(c.b);
    f32::from(hi - lo) / 255.0
}

#[cfg(test)]
mod tests {
    #[test]
    fn name_plate_and_ornaments_scale_and_the_plate_hides() {
        use nanatype_template::{DecorSpec, Edges, Len};
        let mut skin = nanatype_skin::PreparedSkin::default();
        skin.dialogue.nameplate.offset = [8.0, -12.0];
        skin.dialogue.decor = vec![
            DecorSpec {
                size: [Len::Px(16.0), Len::Percent(10.0)],
                offset: [4.0, 2.0],
                ..Default::default()
            },
            DecorSpec {
                inset: Some(Edges::all(1.0)),
                ..Default::default()
            },
        ];
        let size = skin.dialogue.nameplate.size;
        let mut settings = nanatype_settings::Settings::default();
        settings.skin.personalizations.insert(
            "test".into(),
            nanatype_settings::SkinPersonalization {
                name_visible: Some(false),
                name_scale: Some(2.0),
                decor_scale: Some(0.5),
                ..Default::default()
            },
        );
        let out = super::personalized(&skin, &settings, "test");
        let plate = &out.dialogue.nameplate;
        assert!(!plate.visible);
        assert!(out.speaker_decor_hidden);
        assert_eq!(plate.size, size * 2.0);
        assert_eq!(plate.offset, [16.0, -24.0]);
        let decor = &out.dialogue.decor;
        assert_eq!(decor[0].size, [Len::Px(8.0), Len::Percent(5.0)]);
        assert_eq!(decor[0].offset, [2.0, 1.0]);
        // One stretched along the box's edges keeps following the box.
        assert_eq!(decor[1], skin.dialogue.decor[1]);
        assert_eq!(super::with_overrides(&skin, &Default::default()), skin);
    }

    #[test]
    fn skin_style_is_shared_while_display_size_stays_with_its_component() {
        let skin = nanatype_skin::PreparedSkin::default();
        let color = nanatype_model::Rgba8::rgb(10, 20, 30);
        let mut settings = nanatype_settings::Settings::default();
        let mut profile = nanatype_settings::SkinPersonalization {
            font_family: Some("Consolas".into()),
            palette: nanatype_settings::SkinPalette {
                text: Some(color),
                ..Default::default()
            },
            ..Default::default()
        };
        profile
            .surface_mut(nanatype_settings::SURFACE_DISPLAY)
            .text_size = Some(33.0);
        settings
            .skin
            .personalizations
            .insert("test".into(), profile);
        let own = super::personalized(&skin, &settings, "test");
        assert_eq!(own.dialogue.text.size, 33.0);
        assert_eq!(own.history.text.size, skin.history.text.size);
        assert_eq!(own.dialogue.text.font_family.as_deref(), Some("Consolas"));
        assert_eq!(own.history.text.font_family.as_deref(), Some("Consolas"));
        assert_eq!(own.dialogue.text.color, color);
        assert_eq!(own.history.text.color, color);
        assert_eq!(own.dialogue.nameplate, skin.dialogue.nameplate);
    }

    #[test]
    fn saved_body_settings_are_independent_per_skin() {
        let skin = nanatype_skin::PreparedSkin::default();
        let mut settings = nanatype_settings::Settings::default();
        let plain = super::personalized(&skin, &settings, "test");
        let mut p = nanatype_settings::SkinPersonalization::default();
        p.font_family = Some("Consolas".into());
        p.surface_mut(nanatype_settings::SURFACE_DISPLAY).text_size = Some(72.0);
        p.surface_mut(nanatype_settings::SURFACE_DISPLAY)
            .line_height = Some(2.0);
        settings.skin.personalizations.insert("test".into(), p);
        let custom = super::personalized(&skin, &settings, "test");
        assert_eq!(custom.dialogue.text.size, 72.0);
        assert_eq!(custom.dialogue.text.line_height, 2.0);
        assert_eq!(
            custom.dialogue.text.font_family.as_deref(),
            Some("Consolas")
        );
        assert_eq!(custom.history.text.size, skin.history.text.size);
        assert_eq!(custom.history.text.font_family.as_deref(), Some("Consolas"));
        assert_eq!(custom.dialogue.nameplate, skin.dialogue.nameplate);
        assert_eq!(custom.history.name_size, skin.history.name_size);
        assert_eq!(super::personalized(&skin, &settings, "other"), plain);
    }

    #[test]
    fn each_skin_keeps_its_own_name_plate_and_ornament_settings() {
        let mut skin = nanatype_skin::PreparedSkin::default();
        skin.dialogue.nameplate.visible = true;
        let size = skin.dialogue.nameplate.size;
        let mut settings = nanatype_settings::Settings::default();
        settings.skin.personalizations.insert(
            "hidden".into(),
            nanatype_settings::SkinPersonalization {
                name_visible: Some(false),
                name_scale: Some(2.0),
                ..Default::default()
            },
        );
        let hidden = super::personalized(&skin, &settings, "hidden");
        assert!(!hidden.dialogue.nameplate.visible);
        assert_eq!(hidden.dialogue.nameplate.size, size * 2.0);
        settings.skin.personalizations.insert(
            "mine".into(),
            nanatype_settings::SkinPersonalization {
                name_scale: Some(0.5),
                decor_scale: Some(1.5),
                ..Default::default()
            },
        );
        let mine = super::personalized(&skin, &settings, "mine");
        assert!(mine.dialogue.nameplate.visible);
        assert!(!mine.speaker_decor_hidden);
        assert_eq!(mine.dialogue.nameplate.size, size * 0.5);
        assert_eq!(mine.name_scale, Some(0.5));
        assert_eq!(mine.decor_scale, Some(1.5));
        // Layout resolution reads the skin each profile prepared.
        let resolved = super::resolve_dialogue(
            &mine,
            (920.0, 220.0),
            &super::overrides_for(&settings, "mine"),
        );
        assert!(resolved.dialogue.nameplate.visible);
        let resolved = super::resolve_dialogue(&hidden, (920.0, 220.0), &Default::default());
        assert!(!resolved.dialogue.nameplate.visible);
    }

    use super::*;
    use nanatype_pkg::SkinOrigin;
    use nanatype_skin::SkinRegistry;

    #[test]
    fn a_skin_is_flagged_only_when_none_of_its_body_fonts_is_available() {
        let mut skin = Skin::default();
        // The default system stack is never flagged.
        assert!(!uses_fallback_font(&skin));
        skin.fonts.body.families = vec!["No Such Font 7f3a".into(), "Nor This 7f3b".into()];
        assert!(uses_fallback_font(&skin));
        // A built-in font this build does not embed still falls back.
        skin.fonts.body.file = Some("builtin:fonts/NotInThisBuild.ttf".into());
        assert!(uses_fallback_font(&skin));
        // A skin path is only metadata; registration must report a usable
        // family before the fallback warning can be suppressed.
        skin.fonts.body.file = Some("fonts/own.ttf".into());
        assert!(uses_fallback_font(&skin));
        // Installed: NanaUI registers Noto Sans SC itself.
        skin.fonts.body.file = None;
        skin.fonts.body.families = vec!["Noto Sans SC".into()];
        assert!(!uses_fallback_font(&skin));
        // A later family that is available is enough: it is what the text
        // is drawn in, not a stand-in.
        skin.fonts.body.families = vec!["No Such Font 7f3a".into(), "noto sans sc".into()];
        assert!(!uses_fallback_font(&skin));
    }

    #[test]
    fn nana_ui_embedded_families_are_always_available() {
        for f in NANA_UI_FAMILIES {
            assert!(available(f), "{f}");
        }
        assert!(!available("No Such Font 7f3a"));
    }

    #[test]
    fn personal_colours_reach_the_scene_design_system() {
        // `night` declares a Schema 4 design system; `vanilla` lowers one
        // from the skin's sections. Scene templates read only the design system, so
        // personal colours must land there for both.
        use nanatype_template::ThemeColor;
        let reg = SkinRegistry::new(None, "test");
        let box_color = nanatype_model::Rgba8::rgb(12, 34, 56);
        let text_color = nanatype_model::Rgba8::rgb(200, 10, 20);
        let accent = nanatype_model::Rgba8::rgb(4, 5, 6);
        let secondary = nanatype_model::Rgba8::rgb(7, 8, 9);
        let mut settings = nanatype_settings::Settings::default();
        let mut profile = nanatype_settings::SkinPersonalization {
            palette: nanatype_settings::SkinPalette {
                text: Some(text_color),
                accent: Some(accent),
                surface: Some(box_color),
                secondary: Some(secondary),
            },
            ..Default::default()
        };
        profile
            .surface_mut(nanatype_settings::SURFACE_DISPLAY)
            .text_size = Some(41.0);
        for id in ["nanatype.night", "nanatype.vanilla"] {
            let skin = reg.load(id).expect("builtin skin loads").skin;
            settings
                .skin
                .personalizations
                .insert(id.into(), profile.clone());
            let personal = super::personalized(&skin, &settings, id);
            let ds = personal.effective_design_system();
            assert_eq!(
                ds.surfaces.primary.color,
                ThemeColor::Rgba(box_color),
                "{id}"
            );
            assert_eq!(
                ds.typography.body.color,
                ThemeColor::Rgba(text_color),
                "{id}"
            );
            assert_eq!(ds.palette.accent, accent, "{id}");
            assert_eq!(ds.surfaces.pill.color, ThemeColor::Rgba(secondary), "{id}");
            assert_eq!(ds.typography.body.size, 41.0, "{id}");
        }
    }

    #[test]
    fn echo_skins_are_not_flagged() {
        // Their stacks end in NanaUI's own Noto Sans SC, so their text never
        // shows in a stand-in, whatever is installed.
        let reg = SkinRegistry::new(None, "test");
        for id in [
            "nanatype.echo_vanilla",
            "nanatype.echo_glass",
            "nanatype.echo_bubble",
            "nanatype.echo_void",
        ] {
            let skin = reg.load(id).expect("builtin skin loads").skin;
            assert!(
                skin.fonts
                    .body
                    .families
                    .iter()
                    .any(|f| NANA_UI_FAMILIES.iter().any(|n| n.eq_ignore_ascii_case(f))),
                "{id} lists a NanaUI family"
            );
            assert!(!uses_fallback_font(&skin), "{id}");
        }
    }

    #[test]
    fn a_registered_bundled_family_stays_first() {
        let mut skin = PreparedSkin::default();
        skin.fonts.body.families = vec!["Noto Sans SC".into(), "SimSun".into()];
        let bundled = [Some("Bundled Face 7f3a".to_owned()), None, None];
        let prepared = prepare(&skin, &SkinOverrides::default(), &bundled, "zh-CN");
        // Not moved behind the installed Noto Sans SC.
        assert_eq!(
            prepared.fonts.body.families[..2],
            ["Bundled Face 7f3a", "Noto Sans SC"]
        );
    }

    #[test]
    fn on_accent_text_reaches_4_5_for_every_builtin_skin() {
        let reg = SkinRegistry::new(None, "test");
        let mut n = 0;
        for e in reg
            .entries()
            .iter()
            .filter(|e| matches!(e.origin, SkinOrigin::Builtin))
        {
            let skin = reg.load(&e.id).expect("builtin skin loads").skin;
            let accent = skin.palette().accent;
            let r = contrast(on(accent), accent);
            assert!(r >= 4.5, "{}: on(accent) is {r:.2}:1", e.id);
            n += 1;
        }
        assert!(n >= 25);
    }

    #[test]
    fn builtin_content_colors_are_readable() {
        let reg = SkinRegistry::new(None, "test");
        for e in reg.entries() {
            let skin = reg.load(&e.id).expect("skin loads").skin;
            let c = skin.palette();
            let r = contrast(c.text, c.surface);
            assert!(r >= 4.5, "{}: content text on surface is {r:.2}:1", e.id);
            for min in [3.0, 4.5] {
                let fg = accent_fg(c.accent, c.surface, c.text, min);
                let r = contrast(fg, c.surface);
                assert!(r >= min, "{}: accent_fg {r:.2}:1 < {min}", e.id);
            }
        }
    }

    #[test]
    fn new_streaming_nameplates_have_readable_foregrounds() {
        let reg = SkinRegistry::new(None, "test");
        for name in [
            "gothic",
            "celestial",
            "forest",
            "tidal",
            "lantern",
            "citrus",
        ] {
            let skin = reg.load(&format!("nanatype.{name}")).unwrap().skin;
            let p = &skin.dialogue.nameplate;
            assert!(
                contrast(p.text_color, p.color) >= 4.5,
                "{name}: nameplate contrast"
            );
            if let Some(gradient) = &p.shape.gradient {
                for (position, color) in &gradient.stops {
                    assert!(
                        contrast(p.text_color, skin.color(*color)) >= 4.5,
                        "{name}: nameplate gradient contrast at {position}"
                    );
                }
            }
        }
    }

    #[test]
    fn single_line_template_forces_ticker_without_erasing_overflow_override() {
        use nanatype_model::Overflow;
        use std::sync::Arc;

        let skin = PreparedSkin::default();
        let mut settings = nanatype_settings::Settings::default();
        settings.skin.personalizations.insert(
            "test".into(),
            nanatype_settings::SkinPersonalization {
                overflow: Some(Overflow::Page),
                ..Default::default()
            },
        );
        let plain = Arc::new(personalized(&skin, &settings, "test"));
        assert_eq!(plain.dialogue.overflow, Overflow::Page);

        let on = for_window(plain.clone(), true, Overflow::Page);
        assert_eq!(on.dialogue.overflow, Overflow::Ticker);
        assert!(on.dialogue.overflow.unwrapped());

        let off = for_window(on, false, Overflow::Page);
        assert_eq!(off.dialogue.overflow, Overflow::Page);
        assert!(
            Arc::ptr_eq(&for_window(plain.clone(), false, Overflow::Page), &plain),
            "an unchanged skin is shared"
        );
    }

    #[test]
    fn override_and_profile_design_system_refresh_provided_components() {
        let reg = SkinRegistry::new(None, "test");
        let base = reg.load("nanatype.halo").unwrap().skin;
        let base_pill_pad = base.provided_components[&nanatype_template::KitComponent::NanaBadge]
            .surface
            .padding;

        let mut settings = nanatype_settings::Settings::default();
        let override_accent = nanatype_model::Rgba8::rgb(255, 64, 128);
        settings.skin.personalizations.insert(
            "nanatype.halo".into(),
            nanatype_settings::SkinPersonalization {
                palette: nanatype_settings::SkinPalette {
                    accent: Some(override_accent),
                    ..Default::default()
                },
                ..Default::default()
            },
        );
        let (over, diags) = personalized_with_diagnostics(&base, &settings, "nanatype.halo");
        assert!(diags.is_empty(), "{diags:?}");
        assert_eq!(
            over.effective_design_system().palette.accent,
            override_accent
        );
        assert_eq!(
            over.provided_components[&nanatype_template::KitComponent::NanaCard].surface,
            over.effective_design_system().surfaces.card
        );

        let mut prof = nanatype_settings::SkinPersonalization::default();
        prof.surface_mut(nanatype_settings::SURFACE_DISPLAY)
            .text_size = Some(21.0);
        settings
            .skin
            .personalizations
            .insert("nanatype.halo".into(), prof);
        let (prof_skin, diags) = personalized_with_diagnostics(&base, &settings, "nanatype.halo");
        assert!(diags.is_empty(), "{diags:?}");
        assert_eq!(
            prof_skin.effective_design_system().typography.body.size,
            21.0
        );
        assert_eq!(
            prof_skin.provided_components[&nanatype_template::KitComponent::NanaBadge]
                .surface
                .padding,
            base_pill_pad
        );
    }
}
