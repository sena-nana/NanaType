//! Package editor model: project templates, the file inventory, checked
//! imports, formatting, source locations, metadata, data and pipeline edits,
//! derived copies and drafts. Everything is a pure function over [`PackageProject`]; the host owns
//! windows, threads, signing keys and where drafts live. Nothing here runs Lua.

use crate::{
    FileError, INTEGRITY_FILE, PACKAGE_MANIFEST, PackageCapability, PackageManifest,
    PackageProject, SkinRegistry, load::MANIFEST, verify_integrity,
};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::Path};

mod authoring;
mod diagnostics;
mod drafts;
mod format;
mod inventory;
mod presets;
mod resources;
#[cfg(test)]
mod tests;

pub use crate::load::authored_layout;
pub use authoring::*;
pub use diagnostics::*;
pub use drafts::*;
pub use format::*;
pub use inventory::*;
pub use nanatype_model::ParamValue;
pub use presets::*;
pub use resources::*;

pub(super) fn error(message: impl ToString) -> FileError {
    FileError::Io(message.to_string())
}

/// Largest text file the source editor opens for editing; larger text stays
/// visible as file information only.
pub const MAX_EDIT_BYTES: usize = 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProjectKind {
    Skin,
    Resources,
    Lua,
    Sounds,
    Mixed,
}
impl ProjectKind {
    pub const ALL: [Self; 5] = [
        Self::Skin,
        Self::Resources,
        Self::Lua,
        Self::Sounds,
        Self::Mixed,
    ];
    pub fn key(self) -> &'static str {
        match self {
            Self::Skin => "skin",
            Self::Resources => "resources",
            Self::Lua => "lua",
            Self::Sounds => "sounds",
            Self::Mixed => "mixed",
        }
    }
    pub fn capabilities(self) -> Vec<PackageCapability> {
        match self {
            Self::Skin => vec![PackageCapability::Skin],
            Self::Resources => vec![PackageCapability::Resources],
            Self::Lua => vec![PackageCapability::Lua],
            Self::Sounds => vec![PackageCapability::Sounds],
            Self::Mixed => vec![
                PackageCapability::Skin,
                PackageCapability::Resources,
                PackageCapability::Lua,
            ],
        }
    }
    pub fn of(manifest: &PackageManifest) -> Self {
        match manifest.capabilities.as_slice() {
            [PackageCapability::Skin] => Self::Skin,
            [PackageCapability::Resources] => Self::Resources,
            [PackageCapability::Lua] => Self::Lua,
            [PackageCapability::Sounds] => Self::Sounds,
            _ => Self::Mixed,
        }
    }
}

const SKIN_TEMPLATE: &str =
    "# Dialogue, history and input styling. See docs/skins.md.\n[chrome]\naccent = \"#7c6cf0\"\n";
const SOUNDS_TEMPLATE: &str = "# Typing, line and effect sounds that replace a skin's. See docs/skins.md.\n# Add audio files to the package and name them here, for example:\n# [sounds.typing]\n# files = [\"sounds/key-1.wav\", \"sounds/key-2.wav\"]\n[sounds]\n";
const NOTES_TEMPLATE: &str = "first line\nsecond line\n";
pub(super) const LUA_TEMPLATE: &str = r#"-- Runs only in an isolated plugin worker, after explicit consent.
local last = 'waiting for a line'
return {
    on_event = function(event)
        if event.type == 'line_start' then last = event.text end
    end,
    view = function()
        return {views = {{slot = 'panel', root = {kind = 'text', id = 'last', text = last}}}}
    end,
}
"#;
const MIXED_LUA_TEMPLATE: &str = r#"-- Runs only in an isolated plugin worker, after explicit consent.
local notes, pending = 'loading', nil
return {
    on_event = function(event)
        if event.type == 'init' then
            pending = nana.data.request('notes', {kind = 'lines', start = 0, count = 1})
        elseif event.type == 'data' then
            for _, r in ipairs(event.results) do
                if r.token == pending then notes = r.error or r.value[1] end
            end
        end
    end,
    view = function()
        return {views = {{slot = 'panel', root = {kind = 'text', id = 'notes', text = notes}}}}
    end,
}
"#;

/// A minimal valid project of `kind`. Templates contain no executable code
/// beyond the Lua entry, which still needs consent before it ever runs.
pub fn template(kind: ProjectKind, id: &str) -> Result<PackageProject, FileError> {
    if !crate::package::valid_id(id) {
        return Err(error("invalid package ID"));
    }
    let capabilities = kind
        .capabilities()
        .iter()
        .map(|c| format!("\"{}\"", c.as_str()))
        .collect::<Vec<_>>()
        .join(", ");
    let mut manifest = format!(
        "format = 1\nschema = 3\nid = \"{id}\"\nversion = \"1.0.0\"\nmin_app = \"0.1.0\"\ncapabilities = [{capabilities}]\nauthor = \"\"\nlicense = \"\"\n\n[name]\nzh-CN = \"{id}\"\nen-US = \"{id}\"\n"
    );
    let mut project = PackageProject::default();
    let data = matches!(kind, ProjectKind::Resources | ProjectKind::Mixed);
    if matches!(kind, ProjectKind::Lua | ProjectKind::Mixed) {
        manifest.push_str("\n[lua]\nentry = \"main.lua\"\n");
        if data {
            manifest.push_str("reads = [\"notes\"]\n");
        }
        let source = if data {
            MIXED_LUA_TEMPLATE
        } else {
            LUA_TEMPLATE
        };
        project.files.insert("main.lua".into(), source.into());
    }
    if data {
        manifest.push_str("\n[data.notes]\npath = \"data/notes.txt\"\nformat = \"text\"\nformat_version = 1\nsource = \"original work\"\nlicense = \"CC0-1.0\"\n");
        project
            .files
            .insert("data/notes.txt".into(), NOTES_TEMPLATE.into());
    }
    if matches!(kind, ProjectKind::Skin | ProjectKind::Mixed) {
        project.files.insert(MANIFEST.into(), SKIN_TEMPLATE.into());
    }
    if kind == ProjectKind::Sounds {
        project
            .files
            .insert(crate::SOUNDS_MANIFEST.into(), SOUNDS_TEMPLATE.into());
    }
    project
        .files
        .insert(PACKAGE_MANIFEST.into(), manifest.into());
    project.manifest()?;
    Ok(project)
}

/// Extensions a user may import, each checked against the file's content.
pub const IMPORT_EXTENSIONS: &[&str] = &[
    "png", "jpg", "jpeg", "webp", "gif", "ogg", "wav", "mp3", "flac", "ttf", "otf", "ttc", "wgsl",
    "lua", "toml", "json", "txt", "md", "csv", "nthz",
];

/// Copy a user-chosen file into `folder` after checking its name, size and
/// that its content really is what its extension says.
pub fn import_asset(
    project: &mut PackageProject,
    folder: &str,
    name: &str,
    bytes: Vec<u8>,
) -> Result<String, FileError> {
    let name = Path::new(name)
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| error("invalid file name"))?;
    let path = if folder.trim_matches('/').is_empty() {
        crate::clean_path(name)?
    } else {
        crate::clean_path(&format!("{}/{name}", folder.trim_matches('/')))?
    };
    if path.starts_with("dependencies/")
        || [PACKAGE_MANIFEST, INTEGRITY_FILE, MANIFEST].contains(&path.as_str())
    {
        return Err(error("reserved package path"));
    }
    if project.files.contains_key(&path) {
        return Err(error(format!("{path} already exists")));
    }
    if bytes.len() as u64 > crate::MAX_FILE_BYTES {
        return Err(FileError::TooLarge {
            path,
            bytes: bytes.len() as u64,
        });
    }
    inventory::validate_import_content(&path, &bytes)?;
    project.set(&path, bytes)?;
    Ok(path)
}

/// Remove an editable file. The manifest and bundled dependencies stay.
pub fn remove_file(project: &mut PackageProject, path: &str) -> Result<(), FileError> {
    if path == PACKAGE_MANIFEST || !project.can_edit(path) || verify_integrity(project)?.is_some() {
        return Err(error(
            "file is protected; create an unsigned copy to edit it",
        ));
    }
    project
        .files
        .remove(path)
        .map(|_| ())
        .ok_or_else(|| FileError::Missing(path.into()))
}

/// The `package.toml` fields the metadata form edits.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Metadata {
    pub name: crate::Localized,
    pub description: crate::Localized,
    pub min_app: String,
    pub base: String,
    pub preview: String,
    pub tags: Vec<String>,
    pub version: String,
    pub author: String,
    pub created_at: String,
    pub licensed_to: String,
    pub license: String,
    pub capabilities: Vec<PackageCapability>,
    pub dependencies: BTreeMap<String, String>,
}

/// Parse every dependency row; malformed or duplicate rows must never disappear.
pub fn parse_dependencies(text: &str) -> Result<BTreeMap<String, String>, String> {
    let mut result = BTreeMap::new();
    for (index, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let fail = |detail: &str| format!("{}: {detail} ({line})", index + 1);
        let (id, version) = line
            .split_once('@')
            .ok_or_else(|| fail("expected package.id@exact.version"))?;
        let (id, version) = (id.trim(), version.trim());
        if !crate::package::valid_id(id) || version.is_empty() || version.contains('@') {
            return Err(fail("invalid package ID or exact version"));
        }
        // Reuse the manifest's version and dependency validation.
        let probe = format!(
            "format=1\nschema=3\nid='editor.dependencies'\nversion='1.0.0'\ncapabilities=['skin']\n[dependencies]\n{id:?}={version:?}\n"
        );
        PackageManifest::parse(&probe).map_err(|e| fail(&e.to_string()))?;
        if result.insert(id.to_owned(), version.to_owned()).is_some() {
            return Err(fail("duplicate package ID"));
        }
    }
    Ok(result)
}

impl Metadata {
    pub fn of(manifest: &PackageManifest) -> Self {
        Self {
            name: manifest.meta.name.clone(),
            description: manifest.meta.description.clone(),
            min_app: manifest.meta.min_app.clone(),
            base: manifest.meta.base.clone().unwrap_or_default(),
            preview: manifest.meta.preview.clone().unwrap_or_default(),
            tags: manifest.meta.tags.clone(),
            version: manifest.meta.version.clone(),
            author: manifest.meta.author.clone(),
            created_at: manifest.created_at.clone(),
            licensed_to: manifest.licensed_to.clone(),
            license: manifest.meta.license.clone(),
            capabilities: manifest.capabilities.clone(),
            dependencies: manifest.dependencies.clone(),
        }
    }
}

pub(super) fn manifest_doc(project: &PackageProject) -> Result<toml_edit::DocumentMut, FileError> {
    project.text(PACKAGE_MANIFEST)?.parse().map_err(error)
}

/// Write an edited `package.toml` only if it parses strictly.
pub(super) fn write_manifest(
    project: &mut PackageProject,
    doc: &toml_edit::DocumentMut,
) -> Result<(), FileError> {
    let text = doc.to_string();
    PackageManifest::parse(&text)?;
    project.set(PACKAGE_MANIFEST, text.into_bytes())
}

/// Write `metadata` into `package.toml`, keeping comments and every other
/// key, and add starter content for a newly enabled skin or Lua capability.
/// The project is unchanged unless the result parses strictly.
pub fn apply_metadata(project: &mut PackageProject, metadata: &Metadata) -> Result<(), FileError> {
    let mut doc = manifest_doc(project)?;
    let string = |doc: &mut toml_edit::DocumentMut, key: &str, value: &str| {
        if value.is_empty() && matches!(key, "created_at" | "licensed_to") {
            doc.remove(key);
        } else {
            let mut next = toml_edit::Value::from(value);
            if let Some(previous) = doc.get(key).and_then(toml_edit::Item::as_value) {
                *next.decor_mut() = previous.decor().clone();
            }
            doc[key] = toml_edit::Item::Value(next);
        }
    };
    string(&mut doc, "min_app", &metadata.min_app);
    for (key, value) in [("base", &metadata.base), ("preview", &metadata.preview)] {
        if value.trim().is_empty() {
            doc.remove(key);
        } else {
            string(&mut doc, key, value.trim());
        }
    }
    for (key, values) in [
        ("name", &metadata.name),
        ("description", &metadata.description),
    ] {
        if !doc.contains_key(key) {
            doc[key] = toml_edit::Item::Table(toml_edit::Table::new());
        }
        for (locale, value) in values {
            doc[key][locale] = toml_edit::value(value.as_str());
        }
    }
    let mut tags = toml_edit::Array::new();
    for tag in &metadata.tags {
        tags.push(tag.as_str());
    }
    doc["tags"] = toml_edit::value(tags);
    string(&mut doc, "version", &metadata.version);
    string(&mut doc, "author", &metadata.author);
    string(&mut doc, "created_at", &metadata.created_at);
    string(&mut doc, "licensed_to", &metadata.licensed_to);
    string(&mut doc, "license", &metadata.license);
    let mut capabilities = toml_edit::Array::new();
    for c in [
        PackageCapability::Skin,
        PackageCapability::Resources,
        PackageCapability::Lua,
        PackageCapability::Sounds,
    ] {
        if metadata.capabilities.contains(&c) {
            capabilities.push(c.as_str());
        }
    }
    doc["capabilities"] = toml_edit::value(capabilities);
    if metadata.dependencies.is_empty() {
        doc.remove("dependencies");
    } else {
        if !doc.contains_key("dependencies") {
            doc["dependencies"] = toml_edit::Item::Table(toml_edit::Table::new());
        }
        let table = doc["dependencies"]
            .as_table_like_mut()
            .ok_or_else(|| error("dependencies must be a table"))?;
        let removed = table
            .iter()
            .map(|(k, _)| k.to_owned())
            .filter(|k| !metadata.dependencies.contains_key(k))
            .collect::<Vec<_>>();
        for key in removed {
            table.remove(&key);
        }
        for (id, version) in &metadata.dependencies {
            let mut value = toml_edit::Value::from(version.as_str());
            if let Some(old) = table.get(id).and_then(toml_edit::Item::as_value) {
                *value.decor_mut() = old.decor().clone();
            }
            table.insert(id, toml_edit::Item::Value(value));
        }
    }
    let lua = metadata.capabilities.contains(&PackageCapability::Lua);
    let mut next = project.clone();
    if lua && !doc.contains_key("lua") {
        let entry = if next.files.contains_key("main.lua") {
            "main.lua"
        } else {
            next.set("main.lua", LUA_TEMPLATE.into())?;
            "main.lua"
        };
        let mut table = toml_edit::Table::new();
        table["entry"] = toml_edit::value(entry);
        doc["lua"] = toml_edit::Item::Table(table);
    } else if !lua {
        doc.remove("lua");
    }
    if metadata.capabilities.contains(&PackageCapability::Skin)
        && !next.files.contains_key(MANIFEST)
    {
        next.set(MANIFEST, SKIN_TEMPLATE.into())?;
    }
    if metadata.capabilities.contains(&PackageCapability::Sounds)
        && !next.files.contains_key(crate::SOUNDS_MANIFEST)
    {
        next.set(crate::SOUNDS_MANIFEST, SOUNDS_TEMPLATE.into())?;
    }
    write_manifest(&mut next, &doc)?;
    *project = next;
    Ok(())
}

/// Replace `dependencies/` with the exact declared closure: bundled copies are
/// kept, missing ones come from installed packages. Offline only.
pub fn bundle_dependencies(
    project: &mut PackageProject,
    registry: &SkinRegistry,
) -> Result<(), FileError> {
    let resolved = registry.resolve_package(std::sync::Arc::new(project.clone()))?;
    let mut next = PackageProject::capture(&*resolved)?;
    // Signed local bytes stay exactly as they were.
    for (path, bytes) in &project.files {
        if !path.starts_with("dependencies/") {
            next.files.insert(path.clone(), bytes.clone());
        }
    }
    next.check_budget()?;
    *project = next;
    Ok(())
}

/// The 8 curated built-in skin IDs offered as starter templates in the wizard.
pub const CURATED_SKIN_TEMPLATES: &[&str] = &[
    "nanatype.halo",
    "nanatype.bubble",
    "nanatype.subtitle",
    "nanatype.parchment",
    "nanatype.rpg",
    "nanatype.livechat",
    "nanatype.sakura",
    "nanatype.vanilla",
];

/// Visible blank-canvas starter `skin.toml` (visible box fill, border, radius,
/// and text colour instead of transparent black defaults).
pub const SKIN_BLANK_TEMPLATE: &str = r##"# Blank starter canvas with visible dialogue styling. See docs/skins.md.
[chrome]
appearance = "light"
accent = "#7c6cf0"
surface = "#ffffff"
text = "#1e293b"

[dialogue]
region = [760.0, 180.0]
padding = [24.0, 20.0, 24.0, 18.0]

[dialogue.box]
color = "#fffffff2"
border_color = "#cbd5e1"
border_width = 1.5
radius = 16.0

[dialogue.text]
color = "#1e293b"
size = 24.0
line_height = 1.45

[dialogue.nameplate]
visible = true
color = "#7c6cf0"
text_color = "#ffffff"
size = 18.0
radius = 8.0
padding = [12.0, 4.0]
offset = [20.0, -14.0]

[dialogue.continue]
glyph = "▼"
color = "#7c6cf0"
motion = "bob"
bob_px = 3.0

[history]
bubble_color = "#f1f5f9e6"
bubble_radius = 12.0
name_color = "#7c6cf0"

[history.text]
color = "#1e293b"
"##;

/// How a new skin project starts in [`create_skin_project`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SkinStart {
    Blank,
    Inherit { base_id: String },
    Copy { base_id: String },
}

fn slugify_id_part(input: &str) -> String {
    let mut out = String::new();
    let mut prev_sep = false;
    for ch in input.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_sep = false;
        } else if !out.is_empty() && !prev_sep {
            out.push('-');
            prev_sep = true;
        }
    }
    while out.ends_with(['-', '_', '.']) {
        out.pop();
    }
    out
}

/// Generate a valid lowercase package ID (`<= 64` chars matching
/// [`crate::package::valid_id`]) from `display_name` and `author`.
pub fn generate_package_id(display_name: &str, author: &str) -> String {
    let author_slug = slugify_id_part(author);
    let name_slug = slugify_id_part(display_name);
    let mut id = match (author_slug.is_empty(), name_slug.is_empty()) {
        (false, false) => format!("{author_slug}.{name_slug}"),
        (true, false) => format!("custom.{name_slug}"),
        (false, true) => {
            let hash = blake3::hash(format!("{author}\0{display_name}").as_bytes());
            let hex = hash.to_hex();
            format!("{author_slug}.skin-{}", &hex[..8])
        }
        (true, true) => {
            if display_name.trim().is_empty() && author.trim().is_empty() {
                "custom.skin".into()
            } else {
                let hash = blake3::hash(format!("{author}\0{display_name}").as_bytes());
                let hex = hash.to_hex();
                format!("skin.custom-{}", &hex[..8])
            }
        }
    };
    if id.len() > 64 {
        id.truncate(64);
        while id.ends_with(['-', '_', '.']) {
            id.pop();
        }
    }
    if !crate::package::valid_id(&id) {
        let trimmed = id.trim_start_matches(|c: char| !c.is_ascii_alphanumeric());
        id = format!("pkg-{trimmed}");
        if id.len() > 64 {
            id.truncate(64);
            while id.ends_with(['-', '_', '.']) {
                id.pop();
            }
        }
    }
    if !crate::package::valid_id(&id) {
        "custom.skin".into()
    } else {
        id
    }
}

fn manifest_references_package(project: &PackageProject, package_id: &str) -> bool {
    let prefix = format!("pkg:{package_id}/");
    let has_prefix = |s: &str| s.starts_with(&prefix);
    fn walk_toml(val: &toml::Value, prefix: &str) -> bool {
        match val {
            toml::Value::String(s) => s.starts_with(prefix),
            toml::Value::Array(items) => items.iter().any(|v| walk_toml(v, prefix)),
            toml::Value::Table(map) => map.values().any(|v| walk_toml(v, prefix)),
            _ => false,
        }
    }
    if let Ok(manifest) = project.manifest()
        && manifest
            .lua
            .as_ref()
            .is_some_and(|l| l.reads.iter().any(|r| has_prefix(r)))
    {
        return true;
    }
    for file in [PACKAGE_MANIFEST, MANIFEST, crate::SOUNDS_MANIFEST] {
        if let Ok(text) = project.text(file)
            && let Ok(table) = parse_document(text)
            && walk_toml(&toml::Value::Table(table), &prefix)
        {
            return true;
        }
    }
    for (path, bytes) in &project.files {
        if path.starts_with("dependencies/") {
            continue;
        }
        let ext = extension(path);
        if matches!(ext.as_str(), "lua" | "wgsl")
            && let Ok(src) = std::str::from_utf8(bytes)
            && src.contains(&prefix)
        {
            return true;
        }
    }
    false
}

/// Update `package.toml` `base` and sync `[dependencies]` exact version from
/// `registry`, removing an orphaned previous base dependency when nothing else
/// in the project references it, and validating the resulting project cleanly.
pub fn set_base_with_dependency(
    project: &mut PackageProject,
    registry: &SkinRegistry,
    base_id: Option<&str>,
) -> Result<(), FileError> {
    let old_manifest = project.manifest()?;
    let old_base = old_manifest.meta.base.clone();
    let target_base = match base_id {
        Some(raw) => {
            let id = raw.trim();
            if !crate::package::valid_id(id) {
                return Err(error("invalid base skin ID"));
            }
            if id == old_manifest.meta.id {
                return Err(error("a package cannot inherit from itself"));
            }
            if !old_manifest.capabilities.contains(&PackageCapability::Skin) {
                return Err(error("only skin packages can set a base skin"));
            }
            let (base_manifest, _) = registry
                .packages()
                .into_iter()
                .find(|(m, _)| m.meta.id == id)
                .ok_or_else(|| error(format!("base skin `{id}` is not installed")))?;
            if !base_manifest.capabilities.contains(&PackageCapability::Skin) {
                return Err(error(format!("`{id}` is not a skin package")));
            }
            Some((id.to_owned(), base_manifest.meta.version))
        }
        None => None,
    };

    let mut doc = manifest_doc(project)?;
    let mut next = project.clone();

    match &target_base {
        Some((id, _)) => {
            let mut val = toml_edit::Value::from(id.as_str());
            if let Some(old) = doc.get("base").and_then(toml_edit::Item::as_value) {
                *val.decor_mut() = old.decor().clone();
            }
            doc["base"] = toml_edit::Item::Value(val);
        }
        None => {
            doc.remove("base");
        }
    }

    if let Some((id, version)) = &target_base {
        if !doc.contains_key("dependencies") {
            doc["dependencies"] = toml_edit::Item::Table(toml_edit::Table::new());
        }
        let deps = doc["dependencies"]
            .as_table_like_mut()
            .ok_or_else(|| error("dependencies must be a table"))?;
        let mut val = toml_edit::Value::from(version.as_str());
        if let Some(old) = deps.get(id).and_then(toml_edit::Item::as_value) {
            *val.decor_mut() = old.decor().clone();
        }
        deps.insert(id, toml_edit::Item::Value(val));
        let stale_prefix = format!("dependencies/{id}/");
        next.files.retain(|p, _| !p.starts_with(&stale_prefix));
    }

    if let Some(prev) = old_base.as_deref()
        && target_base.as_ref().map(|(id, _)| id.as_str()) != Some(prev)
        && !manifest_references_package(&next, prev)
    {
        if let Some(deps) = doc
            .get_mut("dependencies")
            .and_then(toml_edit::Item::as_table_like_mut)
        {
            deps.remove(prev);
        }
        let old_prefix = format!("dependencies/{prev}/");
        next.files.retain(|p, _| !p.starts_with(&old_prefix));
    }

    if doc
        .get("dependencies")
        .and_then(toml_edit::Item::as_table_like)
        .is_some_and(|t| t.is_empty())
    {
        doc.remove("dependencies");
    }

    write_manifest(&mut next, &doc)?;
    next.invalidate_hashes();
    registry.inspect_project(&next).map_err(|diags| {
        let msg = diags
            .into_iter()
            .filter(|d| d.severity == crate::Severity::Error)
            .map(|d| d.to_string())
            .collect::<Vec<_>>()
            .join("; ");
        error(if msg.is_empty() {
            "package validation failed".to_owned()
        } else {
            msg
        })
    })?;
    *project = next;
    Ok(())
}

fn rewrite_pkg_strings(val: &mut toml::Value, mapping: &BTreeMap<String, String>) {
    match val {
        toml::Value::String(s) => {
            if let Some(mapped) = mapping.get(s.as_str()) {
                *s = mapped.clone();
            }
        }
        toml::Value::Array(items) => {
            for item in items {
                rewrite_pkg_strings(item, mapping);
            }
        }
        toml::Value::Table(map) => {
            for (_, v) in map.iter_mut() {
                rewrite_pkg_strings(v, mapping);
            }
        }
        _ => {}
    }
}

fn set_new_skin_identity(
    project: &mut PackageProject,
    id: &str,
    display_name: &str,
    author: &str,
    license: &str,
) -> Result<(), FileError> {
    let mut doc = manifest_doc(project)?;
    let set_str = |doc: &mut toml_edit::DocumentMut, key: &str, value: &str| {
        let mut val = toml_edit::Value::from(value);
        if let Some(old) = doc.get(key).and_then(toml_edit::Item::as_value) {
            *val.decor_mut() = old.decor().clone();
        }
        doc[key] = toml_edit::Item::Value(val);
    };
    set_str(&mut doc, "id", id);
    set_str(&mut doc, "version", "1.0.0");
    set_str(&mut doc, "author", author);
    set_str(&mut doc, "license", license);
    doc.remove("catalogue_order");
    doc.remove("derived_from");
    doc.remove("created_at");
    doc.remove("licensed_to");
    let mut name = toml_edit::Table::new();
    name["zh-CN"] = toml_edit::value(display_name);
    name["en-US"] = toml_edit::value(display_name);
    doc["name"] = toml_edit::Item::Table(name);
    write_manifest(project, &doc)
}

/// Create a new skin [`PackageProject`] from a blank canvas, an inherited base
/// skin, or a standalone copy of an existing skin.
pub fn create_skin_project(
    registry: &SkinRegistry,
    start: SkinStart,
    display_name: &str,
    author: &str,
    license: &str,
    id_override: Option<&str>,
) -> Result<PackageProject, FileError> {
    let id = match id_override.map(str::trim).filter(|s| !s.is_empty()) {
        Some(custom) => {
            if !crate::package::valid_id(custom) {
                return Err(error("invalid package ID"));
            }
            custom.to_owned()
        }
        None => generate_package_id(display_name, author),
    };
    let display = match display_name.trim() {
        "" => id.as_str(),
        name => name,
    };
    let author = author.trim();
    let license = license.trim();

    let project = match start {
        SkinStart::Blank => {
            let mut p = template(ProjectKind::Skin, &id)?;
            p.set(MANIFEST, SKIN_BLANK_TEMPLATE.as_bytes().to_vec())?;
            set_new_skin_identity(&mut p, &id, display, author, license)?;
            p
        }
        SkinStart::Inherit { base_id } => {
            let mut p = template(ProjectKind::Skin, &id)?;
            let starter = format!("# Inherits from {base_id}. Add overrides below.\n");
            p.set(MANIFEST, starter.into_bytes())?;
            set_new_skin_identity(&mut p, &id, display, author, license)?;
            set_base_with_dependency(&mut p, registry, Some(&base_id))?;
            return Ok(p);
        }
        SkinStart::Copy { base_id } => {
            let source_files = registry.package_files(&base_id)?;
            let source_manifest = PackageManifest::read(&*source_files)?;
            if !source_manifest.capabilities.contains(&PackageCapability::Skin) {
                return Err(error(format!("`{base_id}` is not a skin package")));
            }
            if source_manifest.meta.base.is_none() {
                let mut copy = PackageProject::capture(&*source_files)?;
                copy.files.remove(INTEGRITY_FILE);
                let mut doc = manifest_doc(&copy)?;
                doc.remove("base");
                write_manifest(&mut copy, &doc)?;
                set_new_skin_identity(&mut copy, &id, display, author, license)?;
                copy.invalidate_hashes();
                copy
            } else {
                let loaded = registry.load(&base_id).map_err(|diags| {
                    let msg = diags
                        .into_iter()
                        .filter(|d| d.severity == crate::Severity::Error)
                        .map(|d| d.to_string())
                        .collect::<Vec<_>>()
                        .join("; ");
                    error(if msg.is_empty() {
                        format!("failed to load `{base_id}`")
                    } else {
                        msg
                    })
                })?;
                let skin_table =
                    crate::load::standalone_skin_manifest(&loaded.skin).map_err(error)?;
                let mut copy = template(ProjectKind::Skin, &id)?;
                let mut mapping = BTreeMap::new();
                for path in loaded.files.list() {
                    if path == PACKAGE_MANIFEST
                        || path == MANIFEST
                        || path == INTEGRITY_FILE
                        || path == crate::SOUNDS_MANIFEST
                    {
                        continue;
                    }
                    if let Some(rest) = path.strip_prefix("pkg:") {
                        let Some((owner, rel)) = rest.split_once('/') else {
                            continue;
                        };
                        if [
                            PACKAGE_MANIFEST,
                            MANIFEST,
                            INTEGRITY_FILE,
                            crate::SOUNDS_MANIFEST,
                        ]
                        .contains(&rel)
                        {
                            continue;
                        }
                        let dest = if !copy.files.contains_key(rel) && !loaded.files.exists(rel) {
                            rel.to_owned()
                        } else {
                            format!("inherited/{owner}/{rel}")
                        };
                        let bytes = loaded.files.read(&path)?;
                        copy.set(&dest, bytes)?;
                        mapping.insert(path, dest);
                    } else {
                        let bytes = loaded.files.read(&path)?;
                        copy.set(&path, bytes)?;
                    }
                }
                let mut val = toml::Value::Table(skin_table);
                rewrite_pkg_strings(&mut val, &mapping);
                let skin_toml = toml::to_string_pretty(&val).map_err(error)?;
                copy.set(MANIFEST, skin_toml.into_bytes())?;
                set_new_skin_identity(&mut copy, &id, display, author, license)?;
                copy
            }
        }
    };

    registry.inspect_project(&project).map_err(|diags| {
        let msg = diags
            .into_iter()
            .filter(|d| d.severity == crate::Severity::Error)
            .map(|d| d.to_string())
            .collect::<Vec<_>>()
            .join("; ");
        error(if msg.is_empty() {
            "package validation failed".to_owned()
        } else {
            msg
        })
    })?;
    Ok(project)
}

/// An unsigned copy under a new ID that records where it came from. Its
/// former signature is dropped, so nothing it ships claims the original
/// signer's protection.
pub fn derive_copy(project: &PackageProject, id: &str) -> Result<PackageProject, FileError> {
    let manifest = project.manifest()?;
    if !crate::package::valid_id(id) || id == manifest.meta.id {
        return Err(error("a derived copy needs a new package ID"));
    }
    let mut doc = manifest_doc(project)?;
    doc["id"] = toml_edit::value(id);
    doc["derived_from"] =
        toml_edit::value(format!("{}@{}", manifest.meta.id, manifest.meta.version));
    let mut copy = project.clone();
    // Unsigned now, so every local file is editable.
    copy.files.remove(INTEGRITY_FILE);
    write_manifest(&mut copy, &doc)?;
    Ok(copy)
}
