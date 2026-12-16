//! Skin Kit v1 contract, base-kit resolution, and compatibility validation.
//!
//! Skin Kit v1 defines the 12 medium-granularity UI components (`NanaFrame`
//! through `NanaCanvas`), density/variant patching, `[skin.kit]` imports, and
//! `[components.<snake_case_name>]` overrides in `skin.toml`.
//!
//! A skin ONLY provides a component when it explicitly defines
//! `[components.<name>]`, explicitly names it in `[skin.kit].import`, or
//! inherits it from a parent skin (`meta.base`). Missing components are NEVER
//! silently populated onto a skin.

use std::collections::{BTreeMap, BTreeSet};

use toml::{Table, Value};

use crate::load::{BaseResolver, SkinDiagnostic, load_for_kit_import};
use crate::prepared::PreparedSkin;
pub use nanatype_template::skin_kit::*;

const MAX_IMPORT_DEPTH: usize = 8;

/// Strictly verify whether `skin` satisfies all Skin Kit components used by a template.
///
/// Enforces strict zero-fallback compatibility: any used component missing from
/// `skin.provided_components` sets `compatible = false`.
pub fn check_skin_template_compat(
    skin: &PreparedSkin,
    used_components: &[KitComponent],
) -> SkinTemplateCompat {
    check_kit_compatibility(
        skin.skin_kit.as_ref().map(|c| c.version),
        &skin.provided_components,
        used_components,
    )
}

/// Extract and validate `[skin.kit]` from a raw manifest table.
pub(crate) fn extract_skin_kit_table(
    merged: &Table,
    out: &mut Vec<SkinDiagnostic>,
) -> Option<SkinKitConfig> {
    let skin_val = merged.get("skin")?;
    let Value::Table(skin_tbl) = skin_val else {
        out.push(SkinDiagnostic::error("skin", "`[skin]` must be a table"));
        return None;
    };
    let kit_val = skin_tbl.get("kit")?;
    let Value::Table(kit_tbl) = kit_val else {
        out.push(SkinDiagnostic::error(
            "skin.kit",
            "`[skin.kit]` must be a table",
        ));
        return None;
    };
    match Value::Table(kit_tbl.clone()).try_into::<SkinKitConfig>() {
        Ok(cfg) => {
            if cfg.version != SKIN_KIT_VERSION {
                out.push(SkinDiagnostic::error(
                    "skin.kit.version",
                    format!(
                        "unsupported skin kit version {} (expected {})",
                        cfg.version, SKIN_KIT_VERSION
                    ),
                ));
            }
            Some(cfg)
        }
        Err(e) => {
            out.push(SkinDiagnostic::error(
                "skin.kit",
                e.to_string().trim().to_owned(),
            ));
            None
        }
    }
}

/// Validate `[components.*]` table keys early (rejecting unknown or non-snake_case
/// component names, including removed `nana_dialogue` / `nana_log`).
pub(crate) fn validate_components_keys(merged: &Table, out: &mut Vec<SkinDiagnostic>) {
    let Some(val) = merged.get("components") else {
        return;
    };
    let Value::Table(tbl) = val else {
        out.push(SkinDiagnostic::error(
            "components",
            "`[components]` must be a table",
        ));
        return;
    };
    for (key, value) in tbl {
        if KitComponent::from_snake_case(key).is_none() {
            out.push(SkinDiagnostic::error(
                format!("components.{key}"),
                format!("unknown or non-snake_case Skin Kit component `{key}`"),
            ));
            continue;
        }
        if !value.is_table() {
            out.push(SkinDiagnostic::error(
                format!("components.{key}"),
                format!("`[components.{key}]` must be a table"),
            ));
        }
    }
}

/// Collect inherited `[skin.kit].import` components from ancestor layers and
/// resolve any `import_from = "<skin_id>"` external skin components via the
/// single main skin loader (zero duplicated shadow loader).
pub(crate) fn resolve_kit_dependencies(
    self_id: &str,
    skin_kit: Option<&SkinKitConfig>,
    chain: &[Table],
    resolver: &dyn BaseResolver,
    app_version: &str,
    visited: &mut BTreeSet<String>,
    out: &mut Vec<SkinDiagnostic>,
) -> (Vec<KitComponent>, BTreeMap<KitComponent, KitComponentStyle>) {
    let mut inherited_imports = Vec::new();
    let mut external_imports = BTreeMap::new();
    if !self_id.is_empty() {
        visited.insert(self_id.to_owned());
    }

    // 1. Replay ancestor layers (root down to immediate parent) so inherited
    //    `[skin.kit].import` declarations are preserved even if a child overrides
    //    `[skin.kit].import`.
    for ancestor in chain.iter().skip(1).rev() {
        if let Some(cfg) = parse_skin_kit_lenient(ancestor) {
            resolve_import_source(
                &cfg,
                resolver,
                app_version,
                visited,
                &mut inherited_imports,
                &mut external_imports,
                out,
                false,
            );
        }
    }

    // 2. Resolve this skin's own `[skin.kit]` external imports (if any).
    if let Some(cfg) = skin_kit {
        resolve_import_source(
            cfg,
            resolver,
            app_version,
            visited,
            &mut Vec::new(),
            &mut external_imports,
            out,
            true,
        );
    }

    (inherited_imports, external_imports)
}

fn parse_skin_kit_lenient(table: &Table) -> Option<SkinKitConfig> {
    let kit_val = table.get("skin")?.as_table()?.get("kit")?;
    kit_val.clone().try_into::<SkinKitConfig>().ok()
}

#[allow(clippy::too_many_arguments)]
fn resolve_import_source(
    cfg: &SkinKitConfig,
    resolver: &dyn BaseResolver,
    app_version: &str,
    visited: &mut BTreeSet<String>,
    inherited_out: &mut Vec<KitComponent>,
    external_out: &mut BTreeMap<KitComponent, KitComponentStyle>,
    out: &mut Vec<SkinDiagnostic>,
    overwrite_existing: bool,
) {
    let source = cfg.import_from.as_deref().unwrap_or(BASE_KIT_SOURCE);
    if cfg.import.is_empty() {
        if source != BASE_KIT_SOURCE && resolver.base(source).is_none() {
            out.push(SkinDiagnostic::error(
                "skin.kit.import_from",
                format!("skin `{source}` is not installed"),
            ));
        }
        return;
    }

    if source == BASE_KIT_SOURCE {
        for &comp in &cfg.import {
            if !inherited_out.contains(&comp) {
                inherited_out.push(comp);
            }
        }
        return;
    }

    if visited.contains(source) || visited.len() >= MAX_IMPORT_DEPTH {
        out.push(SkinDiagnostic::error(
            "skin.kit.import_from",
            format!("skin kit import cycle or depth > {MAX_IMPORT_DEPTH}: `{source}`"),
        ));
        return;
    }
    let Some((_, source_files)) = resolver.base(source) else {
        out.push(SkinDiagnostic::error(
            "skin.kit.import_from",
            format!("skin `{source}` is not installed"),
        ));
        return;
    };
    visited.insert(source.to_owned());
    let loaded = load_for_kit_import(source_files, resolver, app_version, visited);
    visited.remove(source);

    let source_components = match loaded {
        Ok(skin) => skin.provided_components.clone(),
        Err(errs) => {
            out.extend(errs);
            return;
        }
    };

    for &comp in &cfg.import {
        if let Some(style) = source_components.get(&comp) {
            if !inherited_out.contains(&comp) {
                inherited_out.push(comp);
            }
            if overwrite_existing || !external_out.contains_key(&comp) {
                external_out.insert(comp, style.clone());
            }
        } else {
            out.push(SkinDiagnostic::error(
                "skin.kit.import",
                format!(
                    "skin `{source}` does not provide component `{}`",
                    comp.snake_case_name()
                ),
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::Arc;

    use super::*;
    use crate::load::{SkinOrigin, load};
    use nanatype_pkg::MemoryFiles;
    use nanatype_template::{DesignSystem, EnumOption, ParamSpec, ParamType, ThemeColor};

    #[test]
    fn kit_component_tags_roundtrip_all_12() {
        assert_eq!(KitComponent::ALL.len(), 12);
        let mut snake_seen = BTreeSet::new();
        let mut pascal_seen = BTreeSet::new();
        for comp in KitComponent::ALL {
            let snake = comp.snake_case_name();
            let pascal = comp.pascal_case_name();
            assert!(snake_seen.insert(snake), "duplicate snake_case {snake}");
            assert!(pascal_seen.insert(pascal), "duplicate PascalCase {pascal}");
            assert_eq!(KitComponent::from_snake_case(snake), Some(comp));
            assert_eq!(KitComponent::from_pascal_case(pascal), Some(comp));
            assert_eq!(KitComponent::parse(snake), Some(comp));
            assert_eq!(KitComponent::parse(pascal), Some(comp));
        }
    }

    #[test]
    fn base_kit_resolves_all_12_and_applies_variant_and_density_safely() {
        let ds = DesignSystem::default();
        let all = all_base_kit_components(&ds);
        assert_eq!(all.len(), 12);

        let card = resolve_base_kit_component(&ds, KitComponent::NanaCard);
        for v in STANDARD_VARIANTS {
            assert!(
                card.variants.contains_key(v),
                "missing standard variant {v}"
            );
        }
        let accent = resolve_kit_style(
            &ds,
            KitComponent::NanaCard,
            &card,
            Some("accent"),
            Some(KitDensity::Compact),
        );
        assert_eq!(accent.surface.border_color, ThemeColor::Accent);
        assert_eq!(accent.surface.color, card.surface.color);
        assert_eq!(
            accent.surface.padding,
            card.surface.padding.map(|p| (p * 0.75).max(2.0).round())
        );
        assert_eq!(accent.min_width, card.layout.min_width);
        assert_eq!(accent.max_width, card.layout.max_width);
        assert_eq!(accent.min_height, card.layout.min_height);
        assert_eq!(accent.max_height, card.layout.max_height);

        let badge = resolve_base_kit_component(&ds, KitComponent::NanaBadge);
        let badge_accent =
            resolve_kit_style(&ds, KitComponent::NanaBadge, &badge, Some("accent"), None);
        assert_eq!(badge_accent.surface.color, ThemeColor::Accent);
        assert_eq!(badge_accent.body.color, ThemeColor::TextOnAccent);

        let progress = resolve_base_kit_component(&ds, KitComponent::NanaProgress);
        let progress_accent = resolve_kit_style(
            &ds,
            KitComponent::NanaProgress,
            &progress,
            Some("accent"),
            None,
        );
        assert_ne!(progress_accent.surface.color, ThemeColor::Accent);

        let list_item = resolve_base_kit_component(&ds, KitComponent::NanaListItem);
        assert!(list_item.surface.padding.left >= list_item.surface.padding.top);
        let alert = resolve_base_kit_component(&ds, KitComponent::NanaAlert);
        assert!(alert.surface.padding.left >= alert.surface.padding.top);
    }

    fn skin_files(id: &str, skin_toml: &'static [u8]) -> MemoryFiles {
        let pkg = format!(
            "format = 1\nschema = 6\nid = \"{id}\"\nversion = \"1.0.0\"\ncapabilities = [\"skin\"]\n"
        );
        let pkg_bytes: &'static [u8] = Box::leak(pkg.into_bytes().into_boxed_slice());
        MemoryFiles::new(&[("package.toml", pkg_bytes), ("skin.toml", skin_toml)])
    }

    #[test]
    fn skin_kit_explicit_imports_never_silently_populate_missing_components() {
        let files = skin_files(
            "user.kit_partial",
            br#"
[meta]
schema = 6
id = "user.kit_partial"
version = "1.0.0"

[skin.kit]
version = 1
import = ["nana_card", "nana_badge"]

[components.nana_card.surface]
radius = 22
"#,
        );
        let loaded = load(Arc::new(files), SkinOrigin::Builtin, &(), "0.1.0").unwrap();
        assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
        let skin = &loaded.skin;
        assert_eq!(skin.provided_components.len(), 2);
        assert!(
            skin.provided_components
                .contains_key(&KitComponent::NanaCard)
        );
        assert!(
            skin.provided_components
                .contains_key(&KitComponent::NanaBadge)
        );
        assert!(
            !skin
                .provided_components
                .contains_key(&KitComponent::NanaAlert)
        );
        assert_eq!(
            skin.provided_components[&KitComponent::NanaCard]
                .surface
                .radius,
            22.0
        );

        let ok =
            check_skin_template_compat(skin, &[KitComponent::NanaCard, KitComponent::NanaBadge]);
        assert!(ok.compatible);
        assert!(ok.missing_components.is_empty());

        let fail =
            check_skin_template_compat(skin, &[KitComponent::NanaCard, KitComponent::NanaAlert]);
        assert!(!fail.compatible);
        assert_eq!(fail.missing_components, vec![KitComponent::NanaAlert]);

        let standalone = crate::load::standalone_manifest(skin).unwrap();
        assert!(standalone.get("skin").and_then(|s| s.get("kit")).is_some());
        assert!(
            standalone
                .get("components")
                .and_then(|c| c.get("nana_card"))
                .is_some()
        );
    }

    #[test]
    fn skin_without_kit_config_loads_empty_provided_components_and_fails_strict_compat() {
        let files = skin_files(
            "user.no_kit",
            br#"
[meta]
schema = 6
id = "user.no_kit"
version = "1.0.0"
"#,
        );
        let loaded = load(Arc::new(files), SkinOrigin::Builtin, &(), "0.1.0").unwrap();
        assert!(loaded.skin.skin_kit.is_none());
        assert!(loaded.skin.provided_components.is_empty());

        let compat = check_skin_template_compat(&loaded.skin, &[KitComponent::NanaPanel]);
        assert!(!compat.compatible);
        assert_eq!(compat.missing_components, vec![KitComponent::NanaPanel]);
        assert!(compat.kit_version_mismatch.is_none());
    }

    #[test]
    fn skin_kit_rejects_bad_version_and_unknown_component() {
        let bad_ver = skin_files(
            "user.bad_kit_ver",
            br#"
[meta]
schema = 6
id = "user.bad_kit_ver"
version = "1.0.0"

[skin.kit]
version = 2
import = ["nana_card"]
"#,
        );
        let errs = load(Arc::new(bad_ver), SkinOrigin::Builtin, &(), "0.1.0").unwrap_err();
        assert!(errs.iter().any(|d| d.field == "skin.kit.version"));

        let bad_comp = skin_files(
            "user.bad_comp",
            br#"
[meta]
schema = 6
id = "user.bad_comp"
version = "1.0.0"

[components.nana_unknown]
"#,
        );
        let errs = load(Arc::new(bad_comp), SkinOrigin::Builtin, &(), "0.1.0").unwrap_err();
        assert!(errs.iter().any(|d| d.field == "components.nana_unknown"));
    }

    #[test]
    fn schema6_rejects_nana_dialogue_and_nana_log_in_imports_and_components() {
        let bad_import = skin_files(
            "user.bad_import",
            br#"
[meta]
schema = 6
id = "user.bad_import"
version = "1.0.0"

[skin.kit]
version = 1
import = ["nana_card", "nana_dialogue"]
"#,
        );
        assert!(load(Arc::new(bad_import), SkinOrigin::Builtin, &(), "0.1.0").is_err());

        let bad_dlg = skin_files(
            "user.bad_nana_dialogue",
            br#"
[meta]
schema = 6
id = "user.bad_nana_dialogue"
version = "1.0.0"

[components.nana_dialogue.surface]
radius = 12
"#,
        );
        let errs = load(Arc::new(bad_dlg), SkinOrigin::Builtin, &(), "0.1.0").unwrap_err();
        assert!(errs.iter().any(|d| d.field == "components.nana_dialogue"));

        let bad_log = skin_files(
            "user.bad_nana_log",
            br#"
[meta]
schema = 6
id = "user.bad_nana_log"
version = "1.0.0"

[components.nana_log.surface]
radius = 12
"#,
        );
        let errs = load(Arc::new(bad_log), SkinOrigin::Builtin, &(), "0.1.0").unwrap_err();
        assert!(errs.iter().any(|d| d.field == "components.nana_log"));
    }

    #[test]
    fn compat_reports_kit_version_mismatch() {
        let mut provided_components = BTreeMap::new();
        provided_components.insert(
            KitComponent::NanaCard,
            resolve_base_kit_component(&DesignSystem::default(), KitComponent::NanaCard),
        );
        let skin = PreparedSkin {
            skin: crate::Skin {
                skin_kit: Some(SkinKitConfig {
                    version: 99,
                    import_from: None,
                    import: vec![KitComponent::NanaCard],
                }),
                ..Default::default()
            },
            provided_components: Arc::new(provided_components),
            ..Default::default()
        };
        let compat = check_skin_template_compat(&skin, &[KitComponent::NanaCard]);
        assert!(!compat.compatible);
        assert_eq!(compat.kit_version_mismatch, Some((99, SKIN_KIT_VERSION)));
        assert!(compat.missing_components.is_empty());
    }

    struct MapResolver(BTreeMap<String, (Table, Arc<dyn crate::SkinFiles>)>);
    impl BaseResolver for MapResolver {
        fn base(&self, id: &str) -> Option<(Table, Arc<dyn crate::SkinFiles>)> {
            self.0.get(id).cloned()
        }
    }

    #[test]
    fn child_skin_inherits_parent_provided_components_without_silent_extras() {
        let parent_toml: &'static str = r#"
[meta]
schema = 6
id = "user.parent_kit"
version = "1.0.0"

[skin.kit]
version = 1
import = ["nana_card"]

[components.nana_card.surface]
radius = 18
"#;
        let child_toml: &'static str = r#"
[meta]
schema = 6
id = "user.child_kit"
base = "user.parent_kit"
version = "1.0.0"

[skin.kit]
version = 1
import = ["nana_badge"]
"#;
        let parent_files: Arc<dyn crate::SkinFiles> =
            Arc::new(skin_files("user.parent_kit", parent_toml.as_bytes()));
        let parent_tbl: Table = parent_toml.parse().unwrap();
        let resolver = MapResolver(BTreeMap::from([(
            "user.parent_kit".into(),
            (parent_tbl, parent_files),
        )]));

        let child_files = Arc::new(skin_files("user.child_kit", child_toml.as_bytes()));
        let loaded = load(child_files, SkinOrigin::Builtin, &resolver, "0.1.0").unwrap();
        let skin = &loaded.skin;

        assert!(
            skin.provided_components
                .contains_key(&KitComponent::NanaCard)
        );
        assert!(
            skin.provided_components
                .contains_key(&KitComponent::NanaBadge)
        );
        assert!(
            !skin
                .provided_components
                .contains_key(&KitComponent::NanaAlert)
        );
        assert_eq!(
            skin.provided_components[&KitComponent::NanaCard]
                .surface
                .radius,
            18.0
        );
    }

    #[test]
    fn import_from_external_skin_succeeds_and_rejects_missing_component() {
        let source_toml: &'static str = r#"
[meta]
schema = 6
id = "user.source_kit"
version = "1.0.0"

[skin.kit]
version = 1
import = ["nana_alert"]

[components.nana_alert.surface]
radius = 14
"#;
        let ok_toml: &'static str = r#"
[meta]
schema = 6
id = "user.consumer_ok"
version = "1.0.0"

[skin.kit]
version = 1
import_from = "user.source_kit"
import = ["nana_alert"]
"#;
        let missing_toml: &'static str = r#"
[meta]
schema = 6
id = "user.consumer_missing"
version = "1.0.0"

[skin.kit]
version = 1
import_from = "user.source_kit"
import = ["nana_card"]
"#;
        let source_files: Arc<dyn crate::SkinFiles> =
            Arc::new(skin_files("user.source_kit", source_toml.as_bytes()));
        let source_tbl: Table = source_toml.parse().unwrap();
        let resolver = MapResolver(BTreeMap::from([(
            "user.source_kit".into(),
            (source_tbl, source_files),
        )]));

        let loaded = load(
            Arc::new(skin_files("user.consumer_ok", ok_toml.as_bytes())),
            SkinOrigin::Builtin,
            &resolver,
            "0.1.0",
        )
        .unwrap();
        assert_eq!(
            loaded.skin.provided_components[&KitComponent::NanaAlert]
                .surface
                .radius,
            14.0
        );

        let errs = load(
            Arc::new(skin_files("user.consumer_missing", missing_toml.as_bytes())),
            SkinOrigin::Builtin,
            &resolver,
            "0.1.0",
        )
        .unwrap_err();
        assert!(errs.iter().any(|d| d.field == "skin.kit.import"));
    }

    #[test]
    fn validate_override_params_enforces_superset_and_enum_options() {
        let mut base = BTreeMap::new();
        base.insert(
            "mode".into(),
            ParamSpec {
                kind: ParamType::Enum,
                options: vec![
                    EnumOption {
                        id: "compact".into(),
                        ..Default::default()
                    },
                    EnumOption {
                        id: "full".into(),
                        ..Default::default()
                    },
                ],
                ..Default::default()
            },
        );
        base.insert(
            "show_cover".into(),
            ParamSpec {
                kind: ParamType::Bool,
                ..Default::default()
            },
        );

        let mut ok_override = base.clone();
        ok_override
            .get_mut("mode")
            .unwrap()
            .options
            .push(EnumOption {
                id: "ultra".into(),
                ..Default::default()
            });
        ok_override.insert(
            "accent_glow".into(),
            ParamSpec {
                kind: ParamType::Number,
                ..Default::default()
            },
        );
        assert!(validate_override_params(&base, &ok_override).is_ok());

        let mut missing_param = base.clone();
        missing_param.remove("show_cover");
        let err = validate_override_params(&base, &missing_param).unwrap_err();
        assert!(err.iter().any(|e| e.contains("show_cover")));

        let mut wrong_type = base.clone();
        wrong_type.get_mut("show_cover").unwrap().kind = ParamType::Number;
        let err = validate_override_params(&base, &wrong_type).unwrap_err();
        assert!(err.iter().any(|e| e.contains("type mismatch")));

        let mut missing_opt = base.clone();
        missing_opt.get_mut("mode").unwrap().options.pop();
        let err = validate_override_params(&base, &missing_opt).unwrap_err();
        assert!(err.iter().any(|e| e.contains("full")));
    }
}
