//! Skin Kit v1 contract, base-kit resolution, and compatibility validation.
//!
//! Skin Kit v1 defines the 14 medium-granularity UI components (`NanaFrame`
//! through `NanaCanvas`), density/variant patching, `[skin.kit]` imports, and
//! `[components.<snake_case_name>]` overrides in `skin.toml`.
//!
//! A skin ONLY provides a component when it explicitly defines
//! `[components.<name>]`, explicitly names it in `[skin.kit].import`, or
//! inherits it from a parent skin (`meta.base`). Missing components are NEVER
//! silently populated onto a skin.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use toml::{Table, Value};

use crate::load::{BaseResolver, SkinDiagnostic, deep_merge};
use crate::manifest::Skin;
pub use nanatype_template::skin_kit::*;
use nanatype_template::{DesignSystem, DesignSystemPatch};

const MAX_IMPORT_DEPTH: usize = 8;

/// Strictly verify whether `skin` satisfies all Skin Kit components used by a template.
///
/// Enforces strict zero-fallback compatibility: any used component missing from
/// `skin.provided_components` sets `compatible = false`.
pub fn check_skin_template_compat(
    skin: &Skin,
    used_components: &[KitComponent],
) -> SkinTemplateCompat {
    check_kit_compatibility(
        skin.skin_kit.as_ref().map(|c| c.version),
        &skin.provided_components,
        used_components,
    )
}

/// Parse `[skin.kit]` from a raw manifest table, emitting diagnostics for malformed fields.
pub(crate) fn extract_skin_kit_table(
    merged: &mut Table,
    out: &mut Vec<SkinDiagnostic>,
) -> Option<SkinKitConfig> {
    let skin_val = merged.remove("skin")?;
    let Value::Table(mut skin_tbl) = skin_val else {
        out.push(SkinDiagnostic::error("skin", "`[skin]` must be a table"));
        return None;
    };
    let kit_val = skin_tbl.remove("kit");
    for extra_key in skin_tbl.keys() {
        out.push(SkinDiagnostic::warning(
            format!("skin.{extra_key}"),
            "unknown field is ignored",
        ));
    }
    let kit_val = kit_val?;
    let Value::Table(kit_tbl) = kit_val else {
        out.push(SkinDiagnostic::error(
            "skin.kit",
            "`[skin.kit]` must be a table",
        ));
        return None;
    };
    for extra_key in kit_tbl.keys() {
        if !matches!(extra_key.as_str(), "version" | "import_from" | "import") {
            out.push(SkinDiagnostic::warning(
                format!("skin.kit.{extra_key}"),
                "unknown field is ignored",
            ));
        }
    }
    match Value::Table(kit_tbl).try_into::<SkinKitConfig>() {
        Ok(cfg) => Some(cfg),
        Err(e) => {
            out.push(SkinDiagnostic::error(
                "skin.kit",
                e.to_string().trim().to_owned(),
            ));
            None
        }
    }
}

/// Remove `[components]` from `merged` and validate its top-level component keys.
pub(crate) fn extract_components_table(
    merged: &mut Table,
    out: &mut Vec<SkinDiagnostic>,
) -> BTreeMap<KitComponent, KitComponentPatch> {
    let mut parsed = BTreeMap::new();
    let Some(val) = merged.remove("components") else {
        return parsed;
    };
    let Value::Table(tbl) = val else {
        out.push(SkinDiagnostic::error(
            "components",
            "`[components]` must be a table",
        ));
        return parsed;
    };
    for (key, value) in tbl {
        let Some(component) = KitComponent::from_snake_case(&key) else {
            out.push(SkinDiagnostic::error(
                format!("components.{key}"),
                format!("unknown or non-snake_case Skin Kit component `{key}`"),
            ));
            continue;
        };
        if matches!(
            component,
            KitComponent::NanaDialogue | KitComponent::NanaLog
        ) {
            out.push(SkinDiagnostic::error(
                format!("components.{key}"),
                format!(
                    "`[components.{key}]` is removed in Schema 5; use `[dialogue]` / `[history]` and `[design_system]` instead"
                ),
            ));
            continue;
        }
        let Value::Table(comp_tbl) = value else {
            out.push(SkinDiagnostic::error(
                format!("components.{key}"),
                format!("`[components.{key}]` must be a table"),
            ));
            continue;
        };
        match Value::Table(comp_tbl).try_into::<KitComponentPatch>() {
            Ok(patch) => {
                parsed.insert(component, patch);
            }
            Err(e) => {
                out.push(SkinDiagnostic::error(
                    format!("components.{key}"),
                    e.to_string().trim().to_owned(),
                ));
            }
        }
    }
    parsed
}

/// Resolve `[skin.kit]` and `[components.<name>]` for `skin` without silently adding missing components.
pub(crate) fn resolve_skin_kit_for_load(
    skin: &mut Skin,
    skin_kit: Option<SkinKitConfig>,
    explicit_components: BTreeMap<KitComponent, KitComponentPatch>,
    chain: &[Table],
    effective_ds: &DesignSystem,
    resolver: &dyn BaseResolver,
    out: &mut Vec<SkinDiagnostic>,
) {
    let mut visited = BTreeSet::new();
    if !skin.meta.id.is_empty() {
        visited.insert(skin.meta.id.clone());
    }

    let mut provided = BTreeMap::new();
    let mut overlay = SkinKitOverlay::default();

    // 1. Replay ancestor layers (excluding `chain[0]` which is the skin itself) from root down
    //    so inherited `[skin.kit].import` declarations are preserved even if a child overrides
    //    `[skin.kit].import`.
    for ancestor in chain.iter().skip(1).rev() {
        if let Some(cfg) = parse_skin_kit_lenient(ancestor) {
            resolve_imports_into(
                &cfg,
                effective_ds,
                resolver,
                &mut visited,
                &mut provided,
                Some(&mut overlay.imports),
                out,
                false,
            );
        }
    }

    // 2. Apply this skin's `[skin.kit]` (or inherited `[skin.kit]` if child omitted it).
    if let Some(cfg) = &skin_kit {
        if cfg.version != SKIN_KIT_VERSION {
            out.push(SkinDiagnostic::error(
                "skin.kit.version",
                format!(
                    "unsupported skin kit version {} (expected {})",
                    cfg.version, SKIN_KIT_VERSION
                ),
            ));
        }
        let overwrite_with_source = cfg
            .import_from
            .as_deref()
            .is_some_and(|s| s != BASE_KIT_SOURCE);
        resolve_imports_into(
            cfg,
            effective_ds,
            resolver,
            &mut visited,
            &mut provided,
            Some(&mut overlay.imports),
            out,
            overwrite_with_source,
        );
    }

    // 3. Merge explicit `[components.<snake_case_name>]` overrides (already deep-merged across `chain`).
    let mut resolved_overrides = BTreeMap::new();
    for (component, patch) in explicit_components {
        let mut style = provided
            .get(&component)
            .cloned()
            .unwrap_or_else(|| resolve_base_kit_component(effective_ds, component));
        patch.apply_to(&mut style);
        provided.insert(component, style.clone());
        resolved_overrides.insert(component, style);
        overlay.overrides.insert(component, patch);
    }

    skin.skin_kit = skin_kit;
    skin.kit_overlay = overlay;
    skin.components = resolved_overrides;
    skin.provided_components = Arc::new(provided);
}

fn parse_skin_kit_lenient(table: &Table) -> Option<SkinKitConfig> {
    let kit_val = table.get("skin")?.as_table()?.get("kit")?;
    kit_val.clone().try_into::<SkinKitConfig>().ok()
}

#[allow(clippy::too_many_arguments)]
fn resolve_imports_into(
    cfg: &SkinKitConfig,
    effective_ds: &DesignSystem,
    resolver: &dyn BaseResolver,
    visited: &mut BTreeSet<String>,
    provided: &mut BTreeMap<KitComponent, KitComponentStyle>,
    mut import_sources: Option<&mut BTreeMap<KitComponent, KitImportSource>>,
    out: &mut Vec<SkinDiagnostic>,
    overwrite_existing: bool,
) {
    if cfg.import.is_empty() {
        if let Some(source) = cfg.import_from.as_deref()
            && source != BASE_KIT_SOURCE
            && resolver.base(source).is_none()
        {
            out.push(SkinDiagnostic::error(
                "skin.kit.import_from",
                format!("skin `{source}` is not installed"),
            ));
        }
        return;
    }

    let source = cfg.import_from.as_deref().unwrap_or(BASE_KIT_SOURCE);
    if source == BASE_KIT_SOURCE {
        for &comp in &cfg.import {
            if overwrite_existing || !provided.contains_key(&comp) {
                provided.insert(comp, resolve_base_kit_component(effective_ds, comp));
                if let Some(sources) = import_sources.as_deref_mut() {
                    sources.insert(comp, KitImportSource::Base);
                }
            }
        }
        return;
    }

    let Some(source_components) = resolve_external_skin_components(source, resolver, visited, out)
    else {
        return;
    };
    for &comp in &cfg.import {
        if let Some(style) = source_components.get(&comp) {
            if overwrite_existing || !provided.contains_key(&comp) {
                provided.insert(comp, style.clone());
                if let Some(sources) = import_sources.as_deref_mut() {
                    sources.insert(comp, KitImportSource::External(Box::new(style.clone())));
                }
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

fn resolve_external_skin_components(
    source_id: &str,
    resolver: &dyn BaseResolver,
    visited: &mut BTreeSet<String>,
    out: &mut Vec<SkinDiagnostic>,
) -> Option<BTreeMap<KitComponent, KitComponentStyle>> {
    if visited.contains(source_id) || visited.len() >= MAX_IMPORT_DEPTH {
        out.push(SkinDiagnostic::error(
            "skin.kit.import_from",
            format!("skin kit import cycle or depth > {MAX_IMPORT_DEPTH}: `{source_id}`"),
        ));
        return None;
    }
    let Some((raw, _)) = resolver.base(source_id) else {
        out.push(SkinDiagnostic::error(
            "skin.kit.import_from",
            format!("skin `{source_id}` is not installed"),
        ));
        return None;
    };
    visited.insert(source_id.to_owned());

    // Collect `meta.base` chain for the source skin.
    let mut chain = vec![raw];
    let mut next_base = chain[0]
        .get("meta")
        .and_then(Value::as_table)
        .and_then(|m| m.get("base"))
        .and_then(Value::as_str)
        .map(str::to_owned);
    let mut seen_bases = BTreeSet::new();
    while let Some(base_id) = next_base.take() {
        if seen_bases.contains(&base_id) || seen_bases.len() >= MAX_IMPORT_DEPTH {
            break;
        }
        seen_bases.insert(base_id.clone());
        let Some((base_raw, _)) = resolver.base(&base_id) else {
            break;
        };
        next_base = base_raw
            .get("meta")
            .and_then(Value::as_table)
            .and_then(|m| m.get("base"))
            .and_then(Value::as_str)
            .map(str::to_owned);
        chain.push(base_raw);
    }

    let mut merged = Table::new();
    for layer in chain.iter().rev() {
        deep_merge(&mut merged, layer);
    }
    let mut dummy_diags = Vec::new();
    let cfg = extract_skin_kit_table(&mut merged, &mut dummy_diags);
    let explicit_comps = extract_components_table(&mut merged, &mut dummy_diags);
    let ds = merged
        .remove("design_system")
        .and_then(|v| v.try_into::<DesignSystemPatch>().ok())
        .map(|patch| {
            let mut base = Value::Table(merged.clone())
                .try_into::<Skin>()
                .ok()
                .map(|skin| crate::lower::lower_design_system(&skin))
                .unwrap_or_default();
            let mut dummy = Vec::new();
            patch.apply_to(&mut base, &mut dummy);
            base
        })
        .or_else(|| {
            Value::Table(merged.clone())
                .try_into::<Skin>()
                .ok()
                .map(|skin| crate::lower::lower_design_system(&skin))
        })
        .unwrap_or_default();

    let mut result = BTreeMap::new();
    for ancestor in chain.iter().skip(1).rev() {
        if let Some(anc_cfg) = parse_skin_kit_lenient(ancestor) {
            resolve_imports_into(
                &anc_cfg,
                &ds,
                resolver,
                visited,
                &mut result,
                None,
                out,
                false,
            );
        }
    }
    if let Some(cfg) = &cfg {
        resolve_imports_into(cfg, &ds, resolver, visited, &mut result, None, out, true);
    }
    for (comp, patch) in explicit_comps {
        let mut style = result
            .get(&comp)
            .cloned()
            .unwrap_or_else(|| resolve_base_kit_component(&ds, comp));
        patch.apply_to(&mut style);
        result.insert(comp, style);
    }

    visited.remove(source_id);
    Some(result)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::load::{SkinOrigin, load};
    use nanatype_model::Rgba8;
    use nanatype_pkg::MemoryFiles;
    use nanatype_template::{
        ColorRole, DesignSystem, EnumOption, ParamSpec, ParamType, ThemeColor,
    };

    #[test]
    fn kit_component_tags_roundtrip_all_14() {
        assert_eq!(KitComponent::ALL.len(), 14);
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
    fn base_kit_resolves_all_14_and_applies_variant_and_density_safely() {
        let ds = DesignSystem::default();
        let all = all_base_kit_components(&ds);
        assert_eq!(all.len(), 14);

        let card = resolve_base_kit_component(&ds, KitComponent::NanaCard);
        for v in STANDARD_VARIANTS {
            assert!(
                card.variants.contains_key(v),
                "missing standard variant {v}"
            );
        }
        let accent = card.resolve(Some("accent"), Some(KitDensity::Compact));
        assert_eq!(
            accent.surface.border_color,
            ThemeColor::Legacy(ColorRole::Accent)
        );
        assert_eq!(accent.surface.color, card.surface.color);
        assert_eq!(
            accent.surface.padding,
            card.surface.padding.map(|p| p * 0.75)
        );
        // Density must not invent or override caller width/height bounds.
        assert_eq!(accent.layout.min_width, card.layout.min_width);
        assert_eq!(accent.layout.max_width, card.layout.max_width);
        assert_eq!(accent.layout.min_height, card.layout.min_height);
        assert_eq!(accent.layout.max_height, card.layout.max_height);

        let badge = resolve_base_kit_component(&ds, KitComponent::NanaBadge);
        let badge_accent = badge.resolve(Some("accent"), None);
        assert_eq!(
            badge_accent.surface.color,
            ThemeColor::Legacy(ColorRole::Accent)
        );
        assert_eq!(
            badge_accent.body.as_ref().and_then(|s| s.effective_color()),
            Some(ThemeColor::TextOnAccent),
        );

        let progress = resolve_base_kit_component(&ds, KitComponent::NanaProgress);
        let progress_accent = progress.resolve(Some("accent"), None);
        assert_ne!(
            progress_accent.surface.color,
            ThemeColor::Legacy(ColorRole::Accent)
        );

        let list_item = resolve_base_kit_component(&ds, KitComponent::NanaListItem);
        assert!(list_item.surface.padding[0] >= list_item.surface.padding[1]);
        let alert = resolve_base_kit_component(&ds, KitComponent::NanaAlert);
        assert!(alert.surface.padding[0] >= alert.surface.padding[1]);
    }

    fn skin_files(id: &str, skin_toml: &'static [u8]) -> MemoryFiles {
        let pkg = format!(
            "format = 1\nschema = 5\nid = \"{id}\"\nversion = \"1.0.0\"\ncapabilities = [\"skin\"]\n"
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
schema = 5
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

        // Standalone manifest preserves [skin.kit] and [components.*].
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
schema = 5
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
schema = 5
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
schema = 5
id = "user.bad_comp"
version = "1.0.0"

[components.nana_unknown]
"#,
        );
        let errs = load(Arc::new(bad_comp), SkinOrigin::Builtin, &(), "0.1.0").unwrap_err();
        assert!(errs.iter().any(|d| d.field == "components.nana_unknown"));
    }

    #[test]
    fn compat_reports_kit_version_mismatch() {
        let mut provided_components = BTreeMap::new();
        provided_components.insert(
            KitComponent::NanaCard,
            resolve_base_kit_component(&DesignSystem::default(), KitComponent::NanaCard),
        );
        let skin = Skin {
            skin_kit: Some(SkinKitConfig {
                version: 99,
                import_from: None,
                import: vec![KitComponent::NanaCard],
            }),
            provided_components: Arc::new(provided_components),
            ..Skin::default()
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
schema = 5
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
schema = 5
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
                .contains_key(&KitComponent::NanaDialogue)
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
schema = 5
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
schema = 5
id = "user.consumer_ok"
version = "1.0.0"

[skin.kit]
version = 1
import_from = "user.source_kit"
import = ["nana_alert"]
"#;
        let missing_toml: &'static str = r#"
[meta]
schema = 5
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

        // Superset with extra param and extra enum option succeeds.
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

        // Missing base param fails.
        let mut missing_param = base.clone();
        missing_param.remove("show_cover");
        let err = validate_override_params(&base, &missing_param).unwrap_err();
        assert!(err.iter().any(|e| e.contains("show_cover")));

        // Type mismatch fails.
        let mut wrong_type = base.clone();
        wrong_type.get_mut("show_cover").unwrap().kind = ParamType::Number;
        let err = validate_override_params(&base, &wrong_type).unwrap_err();
        assert!(err.iter().any(|e| e.contains("type mismatch")));

        // Missing enum option fails.
        let mut missing_opt = base.clone();
        missing_opt.get_mut("mode").unwrap().options.pop();
        let err = validate_override_params(&base, &missing_opt).unwrap_err();
        assert!(err.iter().any(|e| e.contains("full")));
    }

    #[test]
    fn finalize_skin_recomputes_provided_components_from_design_system() {
        let reg = crate::SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
        let mut skin = (*reg.load("nanatype.halo").unwrap().skin).clone();
        let new_accent = Rgba8::rgb(12, 198, 134);
        skin.design_system_mut().palette.accent = new_accent;
        crate::finalize_skin(&mut skin);

        let ds_resolved = skin.effective_design_system();
        assert_eq!(ds_resolved.palette.accent, new_accent);
        let badge = skin
            .provided_components
            .get(&KitComponent::NanaBadge)
            .expect("halo provides NanaBadge");
        assert_eq!(badge, &skin.components[&KitComponent::NanaBadge]);
    }

    #[test]
    fn schema5_rejects_components_nana_dialogue_and_nana_log() {
        let bad_dialogue = skin_files(
            "user.bad_nana_dialogue",
            br#"
[meta]
schema = 5
id = "user.bad_nana_dialogue"
version = "1.0.0"

[components.nana_dialogue.surface]
radius = 8
"#,
        );
        let errs = load(Arc::new(bad_dialogue), SkinOrigin::Builtin, &(), "0.1.0").unwrap_err();
        assert!(errs.iter().any(|d| d.field == "components.nana_dialogue"));

        let bad_log = skin_files(
            "user.bad_nana_log",
            br#"
[meta]
schema = 5
id = "user.bad_nana_log"
version = "1.0.0"

[components.nana_log.surface]
radius = 8
"#,
        );
        let errs = load(Arc::new(bad_log), SkinOrigin::Builtin, &(), "0.1.0").unwrap_err();
        assert!(errs.iter().any(|d| d.field == "components.nana_log"));
    }

    #[test]
    fn resolve_kit_style_preserves_slot_font_and_falls_back_to_standard_variant() {
        let mut ds = DesignSystem::default();
        ds.typography.heading.font = crate::manifest::FontRole::Name;
        ds.typography.heading.size = 22.0;

        let mut card = resolve_base_kit_component(&ds, KitComponent::NanaCard);
        card.variants.remove("accent");
        let resolved = resolve_kit_style(
            &ds,
            KitComponent::NanaCard,
            &card,
            Some("accent"),
            Some(KitDensity::Compact),
        );
        assert_eq!(
            resolved.surface.border_color,
            ThemeColor::Legacy(ColorRole::Accent)
        );
        assert_eq!(resolved.heading.font, crate::manifest::FontRole::Name);
        assert_eq!(resolved.heading.size, 22.0);
        assert_eq!(resolved.padding, [9.0, 8.0, 9.0, 8.0]);
    }
}
