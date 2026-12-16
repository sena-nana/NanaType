//! Parse, inherit and validate a skin. Validation fails closed: a pack with an
//! error is refused as a whole, the way NanaUI refuses a theme that does not
//! compile. Unknown fields only warn so newer packs still load.

use std::path::PathBuf;
use std::sync::{Arc, LazyLock};

use toml::{Table, Value};

use crate::files::{FileError, SkinFiles};
use crate::fonts::{BuiltinFonts, builtin_path, is_builtin_font};
use crate::manifest::{
    BoxSurfaceAuthored, DecorMotionKind, DecorSpec, FileKind, GradientSpec, HistoryBubbleAuthored,
    HistoryPanelAuthored, Len, SKIN_SCHEMA, ShadowSpec, ShapeSpec, Skin, SurfaceAlignment,
};

pub const MANIFEST: &str = "skin.toml";
pub const MAX_IMAGE_SIDE: usize = 8192;
const MAX_BASE_DEPTH: usize = 8;

/// [`Skin::default`] as a TOML table, the bottom layer every skin merges onto.
static DEFAULT_TABLE: LazyLock<Table> = LazyLock::new(|| match Value::try_from(Skin::default()) {
    Ok(Value::Table(t)) => t,
    other => panic!("the default skin serializes to a table: {other:?}"),
});

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    Warning,
    Error,
}

/// Structured source target for a diagnostic, avoiding message scraping in editors.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiagnosticTarget {
    /// A key path inside a manifest file (`skin.toml`, `package.toml`, `sounds.toml`).
    Manifest { file: String, keys: Vec<String> },
    /// A 1-based line and column inside a source file (e.g. WGSL or TOML).
    Source {
        file: String,
        line: usize,
        column: usize,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkinDiagnostic {
    pub severity: Severity,
    /// Dotted manifest path (`dialogue.box.frame`) or a file path.
    pub field: String,
    pub message: String,
    pub target: Option<DiagnosticTarget>,
}

fn default_target(field: &str) -> Option<DiagnosticTarget> {
    if field.is_empty() {
        return None;
    }
    if let Some(rest) = field.strip_prefix("data.") {
        return Some(DiagnosticTarget::Manifest {
            file: crate::PACKAGE_MANIFEST.into(),
            keys: vec![
                "data".into(),
                rest.rsplit('/').next().unwrap_or(rest).into(),
            ],
        });
    }
    if let Some(rest) = field.strip_prefix("script.") {
        return Some(DiagnosticTarget::Manifest {
            file: crate::PACKAGE_MANIFEST.into(),
            keys: vec!["script".into(), rest.into()],
        });
    }
    if let Some(rest) = field.strip_prefix("meta.") {
        return Some(DiagnosticTarget::Manifest {
            file: crate::PACKAGE_MANIFEST.into(),
            keys: rest.split('.').map(str::to_owned).collect(),
        });
    }
    if field == crate::PACKAGE_MANIFEST || field == MANIFEST || field == crate::SOUNDS_MANIFEST {
        return Some(DiagnosticTarget::Manifest {
            file: field.into(),
            keys: Vec::new(),
        });
    }
    Some(DiagnosticTarget::Manifest {
        file: MANIFEST.into(),
        keys: field
            .split(['.', '['])
            .map(|k| k.trim_end_matches(']').to_owned())
            .filter(|k| !k.is_empty())
            .collect(),
    })
}

impl SkinDiagnostic {
    pub(crate) fn error(field: impl Into<String>, message: impl Into<String>) -> Self {
        let field = field.into();
        let target = default_target(&field);
        Self {
            severity: Severity::Error,
            field,
            message: message.into(),
            target,
        }
    }

    pub(crate) fn warning(field: impl Into<String>, message: impl Into<String>) -> Self {
        let field = field.into();
        let target = default_target(&field);
        Self {
            severity: Severity::Warning,
            field,
            message: message.into(),
            target,
        }
    }

    pub(crate) fn with_target(mut self, target: DiagnosticTarget) -> Self {
        self.target = Some(target);
        self
    }
}

impl std::fmt::Display for SkinDiagnostic {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.field, self.message)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SkinOrigin {
    Builtin,
    /// An installed or developer folder.
    Directory(PathBuf),
    /// Previewed straight from a `.ntpkg` file.
    Archive(PathBuf),
}

/// Files of a skin layered over the files of its bases.
#[derive(Debug)]
pub struct LayeredFiles {
    layers: Vec<Arc<dyn SkinFiles>>,
}

impl LayeredFiles {
    fn try_layers<T>(
        &self,
        path: &str,
        f: impl Fn(&dyn SkinFiles, &str) -> Result<T, FileError>,
    ) -> Result<T, FileError> {
        let mut last = FileError::Missing(path.to_owned());
        for layer in &self.layers {
            match f(&**layer, path) {
                Ok(v) => return Ok(v),
                Err(FileError::Missing(p)) => last = FileError::Missing(p),
                Err(e) => return Err(e),
            }
        }
        Err(last)
    }
}

impl SkinFiles for LayeredFiles {
    fn file_len(&self, path: &str) -> Result<u64, FileError> {
        self.try_layers(path, |l, p| l.file_len(p))
    }

    fn exists(&self, path: &str) -> bool {
        self.layers.iter().any(|l| l.exists(path))
    }

    fn read(&self, path: &str) -> Result<Vec<u8>, FileError> {
        self.try_layers(path, |l, p| l.read(p))
    }

    fn hash_file(&self, path: &str) -> Result<[u8; 32], FileError> {
        self.try_layers(path, |l, p| l.hash_file(p))
    }

    fn root(&self) -> Option<&std::path::Path> {
        self.layers.first().and_then(|l| l.root())
    }

    fn watch_roots(&self) -> Vec<PathBuf> {
        let mut roots: Vec<_> = self.layers.iter().flat_map(|l| l.watch_roots()).collect();
        roots.sort();
        roots.dedup();
        roots
    }

    fn list(&self) -> Vec<String> {
        let mut all: Vec<String> = self.layers.iter().flat_map(|l| l.list()).collect();
        all.sort();
        all.dedup();
        all
    }
}

#[derive(Debug, Clone)]
pub struct LoadedSkin {
    pub skin: Arc<Skin>,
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

pub(crate) fn read_skin_table(files: &dyn SkinFiles) -> Result<Table, SkinDiagnostic> {
    if let Some(table) = files.cached_skin_manifest() {
        return Ok(table.clone());
    }
    let bytes = files
        .read(MANIFEST)
        .map_err(|e| SkinDiagnostic::error(MANIFEST, e.to_string()))?;
    if bytes.len() > 512 * 1024 {
        return Err(SkinDiagnostic::error(
            MANIFEST,
            "skin manifest exceeds 512 KiB",
        ));
    }
    let text = String::from_utf8(bytes)
        .map_err(|_| SkinDiagnostic::error(MANIFEST, "skin.toml is not UTF-8"))?;
    text.parse::<Table>().map_err(|e| {
        let mut diag = SkinDiagnostic::error(MANIFEST, e.to_string().trim().to_owned());
        if let Some(span) = e.span() {
            let before = &text[..span.start.min(text.len())];
            let line = before.matches('\n').count() + 1;
            let column = before
                .rsplit_once('\n')
                .map_or(before, |(_, l)| l)
                .chars()
                .count()
                + 1;
            diag = diag.with_target(DiagnosticTarget::Source {
                file: MANIFEST.into(),
                line,
                column,
            });
        }
        diag
    })
}

pub(crate) fn read_package_meta(files: &dyn SkinFiles) -> Result<crate::Meta, SkinDiagnostic> {
    if let Some(package) = files.cached_package_manifest() {
        return Ok(package.meta.clone());
    }
    let package = crate::PackageManifest::read(files)
        .map_err(|e| SkinDiagnostic::error(crate::PACKAGE_MANIFEST, e.to_string()))?;
    Ok(package.meta)
}

pub fn read_manifest(files: &dyn SkinFiles) -> Result<Table, SkinDiagnostic> {
    let mut table = read_skin_table(files)?;
    let meta = read_package_meta(files)?;
    let meta = Value::try_from(meta)
        .map_err(|e| SkinDiagnostic::error(crate::PACKAGE_MANIFEST, e.to_string()))?;
    table.insert("meta".into(), meta);
    Ok(table)
}

/// `over` wins; tables merge recursively, everything else replaces.
pub fn deep_merge(base: &mut Table, over: &Table) {
    for (key, value) in over {
        match (base.get_mut(key), value) {
            (Some(Value::Table(b)), Value::Table(o)) => deep_merge(b, o),
            _ => {
                base.insert(key.clone(), value.clone());
            }
        }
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
/// Spec keys stay even when empty: naming a spec resets it to the base over
/// whatever an earlier matching layout set.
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
/// short arrays on one line. Only use this on a resolved skin:
/// removing defaults from a partial child would change inheritance (in
/// particular explicit empty arrays).
pub fn standalone_manifest(skin: &Skin) -> Result<Table, toml::ser::Error> {
    standalone_manifest_inner(skin, true)
}

pub(crate) fn standalone_skin_manifest(skin: &Skin) -> Result<Table, toml::ser::Error> {
    standalone_manifest_inner(skin, false)
}

fn standalone_manifest_inner(skin: &Skin, include_meta: bool) -> Result<Table, toml::ser::Error> {
    fn prune(table: &mut Table, defaults: &Table) {
        let has_surface_override = table.contains_key("surface");
        table.retain(|key, value| {
            if has_surface_override && key != "margin" && key != "width_fraction" {
                return true;
            }
            let Some(default) = defaults.get(key) else {
                return true;
            };
            if value == default {
                return false;
            }
            if let (Value::Table(t), Value::Table(d)) = (value, default) {
                prune(t, d);
                return !t.is_empty();
            }
            true
        });
    }
    let mut resolved = skin.clone();
    resolved.meta.base = None;
    let Value::Table(mut table) = Value::try_from(&resolved)? else {
        unreachable!()
    };
    if !resolved.has_explicit_design_system {
        table.remove("design_system");
    }
    strip_redundant_surface_aligned_fields(&resolved, &mut table);
    if !resolved.kit_overlay.overrides.is_empty() {
        let mut comp_tbl = Table::new();
        for (comp, patch) in &resolved.kit_overlay.overrides {
            if let Ok(val) = Value::try_from(patch) {
                comp_tbl.insert(comp.snake_case_name().to_owned(), val);
            }
        }
        table.insert("components".into(), Value::Table(comp_tbl));
    }
    crate::params::restore_placeholders(&mut table, &resolved.param_sites);
    if !include_meta {
        table.remove("meta");
    }
    if let Some(Value::Table(dialogue)) = table.get_mut("dialogue") {
        prune_responsive(dialogue);
    }
    if let Some(kit) = &resolved.skin_kit
        && let Ok(kit_val) = Value::try_from(kit)
    {
        let mut skin_tbl = Table::new();
        skin_tbl.insert("kit".into(), kit_val);
        table.insert("skin".into(), Value::Table(skin_tbl));
    }
    prune(&mut table, &DEFAULT_TABLE);
    Ok(table)
}

fn strip_box_non_authored(
    box_tbl: &mut Table,
    authored: &BoxSurfaceAuthored,
) {
    let pairs = [
        ("color", authored.color),
        ("border_color", authored.border_color),
        ("border_width", authored.border_width),
        ("inner_border_color", authored.inner_border_color),
        ("inner_border_width", authored.inner_border_width),
        ("radius", authored.radius),
        ("glow", authored.glow),
        ("glow_blur", authored.glow_blur),
        ("shadow", authored.shadow),
        ("frame", authored.frame),
        ("material", authored.shape_material),
        ("border_material", authored.shape_border_material),
        ("contour", authored.shape_contour),
        ("gradient", authored.shape_gradient),
        ("radii", authored.shape_radii),
        ("border_widths", authored.shape_border_widths),
        ("border_style", authored.shape_border_style),
        ("shadows", authored.shape_shadows),
    ];
    for (k, was_authored) in pairs {
        if !was_authored {
            box_tbl.remove(k);
        }
    }
}

fn strip_redundant_surface_aligned_fields(skin: &Skin, table: &mut Table) {
    if skin.dialogue.box_.surface.is_some()
        && let Some(Value::Table(dialogue)) = table.get_mut("dialogue")
    {
        if !skin.surface_alignment.dialogue_box.padding {
            dialogue.remove("padding");
        }
        if let Some(Value::Table(box_tbl)) = dialogue.get_mut("box") {
            strip_box_non_authored(box_tbl, &skin.surface_alignment.dialogue_box);
        }
    }
    if let Some(responsive) = &skin.dialogue.responsive
        && let Some(Value::Table(dialogue)) = table.get_mut("dialogue")
        && let Some(Value::Table(resp_tbl)) = dialogue.get_mut("responsive")
    {
        let strip_layout = |key: &str, layout: &crate::DialogueLayout, layout_val: Option<&mut Value>| {
            if let Some(box_) = &layout.box_
                && box_.surface.is_some()
                && let Some(Value::Table(lt)) = layout_val
                && let Some(Value::Table(box_tbl)) = lt.get_mut("box")
                && let Some(authored) = skin.surface_alignment.responsive_boxes.get(key)
            {
                strip_box_non_authored(box_tbl, authored);
            }
        };
        strip_layout("landscape", &responsive.landscape, resp_tbl.get_mut("landscape"));
        strip_layout("portrait", &responsive.portrait, resp_tbl.get_mut("portrait"));
        strip_layout("single_line", &responsive.single_line, resp_tbl.get_mut("single_line"));
        if let Some(Value::Array(rules_arr)) = resp_tbl.get_mut("rules") {
            for (i, (rule, rval)) in responsive.rules.iter().zip(rules_arr.iter_mut()).enumerate() {
                let key = format!("rules.{i}");
                let lt = rval.as_table_mut().and_then(|r| r.get_mut("layout"));
                strip_layout(&key, &rule.layout, lt);
            }
        }
    }
    if let Some(panel) = &skin.history.panel
        && panel.surface.is_some()
        && let Some(Value::Table(history)) = table.get_mut("history")
        && let Some(Value::Table(panel_tbl)) = history.get_mut("panel")
    {
        let a = &skin.surface_alignment.history_panel;
        for (k, was_authored) in [
            ("color", a.color),
            ("border_color", a.border_color),
            ("border_width", a.border_width),
            ("radius", a.radius),
            ("padding", a.padding),
            ("material", a.shape_material),
            ("border_material", a.shape_border_material),
            ("contour", a.shape_contour),
            ("gradient", a.shape_gradient),
            ("radii", a.shape_radii),
            ("border_widths", a.shape_border_widths),
            ("border_style", a.shape_border_style),
            ("shadows", a.shape_shadows),
        ] {
            if !was_authored {
                panel_tbl.remove(k);
            }
        }
    }
    if skin.history.bubble.is_some()
        && let Some(Value::Table(history)) = table.get_mut("history")
    {
        for k in [
            "bubble_color",
            "bubble_border",
            "bubble_border_width",
            "bubble_radius",
            "bubble_padding",
            "bubble_frame",
            "bubble_material",
            "bubble_contour",
            "bubble_gradient",
            "bubble_radii",
            "bubble_shadows",
        ] {
            history.remove(k);
        }
    }
    if skin.has_explicit_design_system
        && let Some(Value::Table(ds_tbl)) = table.get_mut("design_system")
        && let Some(Value::Table(surfs_tbl)) = ds_tbl.get_mut("surfaces")
    {
        let preserve_empty = |surf_spec: &crate::SurfaceSpec, tbl: &mut Table| {
            if surf_spec.inherits.is_some() {
                if surf_spec.decor.is_empty() {
                    tbl.entry("decor").or_insert_with(|| Value::Array(Vec::new()));
                }
                if surf_spec.shader_effects.is_empty() {
                    tbl.entry("shader_effects")
                        .or_insert_with(|| Value::Array(Vec::new()));
                }
            }
        };
        for (role_name, spec) in [
            ("primary", &skin.design_system.surfaces.primary),
            ("card", &skin.design_system.surfaces.card),
            ("pill", &skin.design_system.surfaces.pill),
            ("panel", &skin.design_system.surfaces.panel),
            ("track", &skin.design_system.surfaces.track),
            ("fill", &skin.design_system.surfaces.fill),
        ] {
            if let Some(Value::Table(role_tbl)) = surfs_tbl.get_mut(role_name) {
                preserve_empty(spec, role_tbl);
            }
        }
        if let Some(Value::Table(custom_tbl)) = surfs_tbl.get_mut("custom") {
            for (name, spec) in &skin.design_system.surfaces.custom {
                if let Some(Value::Table(role_tbl)) = custom_tbl.get_mut(name) {
                    preserve_empty(spec, role_tbl);
                }
            }
        }
    }
}

fn base_id(table: &Table) -> Option<String> {
    table
        .get("meta")
        .and_then(Value::as_table)
        .and_then(|m| m.get("base"))
        .and_then(Value::as_str)
        .map(str::to_owned)
}

fn check_allowed_table_keys(
    table: &Table,
    allowed: &[&str],
    prefix: &str,
    out: &mut Vec<SkinDiagnostic>,
) {
    for key in table.keys() {
        if !allowed.contains(&key.as_str()) {
            out.push(SkinDiagnostic::warning(
                format!("{prefix}.{key}"),
                "unknown field is ignored",
            ));
        }
    }
}

fn check_design_system_unknown_keys(ds: &Table, out: &mut Vec<SkinDiagnostic>) {
    const ROOT_KEYS: &[&str] = &["palette", "typography", "surfaces", "spacing", "motion"];
    const PALETTE_KEYS: &[&str] = &[
        "appearance",
        "accent",
        "surface",
        "surface_alt",
        "surface_subtle",
        "border",
        "text",
        "text_muted",
        "text_on_accent",
        "success",
        "warning",
        "danger",
    ];
    const TYPOGRAPHY_KEYS: &[&str] = &["body", "heading", "caption", "meta", "custom"];
    const TEXT_STYLE_KEYS: &[&str] = &[
        "font",
        "color",
        "size",
        "line_height",
        "letter_spacing",
        "align",
        "stroke",
        "shadow",
        "material",
        "opacity",
    ];
    const SURFACES_KEYS: &[&str] = &[
        "primary", "card", "pill", "panel", "track", "fill", "custom",
    ];
    const SURFACE_SPEC_KEYS: &[&str] = &[
        "inherits",
        "color",
        "border_color",
        "border_width",
        "radius",
        "padding",
        "inner_border_color",
        "inner_border_width",
        "glow",
        "glow_blur",
        "shadow",
        "frame",
        "shader_effects",
        "decor",
        "material",
        "border_material",
        "contour",
        "gradient",
        "radii",
        "border_widths",
        "border_style",
        "shadows",
    ];
    const SPACING_KEYS: &[&str] = &[
        "xs",
        "sm",
        "md",
        "lg",
        "xl",
        "radius_sm",
        "radius_md",
        "radius_lg",
    ];
    const MOTION_KEYS: &[&str] = &["entrance", "entrance_ms", "transition_ms"];

    check_allowed_table_keys(ds, ROOT_KEYS, "design_system", out);
    if let Some(Value::Table(p)) = ds.get("palette") {
        check_allowed_table_keys(p, PALETTE_KEYS, "design_system.palette", out);
    }
    if let Some(Value::Table(t)) = ds.get("typography") {
        check_allowed_table_keys(t, TYPOGRAPHY_KEYS, "design_system.typography", out);
        for role in ["body", "heading", "caption", "meta"] {
            if let Some(Value::Table(role_tbl)) = t.get(role) {
                check_allowed_table_keys(
                    role_tbl,
                    TEXT_STYLE_KEYS,
                    &format!("design_system.typography.{role}"),
                    out,
                );
            }
        }
        if let Some(Value::Table(custom)) = t.get("custom") {
            for (name, val) in custom {
                if let Some(role_tbl) = val.as_table() {
                    check_allowed_table_keys(
                        role_tbl,
                        TEXT_STYLE_KEYS,
                        &format!("design_system.typography.custom.{name}"),
                        out,
                    );
                }
            }
        }
    }
    if let Some(Value::Table(s)) = ds.get("surfaces") {
        check_allowed_table_keys(s, SURFACES_KEYS, "design_system.surfaces", out);
        for role in ["primary", "card", "pill", "panel", "track", "fill"] {
            if let Some(Value::Table(role_tbl)) = s.get(role) {
                check_allowed_table_keys(
                    role_tbl,
                    SURFACE_SPEC_KEYS,
                    &format!("design_system.surfaces.{role}"),
                    out,
                );
            }
        }
        if let Some(Value::Table(custom)) = s.get("custom") {
            for (name, val) in custom {
                if let Some(role_tbl) = val.as_table() {
                    check_allowed_table_keys(
                        role_tbl,
                        SURFACE_SPEC_KEYS,
                        &format!("design_system.surfaces.custom.{name}"),
                        out,
                    );
                }
            }
        }
    }
    if let Some(Value::Table(sp)) = ds.get("spacing") {
        check_allowed_table_keys(sp, SPACING_KEYS, "design_system.spacing", out);
    }
    if let Some(Value::Table(m)) = ds.get("motion") {
        check_allowed_table_keys(m, MOTION_KEYS, "design_system.motion", out);
    }
}

/// Report keys present in `raw` but absent from the canonical `known` form.
fn unknown_keys(raw: &Table, known: &Table, prefix: &str, out: &mut Vec<SkinDiagnostic>) {
    for (key, value) in raw {
        let field = if prefix.is_empty() {
            key.clone()
        } else {
            format!("{prefix}.{key}")
        };
        if prefix.is_empty() && matches!(key.as_str(), "design_system" | "skin" | "components") {
            // Schema 5 `design_system`, `skin`, and `components` are parsed and
            // validated directly into typed IR structs; skipping table-diff avoids
            // false-positive warnings on optional fields.
            continue;
        }
        match known.get(key) {
            None => out.push(SkinDiagnostic::warning(field, "unknown field is ignored")),
            Some(k) => unknown_in_value(value, k, &field, out),
        }
    }
}

fn unknown_in_value(raw: &Value, known: &Value, field: &str, out: &mut Vec<SkinDiagnostic>) {
    match (raw, known) {
        (Value::Table(r), Value::Table(k)) => unknown_keys(r, k, field, out),
        // Arrays of tables (`[[dialogue.decor]]`) pair up item by item.
        (Value::Array(r), Value::Array(k)) => {
            for (i, (r, k)) in r.iter().zip(k).enumerate() {
                unknown_in_value(r, k, &format!("{field}.{i}"), out);
            }
        }
        _ => {}
    }
}

/// Load and validate. `app_version` is this build's version (`CARGO_PKG_VERSION`).
pub fn load(
    files: Arc<dyn SkinFiles>,
    origin: SkinOrigin,
    resolver: &dyn BaseResolver,
    app_version: &str,
) -> Result<LoadedSkin, Vec<SkinDiagnostic>> {
    load_impl(files, origin, resolver, app_version, true)
}

/// Defer GPU program compilation/texture decoding until selection.
pub(crate) fn load_preview(
    files: Arc<dyn SkinFiles>,
    origin: SkinOrigin,
    resolver: &dyn BaseResolver,
    app_version: &str,
) -> Result<LoadedSkin, Vec<SkinDiagnostic>> {
    load_impl(files, origin, resolver, app_version, false)
}

fn load_impl(
    files: Arc<dyn SkinFiles>,
    origin: SkinOrigin,
    resolver: &dyn BaseResolver,
    app_version: &str,
    prepare_shaders: bool,
) -> Result<LoadedSkin, Vec<SkinDiagnostic>> {
    let raw = read_skin_table(&*files).map_err(|d| vec![d])?;
    let own_meta = read_package_meta(&*files).map_err(|d| vec![d])?;
    let mut diagnostics = Vec::new();

    // Inheritance: collect the base chain, then merge from the root down.
    let mut chain = vec![raw.clone()];
    let mut layers = vec![files.clone()];
    let mut next = own_meta.base.clone().or_else(|| base_id(&raw));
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
    // Start from the full default skin so a partial nested table (say
    // `[history.text]` with only a colour) keeps that field's own defaults
    // rather than the generic ones of its type.
    let mut merged = DEFAULT_TABLE.clone();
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
    let surface_alignment = record_surface_alignment(&chain);
    let sites = crate::params::compile(&mut merged, &DEFAULT_TABLE, &mut diagnostics);
    if diagnostics.iter().any(|d| d.severity == Severity::Error) {
        return Err(diagnostics);
    }
    if merged.contains_key("templates") {
        return Err(vec![SkinDiagnostic::error(
            "templates",
            "`[templates]` in `skin.toml` is removed in Schema 5; define scenes in `templates/*.vue` instead",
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
    let explicit_design_system = match merged.get("design_system") {
        Some(Value::Table(_)) => merged.remove("design_system").and_then(|v| match v {
            Value::Table(t) => Some(t),
            _ => None,
        }),
        _ => None,
    };
    let parsed_skin_kit = crate::skin_kit::extract_skin_kit_table(&mut merged, &mut diagnostics);
    let explicit_components =
        crate::skin_kit::extract_components_table(&mut merged, &mut diagnostics);
    let mut skin: Skin = match Value::Table(merged).try_into() {
        Ok(skin) => skin,
        Err(e) => {
            let msg = e.to_string().trim().to_owned();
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
    let mut base_ds = crate::lower::lower_design_system(&skin);
    let mut has_explicit_ds = false;
    if let Some(ds_table) = explicit_design_system {
        check_design_system_unknown_keys(&ds_table, &mut diagnostics);
        match Value::Table(ds_table).try_into::<crate::DesignSystemPatch>() {
            Ok(patch) => {
                patch.apply_to(&mut base_ds, &mut diagnostics);
                has_explicit_ds = true;
            }
            Err(e) => diagnostics.push(SkinDiagnostic::error("design_system", e.to_string())),
        }
    }
    let effective_ds = Arc::new(base_ds);
    skin.design_system = Arc::clone(&effective_ds);
    skin.has_explicit_design_system = has_explicit_ds;
    skin.surface_alignment = surface_alignment;
    crate::lower::apply_surface_alignment(&mut skin, Some(&mut diagnostics));
    crate::skin_kit::resolve_skin_kit_for_load(
        &mut skin,
        parsed_skin_kit,
        explicit_components,
        &chain,
        &effective_ds,
        resolver,
        &mut diagnostics,
    );
    if let Ok(Value::Table(known)) = Value::try_from(&skin) {
        let mut raw = raw.clone();
        if let Some(Value::Table(dialogue)) = raw.get_mut("dialogue") {
            for layout in responsive_layouts(dialogue) {
                layout.remove("unset");
            }
        }
        unknown_keys(&raw, &known, "", &mut diagnostics);
    }

    let files: Arc<dyn SkinFiles> = if layers.len() == 1 {
        files
    } else {
        Arc::new(LayeredFiles { layers })
    };
    crate::template::load_vue_templates_into(&*files, &mut skin.templates, &mut diagnostics);
    validate_values(&skin, app_version, &mut diagnostics);
    validate_files(&skin, &*files, &mut diagnostics);
    crate::params::finish(&mut skin, sites, app_version, &mut diagnostics);
    diagnostics.extend(crate::pipeline::validate(&skin, crate::PROCESSORS));
    if prepare_shaders {
        prepare_gpu(&mut skin, &*files, true, &mut diagnostics);
    }
    crate::lower::finalize_skin(&mut skin);
    if diagnostics.iter().any(|d| d.severity == Severity::Error) {
        diagnostics.sort_by_key(|d| std::cmp::Reverse(d.severity));
        return Err(diagnostics);
    }
    Ok(LoadedSkin {
        skin: Arc::new(skin),
        files,
        origin,
        warnings: diagnostics,
    })
}

/// Every check that needs no file: cheap enough to rerun per param change.
pub(crate) fn validate_values(skin: &Skin, app_version: &str, out: &mut Vec<SkinDiagnostic>) {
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
            if layout
                .padding
                .is_some_and(|p| p.iter().any(|v| !in_range(*v, 0.0, 4096.0)))
            {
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
    for (comp, style) in skin.provided_components.iter() {
        crate::skin_kit::validate_component_style(*comp, style, out);
    }
    for (comp, style) in &skin.components {
        if !skin.provided_components.contains_key(comp) {
            crate::skin_kit::validate_component_style(*comp, style, out);
        }
    }
    if skin.templates.len() > crate::MAX_TEMPLATES_PER_PACKAGE {
        out.push(SkinDiagnostic::error(
            "templates",
            format!(
                "at most {} templates per skin",
                crate::MAX_TEMPLATES_PER_PACKAGE
            ),
        ));
    }
    let builtins = crate::template::builtin_templates();
    for (id, tmpl) in &skin.templates {
        crate::validate_template(id, tmpl, &skin.params, out);
        if let Some(over) = &tmpl.overrides
            && let Some(base) = (over.as_str() != id.as_str())
                .then(|| skin.templates.get(over.as_str()))
                .flatten()
                .or_else(|| builtins.get(over.as_str()))
            && let Err(errs) = crate::skin_kit::validate_override_params(&base.params, &tmpl.params)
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

fn box_authored_from_table(box_tbl: &Table, padding_authored: bool) -> BoxSurfaceAuthored {
    let has = |k: &str| box_tbl.contains_key(k);
    BoxSurfaceAuthored {
        color: has("color"),
        border_color: has("border_color"),
        border_width: has("border_width"),
        inner_border_color: has("inner_border_color"),
        inner_border_width: has("inner_border_width"),
        radius: has("radius"),
        glow: has("glow"),
        glow_blur: has("glow_blur"),
        shadow: has("shadow"),
        frame: has("frame"),
        shape_material: has("material"),
        shape_border_material: has("border_material"),
        shape_contour: has("contour"),
        shape_gradient: has("gradient"),
        shape_radii: has("radii"),
        shape_border_widths: has("border_widths"),
        shape_border_style: has("border_style"),
        shape_shadows: has("shadows"),
        padding: padding_authored,
    }
}

fn record_surface_alignment(chain: &[Table]) -> SurfaceAlignment {
    let mut authored = Table::new();
    for layer in chain.iter().rev() {
        deep_merge(&mut authored, layer);
    }
    let mut dummy = Vec::new();
    expand_responsive(&mut authored, &mut dummy);

    let mut out = SurfaceAlignment::default();
    if let Some(Value::Table(dialogue)) = authored.get("dialogue") {
        let padding_authored = dialogue.contains_key("padding");
        if let Some(Value::Table(box_tbl)) = dialogue.get("box") {
            out.dialogue_box = box_authored_from_table(box_tbl, padding_authored);
        } else {
            out.dialogue_box.padding = padding_authored;
        }
        if let Some(Value::Table(resp)) = dialogue.get("responsive") {
            for bp in ["landscape", "portrait", "single_line"] {
                if let Some(Value::Table(layout)) = resp.get(bp)
                    && let Some(Value::Table(box_tbl)) = layout.get("box")
                {
                    out.responsive_boxes.insert(
                        bp.to_owned(),
                        box_authored_from_table(box_tbl, layout.contains_key("padding")),
                    );
                }
            }
            if let Some(Value::Array(rules)) = resp.get("rules") {
                for (i, rule) in rules.iter().enumerate() {
                    if let Some(layout) = rule.get("layout").and_then(Value::as_table)
                        && let Some(Value::Table(box_tbl)) = layout.get("box")
                    {
                        out.responsive_boxes.insert(
                            format!("rules.{i}"),
                            box_authored_from_table(box_tbl, layout.contains_key("padding")),
                        );
                    }
                }
            }
        }
    }

    if let Some(Value::Table(history)) = authored.get("history") {
        if let Some(Value::Table(panel)) = history.get("panel") {
            let has = |k: &str| panel.contains_key(k);
            out.history_panel = HistoryPanelAuthored {
                color: has("color"),
                border_color: has("border_color"),
                border_width: has("border_width"),
                radius: has("radius"),
                padding: has("padding"),
                shape_material: has("material"),
                shape_border_material: has("border_material"),
                shape_contour: has("contour"),
                shape_gradient: has("gradient"),
                shape_radii: has("radii"),
                shape_border_widths: has("border_widths"),
                shape_border_style: has("border_style"),
                shape_shadows: has("shadows"),
            };
        }
        let bubble_tbl = history.get("bubble").and_then(Value::as_table);
        let has_b = |short: &str, legacy: &str| {
            bubble_tbl.is_some_and(|t| t.contains_key(short)) || history.contains_key(legacy)
        };
        out.history_bubble = HistoryBubbleAuthored {
            color: has_b("color", "bubble_color"),
            border: has_b("border", "bubble_border"),
            border_width: has_b("border_width", "bubble_border_width"),
            radius: has_b("radius", "bubble_radius"),
            padding: has_b("padding", "bubble_padding"),
            frame: has_b("frame", "bubble_frame"),
            material: has_b("material", "bubble_material"),
            contour: has_b("contour", "bubble_contour"),
            gradient: has_b("gradient", "bubble_gradient"),
            radii: has_b("radii", "bubble_radii"),
            shadows: has_b("shadows", "bubble_shadows"),
        };
    }
    out
}

/// Every referenced file exists, stays inside the package and parses.
fn validate_files(skin: &Skin, files: &dyn SkinFiles, out: &mut Vec<SkinDiagnostic>) {
    for (field, path, kind) in skin.referenced_files() {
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
            FileKind::Shader => {} // Parsed and checked by load_shaders.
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

/// Check a `builtin:` font reference against `fonts`. A font in
/// `crates/theme/fonts/` that this build leaves out is fine (the role falls
/// back to its families); a name that is not there at all is a warning, as
/// it is most likely a typo.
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

/// Most shadow layers one shape can paint.
pub const MAX_SHADOWS: usize = 4;
/// Most stops one gradient can have.
pub const MAX_STOPS: usize = 8;
pub const MAX_DECOR: usize = 16;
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
    skin: &mut Skin,
    files: &dyn SkinFiles,
    strict_pipeline_data: bool,
    diagnostics: &mut Vec<SkinDiagnostic>,
) {
    crate::pipeline::bind(skin, files, strict_pipeline_data, diagnostics);
    crate::wgsl::load_shaders(skin, files, diagnostics);
    crate::wgsl::load_materials(skin, files, diagnostics);
}

fn in_range(v: f32, lo: f32, hi: f32) -> bool {
    v.is_finite() && (lo..=hi).contains(&v)
}

fn check_gradient(field: &str, g: Option<&GradientSpec>, out: &mut Vec<SkinDiagnostic>) {
    let Some(g) = g else { return };
    if !(2..=MAX_STOPS).contains(&g.stops.len()) {
        out.push(SkinDiagnostic::error(
            field,
            format!("a gradient needs 2–{MAX_STOPS} stops"),
        ));
    }
    if g.stops.iter().any(|(p, _)| !in_range(*p, 0.0, 1.0))
        || g.stops.windows(2).any(|w| w[1].0 < w[0].0)
    {
        out.push(SkinDiagnostic::error(
            field,
            "stop positions must be 0–1 and must not decrease",
        ));
    }
    if !g.angle.is_finite() || !g.center.iter().all(|c| in_range(*c, -200.0, 300.0)) {
        out.push(SkinDiagnostic::error(
            field,
            "angle must be finite and center -200–300%",
        ));
    }
}

fn check_corners(field: &str, radii: [f32; 4], out: &mut Vec<SkinDiagnostic>) {
    if !radii.iter().all(|v| in_range(*v, 0.0, 2000.0)) {
        out.push(SkinDiagnostic::error(field, "radius must be 0–2000"));
    }
}

pub(crate) fn check_borders(field: &str, widths: [f32; 4], out: &mut Vec<SkinDiagnostic>) {
    if !widths.iter().all(|v| in_range(*v, 0.0, 64.0)) {
        out.push(SkinDiagnostic::error(field, "border width must be 0–64"));
    }
}

fn check_shadows(field: &str, layers: &[ShadowSpec], out: &mut Vec<SkinDiagnostic>) {
    if layers.len() > MAX_SHADOWS {
        out.push(SkinDiagnostic::error(
            field,
            format!(
                "at most {MAX_SHADOWS} shadow layers (inner border, glow and shadow count too)"
            ),
        ));
    }
    if layers.iter().any(|s| {
        !in_range(s.blur, 0.0, 200.0)
            || !in_range(s.spread, -500.0, 500.0)
            || !in_range(s.dx, -500.0, 500.0)
            || !in_range(s.dy, -500.0, 500.0)
    }) {
        out.push(SkinDiagnostic::error(
            field,
            "blur must be 0–200, spread and offsets -500–500",
        ));
    }
}

/// A part's gradient, corners, borders and shadow layers, reported under
/// `prefix.gradient`, `prefix.radius`, `prefix.border_width` and `prefix.shadows`.
pub(crate) fn check_shape(
    prefix: &str,
    shape: &ShapeSpec,
    radius: f32,
    border_width: f32,
    layers: &[ShadowSpec],
    out: &mut Vec<SkinDiagnostic>,
) {
    check_gradient(&format!("{prefix}.gradient"), shape.gradient.as_ref(), out);
    check_corners(&format!("{prefix}.radius"), shape.radii(radius), out);
    check_borders(
        &format!("{prefix}.border_width"),
        shape.border_widths(border_width),
        out,
    );
    check_shadows(&format!("{prefix}.shadows"), layers, out);
}

/// Placement, shape, polygon and glyph ranges of a decoration list.
pub(crate) fn check_decor(field: &str, decor: &[DecorSpec], out: &mut Vec<SkinDiagnostic>) {
    if decor.len() > MAX_DECOR {
        out.push(SkinDiagnostic::error(
            field,
            format!("at most {MAX_DECOR} decorations"),
        ));
    }
    for (i, dec) in decor.iter().enumerate() {
        let prefix = format!("{field}.{i}");
        let f = |k: &str| format!("{prefix}.{k}");
        if dec.aspect_ratio.is_some_and(|v| !in_range(v, 0.01, 100.0))
            || dec
                .max_fraction
                .is_some_and(|v| v.iter().any(|v| !in_range(*v, 0.001, 4.0)))
            || dec
                .min_window
                .is_some_and(|v| v.iter().any(|v| !in_range(*v, 0.0, 8192.0)))
        {
            out.push(SkinDiagnostic::error(
                &prefix,
                "invalid responsive ornament constraint",
            ));
        }
        if let Some(m) = dec.motion {
            if !in_range(m.period_s, 0.5, 120.0) {
                out.push(SkinDiagnostic::error(
                    f("motion.period_s"),
                    "must be 0.5–120 seconds",
                ));
            }
            let max = match m.kind {
                DecorMotionKind::Float => 32.0,
                DecorMotionKind::Breathe => 1.0,
            };
            if !in_range(m.amplitude, 0.0, max) {
                out.push(SkinDiagnostic::error(
                    f("motion.amplitude"),
                    format!("must be 0–{max}"),
                ));
            }
            if !in_range(m.phase, 0.0, 1.0) {
                out.push(SkinDiagnostic::error(
                    f("motion.phase"),
                    "must be 0–1 cycles",
                ));
            }
        }
        let size_ok = dec.size.iter().all(|s| match *s {
            Len::Px(v) => in_range(v, 0.0, 4096.0),
            Len::Percent(v) => in_range(v, 0.0, 400.0),
        });
        if !size_ok {
            out.push(SkinDiagnostic::error(
                f("size"),
                "px sizes must be 0–4096 and percentages 0–400",
            ));
        }
        if dec
            .inset
            .is_some_and(|i| !i.iter().all(|v| in_range(*v, -4096.0, 4096.0)))
            || !dec.offset.iter().all(|v| in_range(*v, -4096.0, 4096.0))
        {
            out.push(SkinDiagnostic::error(
                f("offset"),
                "offsets and insets must be within ±4096",
            ));
        }
        check_shape(
            &prefix,
            &dec.shape,
            dec.radius,
            dec.border_width,
            &dec.shape.shadows,
            out,
        );
        if !(dec.polygon.is_empty() || (3..=8).contains(&dec.polygon.len()))
            || !dec
                .polygon
                .iter()
                .flatten()
                .all(|v| in_range(*v, -100.0, 200.0))
        {
            out.push(SkinDiagnostic::error(
                f("polygon"),
                "a polygon needs 3–8 points within -100–200%",
            ));
        }
        if !in_range(dec.rotate, -360.0, 360.0) {
            out.push(SkinDiagnostic::error(f("rotate"), "must be -360–360"));
        }
        if !in_range(dec.opacity, 0.0, 1.0) {
            out.push(SkinDiagnostic::error(f("opacity"), "must be 0–1"));
        }
        if dec.text.chars().count() > 8 {
            out.push(SkinDiagnostic::error(f("text"), "at most 8 characters"));
        }
        if !in_range(dec.text_size, 4.0, 400.0) {
            out.push(SkinDiagnostic::error(
                f("text_size"),
                "font size must be 4–400",
            ));
        }
    }
}

/// Ranges of the drawn-shape fields: gradients, corners, borders, shadows,
/// the tail, decorations, the continue indicator and the history panel.
fn validate_dialogue_shapes(d: &crate::manifest::Dialogue, out: &mut Vec<SkinDiagnostic>) {
    let b = &d.box_;
    check_shape(
        "dialogue.box",
        &b.shape,
        b.radius,
        b.border_width,
        &b.shadow_layers(),
        out,
    );
    check_borders(
        "dialogue.box.inner_border_width",
        [b.inner_border_width; 4],
        out,
    );
    let [top, right, bottom, left] = b.margin;
    if !b.margin.iter().all(|m| in_range(*m, 0.0, 1024.0))
        || left + right >= d.region[0]
        || top + bottom >= d.region[1]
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
    if !h
        .padding
        .iter()
        .chain(&h.margin)
        .all(|v| in_range(*v, 0.0, 1024.0))
        || !in_range(h.row_padding, 0.0, 1024.0)
        || !in_range(h.column_inset, 0.0, 1024.0)
    {
        out.push(SkinDiagnostic::error(
            "history.padding",
            "window spacing must be finite and within 0–1024",
        ));
    }
    check_gradient("history.bubble_gradient", h.bubble_gradient.as_ref(), out);
    check_corners(
        "history.bubble_radius",
        h.bubble_radii.unwrap_or([h.bubble_radius; 4]),
        out,
    );
    check_borders(
        "history.bubble_border_width",
        [h.bubble_border_width; 4],
        out,
    );
    check_shadows("history.bubble_shadows", &h.bubble_shadows, out);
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
        if !p
            .padding
            .iter()
            .chain(&p.margin)
            .all(|v| in_range(*v, 0.0, 1024.0))
        {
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
            check_corners(&f("badge.radius"), [b.radius; 4], out);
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
