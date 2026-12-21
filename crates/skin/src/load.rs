//! 3-stage skin loader (Schema 6):
//!
//! - **Stage 1 (`RawSkinManifest`)**: Deep-merges the `meta.base` inheritance chain,
//!   expands responsive layouts once, compiles `[params.*]` placeholders, and validates
//!   the merged TOML table via `TrackedValue` unknown-key tracking.
//! - **Stage 2 (`lower_table`)**: Pure lowering into typed [`Skin`], [`DesignSystem`],
//!   surface-aligned sections, and resolved Skin Kit components in one pass.
//! - **Stage 3 (`PreparedSkin`)**: Compiles Vue templates, validates values/files/pipelines,
//!   and prepares GPU shader/material payloads into [`PreparedSkin`].

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use toml::{Table, Value};

use crate::fonts::{BuiltinFonts, builtin_path, is_builtin_font};
use crate::lower::{SkinLoweringOptions, lower_table};
use crate::manifest::{FileKind, SKIN_SCHEMA, Skin};
use crate::prepared::PreparedSkin;
use crate::raw::parse_raw_manifest;
pub use nanatype_pkg::{
    DiagnosticTarget, LayeredFiles, MANIFEST, Severity, SkinDiagnostic, SkinOrigin, deep_merge,
};
use nanatype_pkg::{FileError, SkinFiles, read_package_meta, read_skin_table};
use nanatype_template::{check_borders, check_decor, check_shape, in_range};
use nanatype_wgsl::{LoadMaterialsInput, LoadShadersInput, ShaderLayoutUsage, ShaderParamKind};

pub const MAX_IMAGE_SIDE: usize = 8192;
const MAX_BASE_DEPTH: usize = 8;

#[derive(Debug, Clone)]
pub struct LoadedSkin {
    pub skin: Arc<PreparedSkin>,
    pub files: Arc<dyn SkinFiles>,
    pub origin: SkinOrigin,
    pub warnings: Vec<SkinDiagnostic>,
}

/// Look up a base skin's raw manifest table and files by id.
pub trait BaseResolver {
    fn base(&self, id: &str) -> Option<(Table, Arc<dyn SkinFiles>)>;
}

impl BaseResolver for () {
    fn base(&self, _: &str) -> Option<(Table, Arc<dyn SkinFiles>)> {
        None
    }
}

/// The specs a responsive layout overrides field by field.
const LAYOUT_SPECS: [&str; 4] = ["box", "nameplate", "portrait", "continue"];

/// Every layout table under `dialogue.responsive`.
fn responsive_layouts(dialogue: &mut Table) -> Vec<&mut Table> {
    let Some(Value::Table(responsive)) = dialogue.get_mut("responsive") else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (key, value) in responsive.iter_mut() {
        match (key.as_str(), value) {
            ("landscape" | "portrait" | "single_line", Value::Table(layout)) => out.push(layout),
            ("rules", Value::Array(rules)) => out.extend(rules.iter_mut().filter_map(|rule| {
                match rule.as_table_mut()?.get_mut("layout")? {
                    Value::Table(layout) => Some(layout),
                    _ => None,
                }
            })),
            _ => {}
        }
    }
    out
}

/// Responsive layouts are partial: each spec a layout names becomes the base
/// dialogue's spec with the layout's fields deep-merged in (arrays replace),
/// then the dotted `unset` paths are removed. Afterwards every layout holds
/// complete specs, as if written out in full, and `unset` is gone.
fn expand_responsive(merged: &mut Table, out: &mut Vec<SkinDiagnostic>) {
    let Some(Value::Table(dialogue)) = merged.get_mut("dialogue") else {
        return;
    };
    let base = dialogue.clone();
    for layout in responsive_layouts(dialogue) {
        let unset: Vec<String> = match layout.remove("unset").map(Value::try_into).transpose() {
            Ok(unset) => unset.unwrap_or_default(),
            Err(_) => {
                out.push(SkinDiagnostic::error(
                    "dialogue.responsive.unset",
                    "must be a list of dotted field paths",
                ));
                continue;
            }
        };
        for key in LAYOUT_SPECS {
            if let (Some(Value::Table(over)), Some(Value::Table(spec))) =
                (layout.get(key), base.get(key))
            {
                let mut spec = spec.clone();
                deep_merge(&mut spec, over);
                layout.insert(key.into(), Value::Table(spec));
            }
        }
        for path in unset {
            let (parents, last) = path.rsplit_once('.').unwrap_or(("", &path));
            let table = parents
                .split('.')
                .filter(|p| !p.is_empty())
                .try_fold(&mut *layout, |t, p| t.get_mut(p)?.as_table_mut());
            if table.and_then(|t| t.remove(last)).is_none() {
                out.push(SkinDiagnostic::warning(
                    "dialogue.responsive.unset",
                    format!("`{path}` names no field of this layout"),
                ));
            }
        }
    }
}

/// Inverse of [`expand_responsive`]: reduce each layout's specs to the fields
/// that differ from the base dialogue, listing dropped ones under `unset`.
fn prune_responsive(dialogue: &mut Table) {
    fn diff(over: &mut Table, base: &Table, path: &str, unset: &mut Vec<Value>) {
        for key in base.keys().filter(|k| !over.contains_key(*k)) {
            unset.push(Value::String(format!("{path}.{key}")));
        }
        over.retain(|key, value| match (value, base.get(key)) {
            (value, Some(b)) if value == b => false,
            (Value::Table(t), Some(Value::Table(b))) => {
                diff(t, b, &format!("{path}.{key}"), unset);
                !t.is_empty()
            }
            _ => true,
        });
    }
    let base = dialogue.clone();
    for layout in responsive_layouts(dialogue) {
        let mut unset = Vec::new();
        for key in LAYOUT_SPECS {
            if let (Some(Value::Table(over)), Some(Value::Table(spec))) =
                (layout.get_mut(key), base.get(key))
            {
                diff(over, spec, key, &mut unset);
            }
        }
        if !unset.is_empty() {
            layout.insert("unset".into(), Value::Array(unset));
        }
    }
}

/// A self-contained manifest with contextual defaults omitted and responsive
/// layouts reduced to their differences; `toml::to_string` writes it with
/// short arrays on one line.
pub fn standalone_manifest(prepared: &PreparedSkin) -> Result<Table, toml::ser::Error> {
    standalone_manifest_inner(prepared, true)
}

pub(crate) fn standalone_skin_manifest(prepared: &PreparedSkin) -> Result<Table, toml::ser::Error> {
    standalone_manifest_inner(prepared, false)
}

fn standalone_manifest_inner(
    prepared: &PreparedSkin,
    include_meta: bool,
) -> Result<Table, toml::ser::Error> {
    fn prune(table: &mut Table, defaults: &Table, path_depth: usize, preserve_empty_arrays: bool) {
        let has_surface_override = table.contains_key("surface");
        let has_inherits = table.contains_key("inherits");
        table.retain(|key, value| {
            if path_depth == 0
                && matches!(
                    key,
                    "components"
                        | "params"
                        | "param_groups"
                        | "presets"
                        | "param_checks"
                        | "shaders"
                        | "materials"
                        | "pipelines"
                        | "skin"
                )
            {
                return true;
            }
            if has_surface_override && key != "margin" && key != "width_fraction" {
                return true;
            }
            if (has_inherits || preserve_empty_arrays)
                && matches!(key, "decor" | "shader_effects")
                && matches!(value, Value::Array(a) if a.is_empty())
            {
                return true;
            }
            let Some(default) = defaults.get(key) else {
                return true;
            };
            if value == default {
                return false;
            }
            if let (Value::Table(t), Value::Table(d)) = (value, default) {
                let next_preserve = preserve_empty_arrays
                    || key == "responsive"
                    || key == "surfaces"
                    || has_inherits;
                prune(t, d, path_depth + 1, next_preserve);
                return !t.is_empty();
            }
            true
        });
    }

    let mut resolved = prepared.skin.clone();
    resolved.meta.base = None;
    let Value::Table(mut table) = Value::try_from(&resolved)? else {
        unreachable!()
    };
    if !prepared.has_explicit_design_system {
        table.remove("design_system");
    } else if let Some(raw) = &prepared.raw_table {
        // Preserve `surfaces.*.inherits` declarations instead of expanding inherited fields.
        if let (Some(Value::Table(raw_ds)), Some(Value::Table(out_ds))) =
            (raw.get("design_system"), table.get_mut("design_system"))
            && let (Some(Value::Table(raw_surfs)), Some(Value::Table(out_surfs))) =
                (raw_ds.get("surfaces"), out_ds.get_mut("surfaces"))
        {
            for (k, v) in raw_surfs {
                if k == "custom" {
                    if let (Some(rc), Some(oc)) = (
                        v.as_table(),
                        out_surfs.get_mut("custom").and_then(Value::as_table_mut),
                    ) {
                        for (ck, cv) in rc {
                            if cv.as_table().is_some_and(|t| t.contains_key("inherits")) {
                                oc.insert(ck.clone(), cv.clone());
                            }
                        }
                    }
                } else if v.as_table().is_some_and(|t| t.contains_key("inherits")) {
                    out_surfs.insert(k.clone(), v.clone());
                }
            }
        }
    }
    if let Some(raw) = &prepared.raw_table
        && let Some(components) = raw.get("components")
    {
        table.insert("components".into(), components.clone());
    }
    if let Some(kit) = table.remove("skin_kit") {
        let mut skin_tbl = Table::new();
        skin_tbl.insert("kit".into(), kit);
        table.insert("skin".into(), Value::Table(skin_tbl));
    }
    // Preserve inherited `[skin.kit]` imports when detaching from `meta.base`.
    if !prepared.inherited_kit_imports.is_empty() {
        let mut merged_imports: Vec<crate::KitComponent> =
            prepared.inherited_kit_imports.iter().copied().collect();
        let mut version = crate::SKIN_KIT_VERSION;
        let mut import_from = None;
        if let Some(cfg) = &prepared.skin_kit {
            version = cfg.version;
            import_from = cfg.import_from.clone();
            for &comp in &cfg.import {
                if !merged_imports.contains(&comp) {
                    merged_imports.push(comp);
                }
            }
        }
        let combined = crate::SkinKitConfig {
            version,
            import_from,
            import: merged_imports,
        };
        if let Ok(kit_val) = Value::try_from(&combined) {
            let mut skin_tbl = Table::new();
            skin_tbl.insert("kit".into(), kit_val);
            table.insert("skin".into(), Value::Table(skin_tbl));
        }
    }

    crate::params::restore_placeholders(&mut table, &prepared.param_sites);
    if !include_meta {
        table.remove("meta");
    }
    if let Some(Value::Table(dialogue)) = table.get_mut("dialogue") {
        prune_responsive(dialogue);
    }

    let Value::Table(defaults) = Value::try_from(Skin::default())? else {
        unreachable!()
    };
    prune(&mut table, &defaults, 0, false);
    Ok(table)
}

fn base_id(table: &Table) -> Option<String> {
    table
        .get("meta")
        .and_then(Value::as_table)
        .and_then(|m| m.get("base"))
        .and_then(Value::as_str)
        .map(str::to_owned)
}

/// Load and validate a skin completely (Stage 1 -> Stage 2 -> Stage 3 including GPU prep & assets).
pub fn load(
    files: Arc<dyn SkinFiles>,
    origin: SkinOrigin,
    resolver: &dyn BaseResolver,
    app_version: &str,
) -> Result<LoadedSkin, Vec<SkinDiagnostic>> {
    load_impl(
        files,
        origin,
        resolver,
        app_version,
        true,
        true,
        &mut BTreeSet::new(),
    )
}

/// Defer GPU program compilation/texture decoding until selection.
/// Built-in packages during startup/rescan pass `validate_assets = false` (they are CI-tested).
pub(crate) fn load_preview(
    files: Arc<dyn SkinFiles>,
    origin: SkinOrigin,
    resolver: &dyn BaseResolver,
    app_version: &str,
    validate_assets: bool,
) -> Result<LoadedSkin, Vec<SkinDiagnostic>> {
    load_impl(
        files,
        origin,
        resolver,
        app_version,
        false,
        validate_assets,
        &mut BTreeSet::new(),
    )
}

/// Single-pipeline recursive entry used by `[skin.kit].import_from = "<skin_id>"`.
pub(crate) fn load_for_kit_import(
    files: Arc<dyn SkinFiles>,
    resolver: &dyn BaseResolver,
    app_version: &str,
    visited: &mut BTreeSet<String>,
) -> Result<Arc<PreparedSkin>, Vec<SkinDiagnostic>> {
    load_impl(
        files,
        SkinOrigin::Builtin,
        resolver,
        app_version,
        false,
        false,
        visited,
    )
    .map(|loaded| loaded.skin)
}

fn load_impl(
    files: Arc<dyn SkinFiles>,
    origin: SkinOrigin,
    resolver: &dyn BaseResolver,
    app_version: &str,
    prepare_shaders: bool,
    validate_assets: bool,
    kit_visited: &mut BTreeSet<String>,
) -> Result<LoadedSkin, Vec<SkinDiagnostic>> {
    let raw = read_skin_table(&*files).map_err(|d| vec![d])?;
    let own_meta = read_package_meta(&*files).map_err(|d| vec![d])?;
    let mut diagnostics = Vec::new();

    // --- Stage 1: Merge base chain, expand responsive once, compile params, parse RawSkinManifest ---
    let mut chain = vec![raw];
    let mut layers = vec![files.clone()];
    let mut next = own_meta.base.clone().or_else(|| base_id(&chain[0]));
    let mut seen = Vec::new();
    while let Some(id) = next.take() {
        if seen.contains(&id) || seen.len() >= MAX_BASE_DEPTH {
            return Err(vec![SkinDiagnostic::error(
                "meta.base",
                format!("base chain loops or is deeper than {MAX_BASE_DEPTH}: {id}"),
            )]);
        }
        seen.push(id.clone());
        match resolver.base(&id) {
            Some((table, base_files)) => {
                next = base_id(&table);
                chain.push(table);
                layers.push(base_files);
            }
            None => {
                return Err(vec![SkinDiagnostic::error(
                    "meta.base",
                    format!("base skin `{id}` is not installed"),
                )]);
            }
        }
    }

    let mut merged = Table::new();
    for table in chain.iter().rev() {
        deep_merge(&mut merged, table);
    }

    let mut own = Value::try_from(&own_meta)
        .ok()
        .and_then(|v| match v {
            Value::Table(t) => Some(t),
            _ => None,
        })
        .unwrap_or_default();
    if let Some(Value::Table(base_meta)) = merged.get("meta") {
        for (k, v) in base_meta {
            if !matches!(
                k.as_str(),
                "id" | "version" | "name" | "description" | "author" | "license"
            ) {
                own.entry(k.clone()).or_insert_with(|| v.clone());
            }
        }
    }
    merged.insert("meta".into(), Value::Table(own));

    expand_responsive(&mut merged, &mut diagnostics);

    if merged.contains_key("templates") {
        return Err(vec![SkinDiagnostic::error(
            "templates",
            "`[templates]` in `skin.toml` is removed; define scenes in `templates/*.vue` instead",
        )]);
    }
    if merged
        .get("dialogue")
        .and_then(|d| d.get("reveal"))
        .and_then(|r| r.get("handwriting"))
        .is_some()
    {
        return Err(vec![SkinDiagnostic::error(
            "dialogue.reveal.handwriting",
            "removed: declare the stroke file as [data.<id>] (format = \"nthz\") in package.toml \
             and feed the entrance material from a `text.stroke_time_map` pipeline",
        )]);
    }

    let (substituted, param_sites, default_params) =
        crate::params::compile(&merged, &mut diagnostics);
    if diagnostics.iter().any(|d| d.severity == Severity::Error) {
        return Err(diagnostics);
    }

    // Validate `[skin.kit]` and `[components.*]` keys early for clean field-targeted diagnostics.
    let parsed_skin_kit = crate::skin_kit::extract_skin_kit_table(&substituted, &mut diagnostics);
    crate::skin_kit::validate_components_keys(&substituted, &mut diagnostics);
    if diagnostics.iter().any(|d| d.severity == Severity::Error) {
        return Err(diagnostics);
    }

    // Stage 1 deserialization with automatic unknown-key tracking across the entire manifest!
    if let Err(msg) = parse_raw_manifest(&substituted, &mut diagnostics) {
        let mut diag = SkinDiagnostic::error(MANIFEST, msg.clone());
        if let Some(key) = msg.rsplit('`').nth(1)
            && !key.is_empty()
        {
            diag = diag.with_target(DiagnosticTarget::Manifest {
                file: MANIFEST.into(),
                keys: key.split('.').map(str::to_owned).collect(),
            });
        }
        return Err(vec![diag]);
    }

    // Resolve external/inherited `[skin.kit]` dependencies via the single loader path.
    let (inherited_kit_imports, external_kit_imports) = crate::skin_kit::resolve_kit_dependencies(
        &own_meta.id,
        parsed_skin_kit.as_ref(),
        &chain,
        resolver,
        app_version,
        kit_visited,
        &mut diagnostics,
    );

    // --- Stage 2: Pure lowering into Skin + DesignSystem + provided_components ---
    let lowered = match lower_table(
        &merged,
        &param_sites,
        &default_params,
        parsed_skin_kit,
        &inherited_kit_imports,
        &external_kit_imports,
        &SkinLoweringOptions::default(),
        &mut diagnostics,
    ) {
        Ok(l) => l,
        Err(msg) => {
            let mut diag = SkinDiagnostic::error(MANIFEST, msg.clone());
            if let Some(key) = msg.rsplit('`').nth(1)
                && !key.is_empty()
            {
                diag = diag.with_target(DiagnosticTarget::Manifest {
                    file: MANIFEST.into(),
                    keys: key.split('.').map(str::to_owned).collect(),
                });
            }
            return Err(vec![diag]);
        }
    };

    // --- Stage 3: Assemble PreparedSkin, load templates, validate, prepare GPU ---
    let mut prepared = PreparedSkin {
        skin: lowered.skin,
        raw_table: Some(Arc::new(merged)),
        param_sites,
        param_values: Arc::new(default_params),
        has_explicit_design_system: lowered.has_explicit_design_system,
        shader_programs: BTreeMap::new(),
        material_programs: BTreeMap::new(),
        material_bindings: BTreeMap::new(),
        templates: BTreeMap::new(),
        provided_components: Arc::new(lowered.provided_components),
        external_kit_imports: Arc::new(external_kit_imports),
        inherited_kit_imports: Arc::from(inherited_kit_imports),
        decor_indices: Vec::new(),
        decor_scale: lowered.decor_scale,
        name_scale: lowered.name_scale,
        speaker_decor_hidden: lowered.speaker_decor_hidden,
    };

    let files: Arc<dyn SkinFiles> = if layers.len() == 1 {
        files
    } else {
        Arc::new(LayeredFiles::new(layers))
    };
    crate::template::load_vue_templates_into(&*files, &mut prepared.templates, &mut diagnostics);
    validate_values(&prepared, app_version, &mut diagnostics);
    if validate_assets {
        validate_files(&prepared, &*files, &mut diagnostics);
    }
    crate::params::finish(&prepared, app_version, &mut diagnostics);
    diagnostics.extend(crate::pipeline::validate(&prepared, crate::PROCESSORS));
    if prepare_shaders {
        prepare_gpu(&mut prepared, &*files, true, &mut diagnostics);
    }
    if diagnostics.iter().any(|d| d.severity == Severity::Error) {
        diagnostics.sort_by_key(|d| std::cmp::Reverse(d.severity));
        return Err(diagnostics);
    }
    Ok(LoadedSkin {
        skin: Arc::new(prepared),
        files,
        origin,
        warnings: diagnostics,
    })
}

/// Every check that needs no file: cheap enough to rerun per param change.
pub(crate) fn validate_values(
    prepared: &PreparedSkin,
    app_version: &str,
    out: &mut Vec<SkinDiagnostic>,
) {
    let skin = &prepared.skin;
    let meta = &skin.meta;
    if meta.schema != SKIN_SCHEMA {
        out.push(SkinDiagnostic::error(
            "meta.schema",
            format!(
                "schema {} is unsupported by this app ({SKIN_SCHEMA})",
                meta.schema
            ),
        ));
    }
    if !crate::package::valid_id(&meta.id) {
        out.push(SkinDiagnostic::error(
            "meta.id",
            "id must be 1–64 characters of a-z, 0-9, `.`, `-` or `_`",
        ));
    }
    match (
        crate::package::version_tuple(&meta.min_app),
        crate::package::version_tuple(app_version),
    ) {
        (Some(need), Some(have)) if need > have => out.push(SkinDiagnostic::error(
            "meta.min_app",
            format!("needs NanaType {} or newer", meta.min_app),
        )),
        (None, _) => out.push(SkinDiagnostic::error("meta.min_app", "not a version")),
        _ => {}
    }
    if crate::package::version_tuple(&meta.version).is_none() {
        out.push(SkinDiagnostic::warning("meta.version", "not a version"));
    }

    let d = &skin.dialogue;
    if let Some(spec) = &d.responsive {
        if spec.rules.len() > 16 {
            out.push(SkinDiagnostic::error(
                "dialogue.responsive.rules",
                "at most 16 layout rules",
            ));
        }
        for rule in &spec.rules {
            if !in_range(rule.max_width, 1.0, 8192.0) || !in_range(rule.max_height, 1.0, 8192.0) {
                out.push(SkinDiagnostic::error(
                    "dialogue.responsive.rules",
                    "thresholds must be finite and within 1–8192",
                ));
            }
        }
        for layout in spec.layouts() {
            if layout.padding.is_some_and(|p| !p.all_in_range(0.0, 4096.0)) {
                out.push(SkinDiagnostic::error(
                    "dialogue.responsive.padding",
                    "must be finite and within 0–4096",
                ));
            }
            let mut v = d.clone();
            v.responsive = None;
            layout.apply_to(&mut v);
            if !in_range(v.nameplate.size, 4.0, 400.0)
                || !in_range(v.continue_.size, 4.0, 400.0)
                || !in_range(v.box_.width_fraction, 0.1, 1.0)
                || v.nameplate
                    .offset
                    .iter()
                    .chain(v.portrait.offset.iter())
                    .any(|v| !in_range(*v, -4096.0, 4096.0))
                || v.nameplate
                    .padding
                    .iter()
                    .any(|v| !in_range(*v, 0.0, 1024.0))
                || v.portrait.size.iter().any(|v| !in_range(*v, 0.0, 4096.0))
            {
                out.push(SkinDiagnostic::error(
                    "dialogue.responsive",
                    "invalid label, portrait or box dimensions",
                ));
            }
            validate_dialogue_shapes(&v, out);
        }
    }
    if !in_range(d.region[0], 160.0, 4096.0) || !in_range(d.region[1], 60.0, 4096.0) {
        out.push(SkinDiagnostic::error(
            "dialogue.region",
            "region must be 160–4096 × 60–4096",
        ));
    }
    if !in_range(d.overscan, 0.0, 256.0) {
        out.push(SkinDiagnostic::error("dialogue.overscan", "must be 0–256"));
    }
    for (field, size) in [
        ("dialogue.text.size", d.text.size),
        ("dialogue.nameplate.size", d.nameplate.size),
        ("history.text.size", skin.history.text.size),
        ("history.name_size", skin.history.name_size),
    ] {
        if !in_range(size, 4.0, 400.0) {
            out.push(SkinDiagnostic::error(field, "font size must be 4–400"));
        }
    }
    if !in_range(d.text.line_height, 0.8, 4.0) {
        out.push(SkinDiagnostic::error(
            "dialogue.text.line_height",
            "must be 0.8–4",
        ));
    }
    if !in_range(d.box_.width_fraction, 0.1, 1.0) {
        out.push(SkinDiagnostic::error(
            "dialogue.box.width_fraction",
            "must be 0.1–1",
        ));
    }
    if d.reveal.base_ms == 0 || d.reveal.base_ms > 2000 {
        out.push(SkinDiagnostic::error(
            "dialogue.reveal.base_ms",
            "must be 1–2000",
        ));
    }
    if let Some(scramble) = &d.reveal.scramble {
        if scramble.alphabet.is_empty()
            || scramble.alphabet.chars().count() > 128
            || !scramble.alphabet.chars().all(|c| c.is_ascii_graphic())
        {
            out.push(SkinDiagnostic::error(
                "dialogue.reveal.scramble.alphabet",
                "must contain 1–128 printable ASCII characters",
            ));
        }
        for (field, value) in [
            ("interval_ms", scramble.interval_ms),
            ("entrance_ms", scramble.entrance_ms),
            ("exit_ms", scramble.exit_ms),
        ] {
            if value == 0 || value > 2000 {
                out.push(SkinDiagnostic::error(
                    format!("dialogue.reveal.scramble.{field}"),
                    "must be 1–2000",
                ));
            }
        }
        if scramble.exit_hold_ms >= scramble.exit_ms {
            out.push(SkinDiagnostic::error(
                "dialogue.reveal.scramble.exit_hold_ms",
                "must be shorter than exit_ms",
            ));
        }
    }
    if let Some(light) = &d.reveal.light {
        for (field, value, lo, hi) in [
            ("dialogue.reveal.light.intensity", light.intensity, 0.0, 2.0),
            ("dialogue.reveal.light.radius", light.radius, 1.0, 32.0),
        ] {
            if !in_range(value, lo, hi) {
                out.push(SkinDiagnostic::error(field, format!("must be {lo}–{hi}")));
            }
        }
    }
    if !in_range(d.sweep.intensity, 0.0, 1.0) {
        out.push(SkinDiagnostic::error(
            "dialogue.sweep.intensity",
            "must be 0–1",
        ));
    }
    if !in_range(d.sweep.period_s, 0.1, 3600.0) {
        out.push(SkinDiagnostic::error(
            "dialogue.sweep.period_s",
            "must be 0.1–3600 seconds",
        ));
    }
    for (field, value, hi) in [
        ("effects.pulse_amount", skin.effects.pulse_amount, 2.0),
        ("effects.flicker_amount", skin.effects.flicker_amount, 1.0),
        ("effects.flicker_hz", skin.effects.flicker_hz, 60.0),
    ] {
        if !in_range(value, 0.0, hi) {
            out.push(SkinDiagnostic::error(field, "out of range or non-finite"));
        }
    }
    if !in_range(skin.effects.pulse_period_s, 0.05, 3600.0) {
        out.push(SkinDiagnostic::error(
            "effects.pulse_period_s",
            "must be 0.05–3600 seconds",
        ));
    }
    validate_shapes(skin, out);

    skin.design_system.validate(out);
    for (comp, style) in prepared.provided_components.iter() {
        nanatype_template::skin_kit::validate_component_style(*comp, style, out);
    }
    for (comp, style) in &skin.components {
        if !prepared.provided_components.contains_key(comp) {
            nanatype_template::skin_kit::validate_component_style(*comp, style, out);
        }
    }
    if prepared.templates.len() > crate::MAX_TEMPLATES_PER_PACKAGE {
        out.push(SkinDiagnostic::error(
            "templates",
            format!(
                "at most {} templates per skin",
                crate::MAX_TEMPLATES_PER_PACKAGE
            ),
        ));
    }
    let builtins = crate::template::builtin_templates();
    for (id, tmpl) in &prepared.templates {
        crate::validate_template(id, tmpl, &skin.params, out);
        if let Some(over) = &tmpl.overrides
            && let Some(base) = (over.as_str() != id.as_str())
                .then(|| prepared.templates.get(over.as_str()))
                .flatten()
                .or_else(|| builtins.get(over.as_str()))
            && let Err(errs) =
                nanatype_template::skin_kit::validate_override_params(&base.params, &tmpl.params)
        {
            for err in errs {
                out.push(SkinDiagnostic::error(
                    format!("templates.{id}.overrides"),
                    err,
                ));
            }
        }
    }
}

/// Every referenced file exists, stays inside the package and parses.
pub(crate) fn validate_files(
    prepared: &PreparedSkin,
    files: &dyn SkinFiles,
    out: &mut Vec<SkinDiagnostic>,
) {
    for (field, path, kind) in prepared.referenced_files() {
        if kind == FileKind::Font && is_builtin_font(path) {
            validate_builtin_font(field, path, &BuiltinFonts::shipped(), out);
            continue;
        }
        let path = match crate::clean_resource_path(path) {
            Ok(p) => p,
            Err(e) => {
                out.push(SkinDiagnostic::error(field, e.to_string()));
                continue;
            }
        };
        let bytes = match files.read(&path) {
            Ok(b) => b,
            Err(e) => {
                out.push(SkinDiagnostic::error(field, e.to_string()));
                continue;
            }
        };
        match kind {
            FileKind::Shader => {}
            FileKind::Image | FileKind::NineSlice(_) => match imagesize::blob_size(&bytes) {
                Ok(size) => {
                    if size.width > MAX_IMAGE_SIDE || size.height > MAX_IMAGE_SIDE {
                        out.push(SkinDiagnostic::error(
                            field,
                            format!("`{path}` is larger than {MAX_IMAGE_SIDE}px"),
                        ));
                    }
                    if let FileKind::NineSlice([top, right, bottom, left]) = kind
                        && ((top + bottom) as usize >= size.height
                            || (left + right) as usize >= size.width)
                    {
                        out.push(SkinDiagnostic::error(
                            field,
                            format!(
                                "slice insets do not fit inside the {}×{} image",
                                size.width, size.height
                            ),
                        ));
                    }
                }
                Err(_) => out.push(SkinDiagnostic::error(
                    field,
                    format!("`{path}` is not a PNG, JPEG, WebP or GIF image"),
                )),
            },
            FileKind::Font => {
                if ttf_parser::Face::parse(&bytes, 0).is_err() {
                    out.push(SkinDiagnostic::error(
                        field,
                        format!("`{path}` is not an OpenType/TrueType font"),
                    ));
                }
            }
            FileKind::Sound => {
                let ext = path.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
                if !matches!(ext.as_str(), "wav" | "ogg" | "flac" | "mp3") || bytes.len() < 16 {
                    out.push(SkinDiagnostic::error(
                        field,
                        format!("`{path}` must be a WAV, OGG, FLAC or MP3 file"),
                    ));
                }
            }
        }
    }
}

/// Check a `builtin:` font reference against `fonts`.
pub(crate) fn validate_builtin_font(
    field: &str,
    reference: &str,
    fonts: &BuiltinFonts,
    out: &mut Vec<SkinDiagnostic>,
) {
    if builtin_path(reference).is_none() {
        out.push(SkinDiagnostic::error(
            field,
            FileError::UnsafePath(reference.to_owned()).to_string(),
        ));
    } else if let Some(font) = fonts.resolve(reference) {
        if ttf_parser::Face::parse(font.bytes, 0).is_err() {
            out.push(SkinDiagnostic::error(
                field,
                format!("`{reference}` is not an OpenType/TrueType font"),
            ));
        }
    } else if !fonts.knows(reference) {
        out.push(SkinDiagnostic::warning(
            field,
            format!("no built-in font `{reference}`; the families are used instead"),
        ));
    }
}

/// The picker's tag vocabulary; the picker ignores other tags.
pub const SKIN_TAGS: &[&str] = &[
    "classic",
    "streaming",
    "game",
    "retro",
    "cute",
    "elegant",
    "minimal",
];

pub(crate) fn prepare_gpu(
    prepared: &mut PreparedSkin,
    files: &dyn SkinFiles,
    strict_pipeline_data: bool,
    diagnostics: &mut Vec<SkinDiagnostic>,
) {
    crate::pipeline::bind(prepared, files, strict_pipeline_data, diagnostics);

    let skin = &prepared.skin;
    let param_kinds: BTreeMap<String, ShaderParamKind> = skin
        .params
        .iter()
        .map(|(id, spec)| {
            let kind = match spec.kind {
                crate::ParamType::Color => ShaderParamKind::Color,
                crate::ParamType::Text => ShaderParamKind::Text,
                crate::ParamType::Number | crate::ParamType::Bool | crate::ParamType::Enum => {
                    ShaderParamKind::Scalar
                }
            };
            (id.clone(), kind)
        })
        .collect();
    let dialogue_decor_shaders: Vec<&str> = skin
        .dialogue
        .decor
        .iter()
        .filter_map(|d| d.shader.as_deref())
        .collect();
    let responsive_layouts: Vec<ShaderLayoutUsage<'_>> = skin
        .dialogue
        .responsive
        .as_ref()
        .into_iter()
        .flat_map(|r| &r.rules)
        .map(|rule| ShaderLayoutUsage {
            effects: rule.layout.shader_effects.as_deref(),
            decor_shaders: rule
                .layout
                .decor
                .as_ref()
                .map(|decor| decor.iter().filter_map(|d| d.shader.as_deref()).collect()),
        })
        .collect();
    let shader_input = LoadShadersInput {
        schema: skin.meta.schema,
        shaders: &skin.shaders,
        dialogue_effects: &skin.dialogue.shader_effects,
        dialogue_decor_shaders,
        responsive_layouts,
        param_kinds: &param_kinds,
    };
    let references: Vec<(String, &str)> = prepared
        .material_references()
        .into_iter()
        .map(|(field, name)| (field.to_owned(), name))
        .collect();
    let material_input = LoadMaterialsInput {
        schema: skin.meta.schema,
        materials: &skin.materials,
        references,
    };
    let shader_programs = nanatype_wgsl::load_shaders(&shader_input, files, diagnostics);
    let material_programs = nanatype_wgsl::load_materials(
        &material_input,
        nana_ui_core::MATERIAL_ABI,
        files,
        diagnostics,
    );
    prepared.shader_programs = shader_programs;
    prepared.material_programs = material_programs;
}

fn validate_dialogue_shapes(d: &crate::manifest::Dialogue, out: &mut Vec<SkinDiagnostic>) {
    let b = &d.box_;
    check_shape(
        "dialogue.box",
        &b.shape,
        b.radius,
        b.border_width,
        &b.shape.shadows,
        out,
    );
    if !b.margin.all_in_range(0.0, 1024.0)
        || b.margin.horizontal() >= d.region[0]
        || b.margin.vertical() >= d.region[1]
    {
        out.push(SkinDiagnostic::error(
            "dialogue.box.margin",
            "margins must be 0–1024 and leave room for the box",
        ));
    }

    let p = &d.nameplate;
    check_shape(
        "dialogue.nameplate",
        &p.shape,
        p.radius,
        p.border_width,
        &p.shape.shadows,
        out,
    );
    if !in_range(p.rotate, -360.0, 360.0) {
        out.push(SkinDiagnostic::error(
            "dialogue.nameplate.rotate",
            "must be -360–360",
        ));
    }
    if let Some(t) = &p.typography {
        if !in_range(t.initial_scale, 0.25, 4.0) {
            out.push(SkinDiagnostic::error(
                "dialogue.nameplate.typography.initial_scale",
                "must be 0.25–4",
            ));
        }
        if t.glyph_scales.len() > 16 || t.glyph_scales.iter().any(|s| !in_range(*s, 0.25, 4.0)) {
            out.push(SkinDiagnostic::error(
                "dialogue.nameplate.typography.glyph_scales",
                "at most 16 entries, each 0.25–4",
            ));
        }
        if t.initial_weight.is_some_and(|w| !(100..=900).contains(&w)) {
            out.push(SkinDiagnostic::error(
                "dialogue.nameplate.typography.initial_weight",
                "must be 100–900",
            ));
        }
        if !in_range(t.letter_spacing, -32.0, 64.0) {
            out.push(SkinDiagnostic::error(
                "dialogue.nameplate.typography.letter_spacing",
                "must be -32–64",
            ));
        }
    }

    if let Some(t) = &d.tail
        && (!in_range(t.at, 0.0, 1.0)
            || !in_range(t.width, 4.0, 1024.0)
            || !in_range(t.length, 2.0, 512.0)
            || !in_range(t.lean, -512.0, 512.0))
    {
        out.push(SkinDiagnostic::error(
            "dialogue.tail",
            "at must be 0–1, width 4–1024, length 2–512 and lean -512–512",
        ));
    }

    check_decor("dialogue.decor", &d.decor, out);

    let c = &d.continue_;
    if !(1..=64).contains(&c.frames) {
        out.push(SkinDiagnostic::error(
            "dialogue.continue.frames",
            "must be 1–64",
        ));
    }
    if !in_range(c.fps, 0.5, 60.0) {
        out.push(SkinDiagnostic::error(
            "dialogue.continue.fps",
            "must be 0.5–60",
        ));
    }
    if !in_range(c.period_s, 0.1, 10.0) {
        out.push(SkinDiagnostic::error(
            "dialogue.continue.period_s",
            "must be 0.1–10",
        ));
    }
    if c.image_size
        .is_some_and(|s| !s.iter().all(|v| in_range(*v, 1.0, 1024.0)))
    {
        out.push(SkinDiagnostic::error(
            "dialogue.continue.image_size",
            "must be 1–1024",
        ));
    }
}

fn validate_shapes(skin: &Skin, out: &mut Vec<SkinDiagnostic>) {
    validate_dialogue_shapes(&skin.dialogue, out);

    let h = &skin.history;
    if !h.padding.all_in_range(0.0, 1024.0)
        || !h.margin.all_in_range(0.0, 1024.0)
        || !in_range(h.row_padding, 0.0, 1024.0)
        || !in_range(h.column_inset, 0.0, 1024.0)
    {
        out.push(SkinDiagnostic::error(
            "history.padding",
            "window spacing must be finite and within 0–1024",
        ));
    }
    check_shape(
        "history.bubble",
        &h.bubble.shape,
        h.bubble.radius,
        h.bubble.border_width,
        &h.bubble.shape.shadows,
        out,
    );
    if !h.bubble.padding.all_in_range(0.0, 1024.0) {
        out.push(SkinDiagnostic::error(
            "history.bubble.padding",
            "must be 0–1024",
        ));
    }
    if let Some(np) = &h.name_plate {
        check_shape(
            "history.name_plate",
            &np.shape,
            np.radius,
            np.border_width,
            &np.shape.shadows,
            out,
        );
        if !np.padding.iter().all(|v| in_range(*v, 0.0, 1024.0)) {
            out.push(SkinDiagnostic::error(
                "history.name_plate.padding",
                "must be 0–1024",
            ));
        }
    }
    check_borders("history.avatar.ring_width", [h.avatar.ring_width; 4], out);
    if !in_range(h.name_width, 0.0, 2048.0) {
        out.push(SkinDiagnostic::error(
            "history.name_width",
            "must be 0–2048",
        ));
    }
    if !(100..=1000).contains(&h.name_weight) {
        out.push(SkinDiagnostic::error(
            "history.name_weight",
            "must be 100–1000",
        ));
    }
    if h.time_size.is_some_and(|s| !in_range(s, 4.0, 400.0)) {
        out.push(SkinDiagnostic::error(
            "history.time_size",
            "font size must be 4–400",
        ));
    }
    if let Some(p) = &h.panel {
        check_shape(
            "history.panel",
            &p.shape,
            p.radius,
            p.border_width,
            &p.shape.shadows,
            out,
        );
        if !p.padding.all_in_range(0.0, 1024.0) || !p.margin.all_in_range(0.0, 1024.0) {
            out.push(SkinDiagnostic::error(
                "history.panel.padding",
                "padding and margin must be 0–1024",
            ));
        }
    }
    if let Some(t) = &h.title
        && (!in_range(t.size, 4.0, 400.0)
            || !in_range(t.height, 0.0, 1024.0)
            || !in_range(t.padding, 0.0, 1024.0)
            || !(100..=1000).contains(&t.weight)
            || t.text.chars().count() > 64)
    {
        out.push(SkinDiagnostic::error(
            "history.title",
            "size must be 4–400, height and padding 0–1024, weight 100–1000 and text at most 64 characters",
        ));
    }
    check_decor("history.decor", &h.decor, out);
    if h.entrance_ms > 2000 {
        out.push(SkinDiagnostic::error(
            "history.entrance_ms",
            "must be 0–2000",
        ));
    }
    if h.name_format
        .as_ref()
        .is_some_and(|f| !f.contains("{name}") || f.chars().count() > 32)
    {
        out.push(SkinDiagnostic::error(
            "history.name_format",
            "must contain {name} and be at most 32 characters",
        ));
    }
    if h.separator
        .as_ref()
        .is_some_and(|s| !in_range(s.width, 0.0, 16.0) || !in_range(s.inset, 0.0, 1024.0))
    {
        out.push(SkinDiagnostic::error(
            "history.separator",
            "width must be 0–16 and inset 0–1024",
        ));
    }
    if h.recede
        .is_some_and(|r| !in_range(r.step, 0.0, 1.0) || !in_range(r.floor, 0.0, 1.0))
    {
        out.push(SkinDiagnostic::error(
            "history.recede",
            "step and floor must be 0–1",
        ));
    }
    for (field, e) in h.event.iter().flat_map(crate::HistoryEvents::styles) {
        let f = |k: &str| format!("{field}.{k}");
        check_shape(
            field,
            &e.shape,
            e.radius.unwrap_or(0.0),
            e.border_width.unwrap_or(0.0),
            &e.shape.shadows,
            out,
        );
        if e.padding
            .is_some_and(|p| !p.iter().all(|v| in_range(*v, 0.0, 1024.0)))
        {
            out.push(SkinDiagnostic::error(f("padding"), "must be 0–1024"));
        }
        if e.icon.as_ref().is_some_and(|i| i.chars().count() > 8) {
            out.push(SkinDiagnostic::error(f("icon"), "at most 8 characters"));
        }
        if e.opacity.is_some_and(|v| !in_range(v, 0.0, 1.0)) {
            out.push(SkinDiagnostic::error(f("opacity"), "must be 0–1"));
        }
        if e.text_scale.is_some_and(|v| !in_range(v, 0.3, 3.0)) {
            out.push(SkinDiagnostic::error(f("text_scale"), "must be 0.3–3"));
        }
        if let Some(b) = &e.badge {
            nanatype_template::check_corners(&f("badge.radius"), [b.radius; 4], out);
            check_borders(&f("badge.border_width"), [b.border_width; 4], out);
        }
    }

    let tags = &skin.meta.tags;
    let bad_tag = |t: &String| {
        t.is_empty()
            || t.len() > 24
            || !t
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
    };
    if tags.len() > 8 || tags.iter().any(bad_tag) {
        out.push(SkinDiagnostic::warning(
            "meta.tags",
            "at most 8 tags of 1–24 characters a-z, 0-9 or `-`",
        ));
    }
}
