//! Broadcast overlay template resolution and logical sizing.

use std::collections::BTreeMap;

use nanatype_settings::Settings;
use nanatype_skin::{PreparedSkin, resolve_template_with_owners};
use nanatype_template::{
    ResolvedTemplate, TEMPLATE_DANMAKU, TEMPLATE_DIALOGUE, TEMPLATE_HISTORY, TemplateSpec,
};

use crate::windows::OverlayId;

/// Resolve `template_id` for an overlay against `skin`, `external`, and
/// built-in templates. When `force_universal` is `true`, skin `overrides`
/// templates (such as a skin's custom `now_playing.vue`) are bypassed in
/// favor of the universal external or built-in template.
pub fn resolve_overlay_template<'a>(
    template_id: &str,
    skin: &'a PreparedSkin,
    external: Option<&'a BTreeMap<String, TemplateSpec>>,
    force_universal: bool,
) -> Option<ResolvedTemplate<'a>> {
    resolve_overlay_template_with_owners(template_id, skin, external, None, force_universal)
}

pub fn resolve_overlay_template_with_owners<'a>(
    template_id: &str,
    skin: &'a PreparedSkin,
    external: Option<&'a BTreeMap<String, TemplateSpec>>,
    external_owners: Option<&'a BTreeMap<String, String>>,
    force_universal: bool,
) -> Option<ResolvedTemplate<'a>> {
    if !force_universal {
        return resolve_template_with_owners(template_id, skin, external, external_owners);
    }
    let ds = skin.effective_design_system();
    let lookup_universal = |id: &str| {
        if let Some(spec) = external.and_then(|map| map.get(id)) {
            return Some(ResolvedTemplate {
                id: id.to_owned(),
                spec,
                design_system: ds,
                from_skin_override: false,
                owner_package: external_owners
                    .and_then(|owners| owners.get(id).cloned())
                    .or_else(|| nanatype_template::template_package_id(id).map(str::to_owned)),
            });
        }
        nanatype_template::builtin_templates()
            .get(id)
            .map(|spec| ResolvedTemplate {
                id: id.to_owned(),
                spec,
                design_system: ds,
                from_skin_override: false,
                owner_package: None,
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
            owner_package: Some(skin.meta.id.clone()),
        });
    }
    None
}

/// The overlay's `chosen` template, or `standard` when none is chosen or the
/// chosen one is not installed, honoring `force_universal` to bypass skin
/// override templates when requested. Standard templates are built in, so this
/// always resolves.
pub fn resolve_window_template_with_owners<'a>(
    chosen: Option<&str>,
    standard: &str,
    skin: &'a PreparedSkin,
    external: Option<&'a BTreeMap<String, TemplateSpec>>,
    external_owners: Option<&'a BTreeMap<String, String>>,
    force_universal: bool,
) -> ResolvedTemplate<'a> {
    chosen
        .filter(|id| !id.is_empty())
        .and_then(|id| {
            resolve_overlay_template_with_owners(
                id,
                skin,
                external,
                external_owners,
                force_universal,
            )
        })
        .or_else(|| {
            resolve_overlay_template_with_owners(
                standard,
                skin,
                external,
                external_owners,
                force_universal,
            )
        })
        .expect("standard templates are built in")
}

/// Logical size of `overlay` for the given effective `skin`, settings, and
/// external template registry.
pub fn size_of_with_templates(
    overlay: &OverlayId,
    skin: &PreparedSkin,
    s: &Settings,
    external: Option<&BTreeMap<String, TemplateSpec>>,
) -> (f32, f32) {
    if let Some([w, h]) = overlay.saved_size(s) {
        return (w, h);
    }
    let template_size = |id: &str, force_universal: bool| {
        resolve_overlay_template(id, skin, external, force_universal).map(|resolved| {
            let tpad = resolved.spec.overscan * 2.0;
            (
                resolved.spec.default_size[0] + tpad,
                resolved.spec.default_size[1] + tpad,
            )
        })
    };
    if let OverlayId::Custom(cid) = overlay {
        let Some(cfg) = s.overlays.custom.iter().find(|c| c.id == *cid) else {
            return (420.0, 140.0);
        };
        return cfg
            .overlay
            .template
            .as_deref()
            .and_then(|template| template_size(template, cfg.overlay.force_universal_template))
            .unwrap_or((420.0, 140.0));
    }
    let ov = overlay.overlay_settings(s).expect("built-in overlay");
    let force_universal = ov.force_universal_template;
    let standard = overlay.standard_template().expect("built-in standard");
    let own_template_size = |skin_supplies: bool| {
        ov.template
            .as_deref()
            .filter(|id| !id.is_empty())
            .or_else(|| (!force_universal && skin_supplies).then_some(standard))
            .and_then(|id| template_size(id, force_universal))
    };
    let supplied = |id: &str| skin.template_override(id).is_some();
    let d = &skin.dialogue;
    let region = d.region;
    let pad = d.overscan * 2.0;
    match overlay {
        OverlayId::Display => own_template_size(supplied(TEMPLATE_DIALOGUE))
            .unwrap_or((region[0] + pad, region[1] + pad)),
        OverlayId::Lyrics => {
            let resolved = overlay
                .template(s, skin, external)
                .expect("built-in overlay template");
            let tpad = resolved.spec.overscan * 2.0;
            (
                resolved.spec.default_size[0] + tpad,
                resolved.spec.default_size[1] + tpad,
            )
        }
        OverlayId::History => own_template_size(supplied(TEMPLATE_HISTORY))
            .unwrap_or((skin.history.width, skin.history.height)),
        OverlayId::Danmaku => own_template_size(supplied(TEMPLATE_DANMAKU))
            .unwrap_or((skin.history.width, skin.history.height)),
        OverlayId::Custom(_) => unreachable!(),
    }
}

/// Logical size of `overlay` for the current skin and settings.
pub fn size_of(overlay: &OverlayId, skin: &PreparedSkin, s: &Settings) -> (f32, f32) {
    size_of_with_templates(overlay, skin, s, None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use nanatype_skin::SkinRegistry;
    use nanatype_template::TEMPLATE_NOW_PLAYING;

    #[test]
    fn force_universal_template_bypasses_skin_override_template() {
        let registry = SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
        let night = registry.load("nanatype.night").unwrap().skin;
        let builtin_np = nanatype_template::builtin_templates()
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
        let default_lyrics = OverlayId::Lyrics.template(&settings, &night, None).unwrap();
        assert!(default_lyrics.from_skin_override);

        settings.overlays.lyrics.force_universal_template = true;
        let forced_lyrics = OverlayId::Lyrics.template(&settings, &night, None).unwrap();
        assert!(!forced_lyrics.from_skin_override);
        assert_eq!(forced_lyrics.spec, builtin_np);
    }

    #[test]
    fn force_universal_clears_owner_package_even_when_skin_overrides() {
        let dir = tempfile::tempdir().unwrap();
        let pkg_dir = dir.path().join("com.example.overrideskin");
        std::fs::create_dir_all(pkg_dir.join("templates")).unwrap();
        std::fs::write(
            pkg_dir.join("package.toml"),
            "format=1\nschema=6\nid='com.example.overrideskin'\nversion='1.0.0'\ncapabilities=['skin','script']\n",
        )
        .unwrap();
        std::fs::write(pkg_dir.join("skin.toml"), "[chrome]\naccent='#0876d0'\n").unwrap();
        std::fs::write(
            pkg_dir.join("skin.ntcss"),
            ":root { --accent: #0876d0; }\nnana-frame[part=\"surface\"] { border-width: 0px; }\n",
        )
        .unwrap();
        std::fs::write(
            pkg_dir.join("templates/nanatype.now_playing.vue"),
            "<script setup>\nconst state = reactive({ title: 'override' });\n</script><template><Text id=\"t\">{{ state.title }}</Text></template>\n",
        )
        .unwrap();

        let ext_reg = SkinRegistry::new(Some(dir.path().to_path_buf()), env!("CARGO_PKG_VERSION"));
        let skin = ext_reg.load("com.example.overrideskin").unwrap().skin;

        let normal =
            resolve_overlay_template_with_owners(TEMPLATE_NOW_PLAYING, &skin, None, None, false)
                .unwrap();
        assert!(normal.from_skin_override);
        assert_eq!(
            normal.owner_package.as_deref(),
            Some("com.example.overrideskin")
        );

        let universal =
            resolve_overlay_template_with_owners(TEMPLATE_NOW_PLAYING, &skin, None, None, true)
                .unwrap();
        assert!(!universal.from_skin_override);
        assert_eq!(universal.owner_package, None);

        let win_universal = resolve_window_template_with_owners(
            Some(TEMPLATE_NOW_PLAYING),
            TEMPLATE_NOW_PLAYING,
            &skin,
            None,
            None,
            true,
        );
        assert_eq!(win_universal.owner_package, None);

        let mut settings = Settings::default();
        settings.overlays.lyrics.template = Some(TEMPLATE_NOW_PLAYING.to_owned());
        settings.overlays.lyrics.force_universal_template = true;
        let lyrics_universal = OverlayId::Lyrics
            .template_with_owners(&settings, &skin, None, None)
            .unwrap();
        assert_eq!(lyrics_universal.owner_package, None);

        // Explicit external template chosen still carries its external owner.
        let mut ext_templates = BTreeMap::new();
        ext_templates.insert(
            "com.example.plugin/custom".to_owned(),
            skin.template_override(TEMPLATE_NOW_PLAYING)
                .unwrap()
                .clone(),
        );
        let mut ext_owners = BTreeMap::new();
        ext_owners.insert(
            "com.example.plugin/custom".to_owned(),
            "com.example.plugin".to_owned(),
        );
        let ext_resolved = resolve_overlay_template_with_owners(
            "com.example.plugin/custom",
            &skin,
            Some(&ext_templates),
            Some(&ext_owners),
            true,
        )
        .unwrap();
        assert_eq!(
            ext_resolved.owner_package.as_deref(),
            Some("com.example.plugin")
        );
    }
}
