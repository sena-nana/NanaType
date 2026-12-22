//! Skin Kit compatibility preflight checks and localized diagnostic formatting.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, LazyLock, Mutex, Weak};

use nanatype_pkg::SkinDiagnostic;
use nanatype_settings::Settings;
use nanatype_skin::{PreparedSkin, SkinRegistry, check_skin_template_compat};
use nanatype_template::{SkinTemplateCompat, TemplateSpec};

use crate::canvas::resolve_overlay_template;
use crate::i18n::Locale;
use crate::ui::I18N;

const ANONYMOUS_TEMPLATE_ID: &str = "nanatype.anonymous";

/// Canonical identity used for part-contract registration and compiled CSS
/// binding. Loaded package templates already carry a valid canonical ID;
/// programmatically constructed test/runtime templates without one still get a
/// stable, valid contract identity instead of disabling CSS validation.
pub(super) fn template_identity(template: &TemplateSpec) -> &str {
    for candidate in [
        Some(template.id.as_str()),
        template.overrides.as_deref(),
        template.name.values().next().map(String::as_str),
    ]
    .into_iter()
    .flatten()
    {
        if nanatype_template::valid_template_id(candidate) {
            return candidate;
        }
    }
    ANONYMOUS_TEMPLATE_ID
}

/// One incompatible `(template, skin)` compatibility finding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemplateCompatIssue {
    pub template_id: String,
    pub compat: SkinTemplateCompat,
}

/// Severity of a package validation or compatibility diagnostic shown in the UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackageDiagSeverity {
    Warning,
    Error,
}

/// Diagnostic surfaced on a package row or import notice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackageDiagnostic {
    pub severity: PackageDiagSeverity,
    pub message: String,
}

/// Check strict Skin Kit compatibility between `skin` and `template`.
pub fn check_skin_template(skin: &PreparedSkin, template: &TemplateSpec) -> SkinTemplateCompat {
    let mut compat = check_skin_template_compat(skin, &template.used_components);
    let compiled = skin.compiled_style();
    let template_id = template_identity(template);
    let mut registry = (*skin.part_registry).clone();
    let registration = if registry.template_contract(template_id).is_some() {
        Ok(())
    } else {
        template
            .register_template_parts_for_id(template_id, &mut registry)
            .map(|_| ())
    };
    match registration {
        Ok(_) => {
            if let Err(errors) = compiled.with_registry(&registry) {
                compat.compatible = false;
                compat.reasons.extend(errors.into_iter().map(|error| {
                    format!(
                        "skin style contract for template `{template_id}`: {}",
                        error.message
                    )
                }));
            }
        }
        Err(error) => {
            compat.compatible = false;
            compat.reasons.push(format!(
                "template `{template_id}` part contract is invalid: {error}"
            ));
        }
    }
    compat
}

/// Format missing `KitComponent` names (e.g. `"NanaCard, NanaBadge"`).
pub fn missing_component_names(compat: &SkinTemplateCompat) -> String {
    compat
        .missing_components
        .iter()
        .map(|c| c.pascal_case_name())
        .collect::<Vec<_>>()
        .join(", ")
}

/// Compact localized reason suitable for a dropdown hint or card caption.
pub fn format_compat_short(compat: &SkinTemplateCompat, locale: Locale) -> Option<String> {
    if compat.compatible {
        return None;
    }
    let mut parts = Vec::new();
    if !compat.missing_components.is_empty() {
        parts.push(I18N.tr_in(
            locale,
            "compat-missing-short",
            &[("components", missing_component_names(compat).into())],
        ));
    }
    if parts.is_empty() && !compat.reasons.is_empty() {
        parts.push(compat.reasons.join("; "));
    }
    (!parts.is_empty()).then(|| parts.join(" · "))
}

/// Localized full diagnostic sentence for a `(template_id, compat)` failure.
pub fn format_compat_reason(
    template_id: &str,
    compat: &SkinTemplateCompat,
    locale: Locale,
) -> Option<String> {
    if compat.compatible {
        return None;
    }
    let mut parts = Vec::new();
    if !compat.missing_components.is_empty() {
        parts.push(I18N.tr_in(
            locale,
            "compat-missing-components",
            &[
                ("template", template_id.into()),
                ("components", missing_component_names(compat).into()),
            ],
        ));
    }
    if parts.is_empty() && !compat.reasons.is_empty() {
        parts.push(compat.reasons.join("; "));
    }
    (!parts.is_empty()).then(|| parts.join(" "))
}

/// Format a list of template compatibility issues into one concise localized message.
pub fn format_compat_issues(issues: &[TemplateCompatIssue], locale: Locale) -> Option<String> {
    if issues.is_empty() {
        return None;
    }
    let formatted: Vec<String> = issues
        .iter()
        .filter_map(|issue| format_compat_reason(&issue.template_id, &issue.compat, locale))
        .collect();
    (!formatted.is_empty()).then(|| formatted.join("\n"))
}

/// Format one or more [`SkinDiagnostic`] entries into a readable multi-line detail string.
pub fn format_skin_diagnostics(errors: &[SkinDiagnostic]) -> String {
    errors
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("\n")
}

/// Check compatibility for `template_id` resolved against `skin` and `external`.
pub fn check_skin_for_template_id(
    skin: &PreparedSkin,
    template_id: &str,
    external: Option<&BTreeMap<String, TemplateSpec>>,
    force_universal: bool,
) -> Option<SkinTemplateCompat> {
    let resolved = resolve_overlay_template(template_id, skin, external, force_universal)?;
    Some(check_skin_template(skin, resolved.spec))
}

/// Check `skin` against every shown overlay whose effective skin follows
/// `settings.skin.id`. A hidden window draws nothing, so a skin made for
/// some windows only (subtitles, a chat panel) stays usable beside it.
pub fn check_skin_against_active_overlays(
    skin: &PreparedSkin,
    settings: &Settings,
    external: Option<&BTreeMap<String, TemplateSpec>>,
) -> Vec<TemplateCompatIssue> {
    let mut issues = Vec::new();
    let mut seen = HashSet::new();

    let mut push_resolved = |resolved: nanatype_template::ResolvedTemplate<'_>| {
        let compat = check_skin_template(skin, resolved.spec);
        if !compat.compatible && seen.insert(resolved.id.clone()) {
            issues.push(TemplateCompatIssue {
                template_id: resolved.id,
                compat,
            });
        }
    };

    use crate::windows::OverlayId;
    // The lyrics window is checked only while it follows the main skin.
    let follows = |id: &OverlayId| match id {
        OverlayId::Danmaku => settings.history.chat.separate,
        OverlayId::Lyrics => settings.overlays.lyrics.skin.is_none(),
        OverlayId::Display | OverlayId::History => true,
        OverlayId::Custom(_) => false,
    };
    for id in OverlayId::BUILTINS {
        if id.active_in(settings)
            && follows(&id)
            && let Some(resolved) = id.template(settings, skin, external)
        {
            push_resolved(resolved);
        }
    }
    for cfg in &settings.overlays.custom {
        if cfg.overlay.visible
            && cfg.overlay.skin.is_none()
            && let Some(resolved) = resolve_overlay_template(
                cfg.overlay.template.as_deref().unwrap_or_default(),
                skin,
                external,
                cfg.overlay.force_universal_template,
            )
        {
            push_resolved(resolved);
        }
    }

    issues
}

/// Lightweight signature of overlay template/policy settings that affect
/// which Skin Kit components the global skin must provide.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct GlobalSkinCompatKey {
    pub display_template: Option<String>,
    pub display_force_universal: bool,
    pub history_template: Option<String>,
    pub history_force_universal: bool,
    pub separate_danmaku: bool,
    pub danmaku_template: Option<String>,
    pub danmaku_force_universal: bool,
    pub lyrics_skin: Option<String>,
    pub lyrics_template: Option<String>,
    pub lyrics_force_universal: bool,
    pub custom_following_global: Vec<(String, bool)>,
    /// Display, history, danmaku, lyrics: only shown windows are checked.
    pub visible: [bool; 4],
}

struct CachedGlobalSkinCompat {
    skin: Weak<PreparedSkin>,
    external: Weak<BTreeMap<String, TemplateSpec>>,
    issues: Arc<Vec<TemplateCompatIssue>>,
}

type GlobalSkinCompatCacheKey = (usize, usize, GlobalSkinCompatKey);

static GLOBAL_SKIN_COMPAT_CACHE: LazyLock<
    Mutex<HashMap<GlobalSkinCompatCacheKey, CachedGlobalSkinCompat>>,
> = LazyLock::new(|| Mutex::new(HashMap::new()));

fn cached_global_skin_compat(
    skin: &Arc<PreparedSkin>,
    settings: &Settings,
    external: &Arc<BTreeMap<String, TemplateSpec>>,
) -> Arc<Vec<TemplateCompatIssue>> {
    let cache_key = (
        Arc::as_ptr(skin) as usize,
        Arc::as_ptr(external) as usize,
        global_skin_compat_key(settings),
    );
    {
        let mut cache = GLOBAL_SKIN_COMPAT_CACHE
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        cache.retain(|_, entry| entry.skin.strong_count() > 0 && entry.external.strong_count() > 0);
        if let Some(entry) = cache.get(&cache_key)
            && entry
                .skin
                .upgrade()
                .is_some_and(|cached| Arc::ptr_eq(&cached, skin))
            && entry
                .external
                .upgrade()
                .is_some_and(|cached| Arc::ptr_eq(&cached, external))
        {
            return entry.issues.clone();
        }
    }

    let issues = Arc::new(check_skin_against_active_overlays(
        skin,
        settings,
        Some(external),
    ));
    let mut cache = GLOBAL_SKIN_COMPAT_CACHE
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    if let Some(entry) = cache.get(&cache_key)
        && entry
            .skin
            .upgrade()
            .is_some_and(|cached| Arc::ptr_eq(&cached, skin))
        && entry
            .external
            .upgrade()
            .is_some_and(|cached| Arc::ptr_eq(&cached, external))
    {
        return entry.issues.clone();
    }
    cache.insert(
        cache_key,
        CachedGlobalSkinCompat {
            skin: Arc::downgrade(skin),
            external: Arc::downgrade(external),
            issues: issues.clone(),
        },
    );
    issues
}

/// Prepare compatibility results away from the UI thread before opening the
/// skin picker.
pub fn prewarm_global_skin_compat(
    skins: Vec<Arc<PreparedSkin>>,
    settings: Settings,
    external: Arc<BTreeMap<String, TemplateSpec>>,
) {
    for skin in skins {
        let _ = cached_global_skin_compat(&skin, &settings, &external);
    }
}

/// Extract a [`GlobalSkinCompatKey`] from `s` for reactive UI dependency tracking.
pub fn global_skin_compat_key(s: &Settings) -> GlobalSkinCompatKey {
    GlobalSkinCompatKey {
        display_template: s.overlays.display.template.clone(),
        display_force_universal: s.overlays.display.force_universal_template,
        history_template: s.overlays.history.template.clone(),
        history_force_universal: s.overlays.history.force_universal_template,
        separate_danmaku: s.history.chat.separate,
        danmaku_template: s.overlays.danmaku.template.clone(),
        danmaku_force_universal: s.overlays.danmaku.force_universal_template,
        lyrics_skin: s.overlays.lyrics.skin.clone(),
        lyrics_template: s.overlays.lyrics.template.clone(),
        lyrics_force_universal: s.overlays.lyrics.force_universal_template,
        custom_following_global: s
            .overlays
            .custom
            .iter()
            .filter(|c| c.overlay.visible && c.overlay.skin.is_none())
            .map(|c| {
                (
                    c.overlay.template.clone().unwrap_or_default(),
                    c.overlay.force_universal_template,
                )
            })
            .collect(),
        visible: [
            s.overlays.display.visible,
            s.overlays.history.visible,
            s.overlays.danmaku.visible,
            s.overlays.lyrics.visible,
        ],
    }
}

/// Check `skin` against active global-skin overlays using `ui`'s current
/// settings and external templates, returning `(short_hint, full_reason)`.
pub fn check_global_skin_compat_for_ui(
    ui: crate::ui::Stage,
    skin: &Arc<PreparedSkin>,
    locale: Locale,
) -> (Option<String>, Option<String>) {
    let external = ui.scene.external_templates.get_untracked();
    let issues = ui
        .chrome
        .settings
        .with_untracked(|s| cached_global_skin_compat(skin, s, &external));
    if issues.is_empty() {
        return (None, None);
    }
    let short = issues
        .iter()
        .filter_map(|issue| format_compat_short(&issue.compat, locale))
        .collect::<Vec<_>>()
        .join(" · ");
    let full = format_compat_issues(&issues, locale);
    ((!short.is_empty()).then_some(short), full)
}

/// Check all `templates/*.vue` declared inside `skin` against `skin` itself.
pub fn check_skin_own_templates(skin: &PreparedSkin) -> Vec<TemplateCompatIssue> {
    skin.templates
        .iter()
        .filter_map(|(id, spec)| {
            let compat = check_skin_template(skin, spec);
            (!compat.compatible).then(|| TemplateCompatIssue {
                template_id: id.clone(),
                compat,
            })
        })
        .collect()
}

/// Collect package validation (`validate_override_params`, manifest/SFC errors)
/// and Skin Kit compatibility diagnostics for all installed packages.
pub fn check_package_diagnostics(
    registry: &SkinRegistry,
    active_skin: &PreparedSkin,
    settings: &Settings,
    external: Option<&BTreeMap<String, TemplateSpec>>,
    locale: Locale,
) -> HashMap<String, Vec<PackageDiagnostic>> {
    let mut out: HashMap<String, Vec<PackageDiagnostic>> = HashMap::new();

    for entry in registry.entries() {
        let diags = out.entry(entry.id.clone()).or_default();
        if !entry.errors.is_empty() {
            diags.push(PackageDiagnostic {
                severity: PackageDiagSeverity::Error,
                message: I18N.tr_in(
                    locale,
                    "packages-validation-failed",
                    &[("details", format_skin_diagnostics(&entry.errors).into())],
                ),
            });
        }
        if let Some(skin) = entry.prepared_skin().or(entry.skin.as_ref()) {
            let mut issues = check_skin_own_templates(skin);
            if settings.skin.id == entry.id {
                for issue in check_skin_against_active_overlays(skin, settings, external) {
                    if !issues
                        .iter()
                        .any(|existing| existing.template_id == issue.template_id)
                    {
                        issues.push(issue);
                    }
                }
            }
            if let Some(summary) = format_compat_issues(&issues, locale) {
                diags.push(PackageDiagnostic {
                    severity: PackageDiagSeverity::Warning,
                    message: I18N.tr_in(
                        locale,
                        "packages-compat-warning",
                        &[("details", summary.into())],
                    ),
                });
            }
        }
    }

    for bundle in registry.template_packages() {
        let diags = out.entry(bundle.package_id.clone()).or_default();
        if !bundle.errors.is_empty() {
            diags.push(PackageDiagnostic {
                severity: PackageDiagSeverity::Error,
                message: I18N.tr_in(
                    locale,
                    "packages-validation-failed",
                    &[("details", format_skin_diagnostics(&bundle.errors).into())],
                ),
            });
        }
        let issues: Vec<TemplateCompatIssue> = bundle
            .templates
            .iter()
            .filter_map(|(tmpl_id, spec)| {
                let compat = check_skin_template(active_skin, spec);
                (!compat.compatible).then(|| TemplateCompatIssue {
                    template_id: tmpl_id.clone(),
                    compat,
                })
            })
            .collect();
        if let Some(summary) = format_compat_issues(&issues, locale) {
            diags.push(PackageDiagnostic {
                severity: PackageDiagSeverity::Warning,
                message: I18N.tr_in(
                    locale,
                    "packages-compat-warning",
                    &[("details", summary.into())],
                ),
            });
        }
    }

    out.retain(|_, list| !list.is_empty());
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use nanatype_template::{KitComponent, TEMPLATE_NOW_PLAYING, compile_sfc};
    use std::collections::BTreeMap;

    #[test]
    fn missing_kit_component_fails_compat_and_surfaces_in_preflight_and_package_diagnostics() {
        let sfc = r#"
<script setup>
defineMeta({
  name: "Compat Card",
  default_size: [400, 140]
})
</script>
<template>
  <NanaCard>
    <NanaProgress :value="0.5" />
  </NanaCard>
</template>
"#;
        let compiled = compile_sfc("compat_card.vue", sfc).unwrap();
        let mut external = BTreeMap::new();
        external.insert("ext.compat_card".to_owned(), compiled.spec.clone());

        let registry = SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
        let subtitle = registry.load("nanatype.subtitle").unwrap().skin;
        // `nanatype.subtitle` styles no card and no progress bar.
        let provided = nanatype_skin::provided_components(&subtitle);
        assert!(!provided.contains(&KitComponent::NanaCard));
        assert!(!provided.contains(&KitComponent::NanaProgress));

        let compat = check_skin_template(&subtitle, &compiled.spec);
        assert!(!compat.compatible);
        assert!(compat.missing_components.contains(&KitComponent::NanaCard));
        assert!(
            compat
                .missing_components
                .contains(&KitComponent::NanaProgress)
        );

        let short = format_compat_short(&compat, Locale::EnUs).unwrap();
        assert!(short.contains("NanaCard"));
        assert!(short.contains("NanaProgress"));

        let full = format_compat_reason("ext.compat_card", &compat, Locale::ZhCn).unwrap();
        assert!(full.contains("NanaCard"));
        assert!(full.contains("ext.compat_card"));

        let mut settings = Settings::default();
        let mut custom = nanatype_settings::SceneOverlayConfig {
            id: "scene-1".into(),
            label: "Compat".into(),
            overlay: nanatype_settings::OverlaySettings {
                window: Default::default(),
                template: Some("ext.compat_card".into()),
            },
        };
        custom.overlay.visible = false;
        settings.overlays.custom.push(custom);
        // Hidden windows ask nothing of the skin.
        assert!(!settings.overlays.history.visible);
        assert!(
            check_skin_against_active_overlays(&subtitle, &settings, Some(&external)).is_empty()
        );
        settings.overlays.custom[0].overlay.visible = true;
        let issues = check_skin_against_active_overlays(&subtitle, &settings, Some(&external));
        let ext_issue = issues
            .iter()
            .find(|i| i.template_id == "ext.compat_card")
            .expect("ext.compat_card should fail compat against subtitle");
        assert!(!ext_issue.compat.compatible);

        // Verify `check_package_diagnostics` surfaces both `SkinTemplateCompat` and `validate_override_params`.
        let tmp =
            std::env::temp_dir().join(format!("nanatype-compat-diag-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let bad_override_pkg = tmp.join("user.bad_override");
        std::fs::create_dir_all(bad_override_pkg.join("templates")).unwrap();
        std::fs::write(
            bad_override_pkg.join("package.toml"),
            "format = 1\nschema = 6\nid = \"user.bad_override\"\nversion = \"0.1.0\"\ncapabilities = [\"template\"]\n",
        )
        .unwrap();
        std::fs::write(
            bad_override_pkg.join("templates/user.bad_override.np.vue"),
            format!(
                r#"<script setup>
defineMeta({{
  overrides: "{TEMPLATE_NOW_PLAYING}",
  default_size: [400, 120],
}});
</script>
<template>
  <Col />
</template>
"#
            ),
        )
        .unwrap();

        let compat_pkg = tmp.join("user.kit_card");
        std::fs::create_dir_all(compat_pkg.join("templates")).unwrap();
        std::fs::write(
            compat_pkg.join("package.toml"),
            "format = 1\nschema = 6\nid = \"user.kit_card\"\nversion = \"0.1.0\"\ncapabilities = [\"template\"]\n",
        )
        .unwrap();
        std::fs::write(compat_pkg.join("templates/card.vue"), sfc).unwrap();

        let reg = SkinRegistry::new(Some(tmp.clone()), env!("CARGO_PKG_VERSION"));
        assert_eq!(reg.template_packages().len(), 2);
        let diags = check_package_diagnostics(&reg, &subtitle, &settings, None, Locale::EnUs);
        let bad_msgs = diags
            .get("user.bad_override")
            .expect("validate_override_params failure should surface");
        assert!(
            bad_msgs
                .iter()
                .any(|d| d.severity == PackageDiagSeverity::Error
                    && d.message.contains("missing required base param"))
        );

        let compat_msgs = diags
            .get("user.kit_card")
            .expect("SkinTemplateCompat failure should surface");
        assert!(
            compat_msgs
                .iter()
                .any(|d| d.severity == PackageDiagSeverity::Warning
                    && d.message.contains("NanaCard"))
        );

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
