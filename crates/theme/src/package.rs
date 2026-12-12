//! Versioned package identity and explicit, read-only resource namespaces.
use crate::{FileError, Meta, SkinFiles, clean_path};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashSet},
    path::Path,
    sync::Arc,
};

pub const PACKAGE_MANIFEST: &str = "package.toml";
pub const PACKAGE_FORMAT: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PackageCapability {
    Skin,
    Template,
    Resources,
    Lua,
    Script,
    /// A sound pack: `sounds.toml` (see `crate::sound_pack`).
    Sounds,
}

impl PackageCapability {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Skin => "skin",
            Self::Template => "template",
            Self::Resources => "resources",
            Self::Lua => "lua",
            Self::Script => "script",
            Self::Sounds => "sounds",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PackageManifest {
    pub format: u32,
    #[serde(flatten)]
    pub meta: Meta,
    pub capabilities: Vec<PackageCapability>,
    #[serde(default)]
    pub dependencies: BTreeMap<String, String>,
    #[serde(default)]
    pub catalogue_order: u32,
    /// Script entry and the declared data it may read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lua: Option<LuaSpec>,
    /// Optional `[script]` policy for `capabilities = ["script"]` Vue SFC packages.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub script: Option<ScriptSpec>,
    /// Declared data resources, shared by skins, pipelines and scripts.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub data: BTreeMap<String, crate::DataSpec>,
    /// Author-declared creation date and license recipient, independent of capability.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub created_at: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub licensed_to: String,
    /// `id@x.y.z` of the package an unsigned derived copy was made from.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub derived_from: String,
}

/// `[script]`: optional declared data reads and memory budget for Vue `<script setup>` packages.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScriptSpec {
    /// Data references (`id` or `pkg:<dependency>/<id>`) scripts in `templates/*.vue` may query.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reads: Vec<String>,
    /// Optional per-package Wasm linear memory cap in MiB (default 8, max 16).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_mb: Option<u32>,
}

/// `[lua]`: everything a script is granted is listed here.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LuaSpec {
    /// Lua source entry; never a native module or bytecode.
    pub entry: String,
    /// Data references (`id` or `pkg:<dependency>/<id>`) the script may query.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reads: Vec<String>,
    /// Scene component names (`[components]` in `PluginUpdate`) this plugin exports.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub components: Vec<String>,
    /// Declared `plugin.<pkg>.<field>` binding keys and their value kinds.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub bindings: BTreeMap<String, String>,
}

impl PackageManifest {
    pub fn entry(&self) -> Option<&str> {
        self.lua.as_ref().map(|l| l.entry.as_str())
    }
    pub fn to_toml(&self) -> Result<String, FileError> {
        self.validate()?;
        toml::to_string_pretty(self).map_err(|e| FileError::Io(e.to_string()))
    }
    pub fn read(files: &dyn SkinFiles) -> Result<Self, FileError> {
        if let Some(package) = files.cached_package_manifest() {
            package.validate()?;
            return Ok(package.clone());
        }
        let bytes = files.read(PACKAGE_MANIFEST)?;
        if bytes.len() > 64 * 1024 {
            return Err(FileError::TooLarge {
                path: PACKAGE_MANIFEST.into(),
                bytes: bytes.len() as u64,
            });
        }
        let text = std::str::from_utf8(&bytes).map_err(|e| FileError::Io(e.to_string()))?;
        Self::parse(text)
    }

    /// Parse strictly: identity and permissions never silently drop a misspelt key.
    pub fn parse(text: &str) -> Result<Self, FileError> {
        let table: toml::Table = toml::from_str(text).map_err(|e| FileError::Io(e.to_string()))?;
        if let Some(key) = table.keys().find(|k| !ROOT_KEYS.contains(&k.as_str())) {
            return Err(FileError::Io(format!("package.toml: unknown key `{key}`")));
        }
        let package: Self = table
            .try_into()
            .map_err(|e: toml::de::Error| FileError::Io(e.to_string()))?;
        package.validate()?;
        Ok(package)
    }

    /// Declared capabilities must describe what the package actually ships.
    pub(crate) fn validate_content(&self, files: &dyn SkinFiles) -> Result<(), FileError> {
        let invalid = |message: &str| FileError::Io(format!("package.toml: {message}"));
        let has = |c| self.capabilities.contains(&c);
        // Listing, not reading: payloads stay unread until budgets are checked.
        let listed = (has(PackageCapability::Resources)
            || has(PackageCapability::Template)
            || has(PackageCapability::Script))
            .then(|| files.list());
        let listed_set: Option<HashSet<&str>> = listed
            .as_deref()
            .map(|paths| paths.iter().map(String::as_str).collect());
        let exists = |path: &str| match &listed_set {
            Some(set) => set.contains(path),
            None => files.exists(path),
        };
        let has_vue_templates = listed
            .as_deref()
            .map(|paths| {
                paths
                    .iter()
                    .any(|p| p.starts_with("templates/") && p.ends_with(".vue"))
            })
            .unwrap_or_else(|| {
                files
                    .list()
                    .iter()
                    .any(|p| p.starts_with("templates/") && p.ends_with(".vue"))
            });
        if has(PackageCapability::Skin) != exists(crate::load::MANIFEST) {
            return Err(invalid(
                "the skin capability and skin.toml must appear together",
            ));
        }
        if has(PackageCapability::Sounds) != exists(crate::SOUNDS_MANIFEST) {
            return Err(invalid(
                "the sounds capability and sounds.toml must appear together",
            ));
        }
        if (has(PackageCapability::Template) || has(PackageCapability::Script))
            != has_vue_templates
        {
            return Err(invalid(
                "the template/script capability and templates/*.vue must appear together",
            ));
        }
        if let Some(entry) = self.entry()
            && !exists(entry)
        {
            return Err(invalid("the Lua entry does not exist"));
        }
        for (id, spec) in &self.data {
            if !exists(&spec.path) {
                return Err(invalid(&format!("data.{id} file does not exist")));
            }
            let bytes = files.file_len(&spec.path)?;
            if bytes > spec.format.max_raw() {
                return Err(FileError::TooLarge {
                    path: spec.path.clone(),
                    bytes,
                });
            }
        }
        if has(PackageCapability::Resources)
            && let Some(listed) = &listed
            && !listed.iter().any(|path| {
                !path.starts_with("pkg:")
                    && !path.starts_with("dependencies/")
                    && ![
                        PACKAGE_MANIFEST,
                        crate::INTEGRITY_FILE,
                        crate::load::MANIFEST,
                        crate::SOUNDS_MANIFEST,
                    ]
                    .contains(&path.as_str())
                    && !(path.starts_with("templates/") && path.ends_with(".vue"))
                    && self.entry() != Some(path)
            })
        {
            return Err(invalid("the resources capability needs resource files"));
        }
        Ok(())
    }

    pub fn validate(&self) -> Result<(), FileError> {
        let invalid = |message: &str| FileError::Io(format!("package.toml: {message}"));
        if self.meta.author.len() > 1024
            || self.licensed_to.len() > 1024
            || self.meta.license.len() > 1024
            || !valid_date(&self.created_at)
        {
            return Err(invalid(
                "author/license recipient too long or invalid YYYY-MM-DD creation date",
            ));
        }
        if !self.derived_from.is_empty()
            && !self
                .derived_from
                .split_once('@')
                .is_some_and(|(id, version)| valid_id(id) && exact_version(version))
        {
            return Err(invalid("derived_from must be `package-id@x.y.z`"));
        }
        if version_tuple(&self.meta.min_app).is_none() {
            return Err(invalid("invalid min_app version"));
        }
        if self.format != PACKAGE_FORMAT || !crate::is_supported_schema(self.meta.schema) {
            return Err(invalid(
                "unsupported package format/schema; legacy packages must be recreated",
            ));
        }
        if !valid_id(&self.meta.id)
            || !exact_version(&self.meta.version)
            || self.capabilities.is_empty()
            || self.capabilities.len() > 6
            || self.dependencies.len() > 32
        {
            return Err(invalid(
                "invalid package identity, exact version or capabilities",
            ));
        }
        for (id, version) in &self.dependencies {
            if !valid_id(id) || id == &self.meta.id || !exact_version(version) {
                return Err(invalid(
                    "dependencies require a different package ID and exact version",
                ));
            }
        }
        if self.data.len() > 64 {
            return Err(invalid("at most 64 data resources"));
        }
        for (id, spec) in &self.data {
            spec.validate(id).map_err(|e| invalid(&e))?;
        }
        match (
            &self.lua,
            self.capabilities.contains(&PackageCapability::Lua),
        ) {
            (Some(lua), true) => {
                clean_path(&lua.entry)?;
                if !lua.entry.ends_with(".lua") {
                    return Err(invalid("Lua entry must be source (.lua)"));
                }
                validate_reads(
                    &lua.reads,
                    &self.meta.id,
                    &self.data,
                    &self.dependencies,
                    "lua.reads",
                )?;
                if lua.components.len() > 16 {
                    return Err(invalid("a script may declare at most 16 components"));
                }
                let mut seen_components = HashSet::new();
                for name in &lua.components {
                    let ok = !name.is_empty()
                        && name.len() <= 64
                        && name
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b));
                    if !ok || !seen_components.insert(name.as_str()) {
                        return Err(invalid(&format!(
                            "invalid or duplicate lua.components entry `{name}`"
                        )));
                    }
                }
                if lua.bindings.len() > 64 {
                    return Err(invalid("a script may declare at most 64 bindings"));
                }
                for (key, kind) in &lua.bindings {
                    let key_ok = !key.is_empty()
                        && key.len() <= 64
                        && key.split('.').all(|seg| {
                            !seg.is_empty()
                                && seg.len() <= 48
                                && seg.bytes().all(|b| {
                                    b.is_ascii_lowercase()
                                        || b.is_ascii_digit()
                                        || b == b'_'
                                        || b == b'-'
                                })
                        });
                    let kind_ok = matches!(
                        kind.as_str(),
                        "string" | "number" | "progress" | "bool" | "color" | "list" | "any"
                    );
                    if !key_ok {
                        return Err(invalid(&format!("invalid lua.bindings key `{key}`")));
                    }
                    if !kind_ok {
                        return Err(invalid(&format!(
                            "invalid lua.bindings kind `{kind}` for `{key}`"
                        )));
                    }
                }
            }
            (None, true) => return Err(invalid("Lua package needs [lua] entry")),
            (Some(_), false) => return Err(invalid("[lua] requires the lua capability")),
            (None, false) => {}
        }
        if let Some(script) = &self.script {
            if !self.capabilities.contains(&PackageCapability::Script) {
                return Err(invalid("[script] requires the script capability"));
            }
            validate_reads(
                &script.reads,
                &self.meta.id,
                &self.data,
                &self.dependencies,
                "script.reads",
            )?;
            if let Some(mb) = script.memory_mb
                && !(1..=16).contains(&mb)
            {
                return Err(invalid("script.memory_mb must be between 1 and 16 MiB"));
            }
        }
        Ok(())
    }
}

fn validate_reads(
    reads: &[String],
    package_id: &str,
    data: &BTreeMap<String, crate::DataSpec>,
    dependencies: &BTreeMap<String, String>,
    field: &str,
) -> Result<(), FileError> {
    let invalid = |message: &str| FileError::Io(format!("package.toml: {message}"));
    if reads.len() > 32 {
        return Err(invalid("a script may declare at most 32 reads"));
    }
    for (i, reference) in reads.iter().enumerate() {
        let (package, id) = crate::data::split_reference(reference).map_err(|e| invalid(&e))?;
        let declared = match package {
            None => data.contains_key(id),
            Some(pkg) if pkg == package_id => data.contains_key(id),
            Some(pkg) => dependencies.contains_key(pkg),
        };
        if !declared || reads[..i].contains(reference) {
            return Err(invalid(&format!(
                "{field} `{reference}` must name declared data or a declared dependency, once"
            )));
        }
    }
    Ok(())
}

/// Every accepted top-level key of `package.toml`, including flattened `Meta`.
const ROOT_KEYS: &[&str] = &[
    "format",
    "capabilities",
    "dependencies",
    "catalogue_order",
    "lua",
    "script",
    "data",
    "created_at",
    "licensed_to",
    "derived_from",
    "schema",
    "id",
    "version",
    "min_app",
    "base",
    "name",
    "description",
    "author",
    "license",
    "preview",
    "tags",
];

fn valid_date(date: &str) -> bool {
    if date.is_empty() {
        return true;
    }
    if !date.is_ascii()
        || date.len() != 10
        || date.as_bytes()[4] != b'-'
        || date.as_bytes()[7] != b'-'
    {
        return false;
    }
    let (Ok(year), Ok(month), Ok(day)) = (
        date[..4].parse::<u32>(),
        date[5..7].parse::<u32>(),
        date[8..].parse::<u32>(),
    ) else {
        return false;
    };
    let days = match month {
        4 | 6 | 9 | 11 => 30,
        2 if year.is_multiple_of(400) || (year.is_multiple_of(4) && !year.is_multiple_of(100)) => {
            29
        }
        2 => 28,
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        _ => 0,
    };
    year > 0 && day > 0 && day <= days
}

pub fn valid_id(id: &str) -> bool {
    nanatype_model::valid_package_id(id) && clean_path(id).is_ok()
}

pub(crate) fn exact_version(version: &str) -> bool {
    let parts: Vec<_> = version.split('.').collect();
    version.len() <= 32
        && parts.len() == 3
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
}

pub(crate) fn version_tuple(v: &str) -> Option<(u32, u32, u32)> {
    let mut parts = v.trim().split(['.', '-', '+']);
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next().unwrap_or("0").parse().ok()?;
    let patch = parts.next().unwrap_or("0").parse().ok()?;
    Some((major, minor, patch))
}

/// Validate a manifest resource reference; filesystem paths use `clean_path`.
pub fn clean_resource_path(path: &str) -> Result<String, FileError> {
    if let Some(rest) = path.strip_prefix("pkg:") {
        let (id, rel) = rest
            .split_once('/')
            .ok_or_else(|| FileError::UnsafePath(path.into()))?;
        if !valid_id(id) {
            return Err(FileError::UnsafePath(path.into()));
        }
        Ok(format!("pkg:{id}/{}", clean_path(rel)?))
    } else {
        clean_path(path)
    }
}

/// A view into a bundled dependency; callers never receive its physical path.
#[derive(Debug)]
pub(crate) struct PrefixFiles {
    pub files: Arc<dyn SkinFiles>,
    pub prefix: String,
}
impl SkinFiles for PrefixFiles {
    fn file_len(&self, path: &str) -> Result<u64, FileError> {
        self.files
            .file_len(&format!("{}/{}", self.prefix, clean_path(path)?))
    }
    fn exists(&self, path: &str) -> bool {
        clean_path(path).is_ok_and(|p| self.files.exists(&format!("{}/{p}", self.prefix)))
    }
    fn read(&self, path: &str) -> Result<Vec<u8>, FileError> {
        self.files
            .read(&format!("{}/{}", self.prefix, clean_path(path)?))
    }
    fn list(&self) -> Vec<String> {
        let prefix = format!("{}/", self.prefix);
        self.files
            .list()
            .into_iter()
            .filter_map(|p| p.strip_prefix(&prefix).map(str::to_owned))
            .collect()
    }
    fn watch_roots(&self) -> Vec<std::path::PathBuf> {
        self.files.watch_roots()
    }
}

#[derive(Debug)]
pub(crate) struct NamespaceFiles {
    pub files: Arc<dyn SkinFiles>,
    pub id: String,
}
impl SkinFiles for NamespaceFiles {
    fn file_len(&self, path: &str) -> Result<u64, FileError> {
        if path.starts_with("pkg:") {
            self.files.file_len(path)
        } else {
            self.files
                .file_len(&format!("pkg:{}/{}", self.id, clean_path(path)?))
        }
    }
    fn exists(&self, path: &str) -> bool {
        if path.starts_with("pkg:") {
            self.files.exists(path)
        } else {
            clean_path(path).is_ok_and(|p| self.files.exists(&format!("pkg:{}/{p}", self.id)))
        }
    }
    fn read(&self, path: &str) -> Result<Vec<u8>, FileError> {
        if path.starts_with("pkg:") {
            self.files.read(path)
        } else {
            self.files
                .read(&format!("pkg:{}/{}", self.id, clean_path(path)?))
        }
    }
    fn list(&self) -> Vec<String> {
        let prefix = format!("pkg:{}/", self.id);
        self.files
            .list()
            .into_iter()
            .filter_map(|p| p.strip_prefix(&prefix).map(str::to_owned))
            .collect()
    }
    fn watch_roots(&self) -> Vec<std::path::PathBuf> {
        self.files.watch_roots()
    }
}

#[derive(Debug)]
pub(crate) struct PackageFiles {
    pub manifest: PackageManifest,
    pub local: Arc<dyn SkinFiles>,
    pub dependencies: BTreeMap<String, Arc<dyn SkinFiles>>,
}
impl PackageFiles {
    fn route(&self, path: &str) -> Result<(&dyn SkinFiles, String), FileError> {
        let clean = clean_resource_path(path)?;
        if let Some(rest) = clean.strip_prefix("pkg:") {
            let (id, rel) = rest
                .split_once('/')
                .ok_or_else(|| FileError::UnsafePath(path.into()))?;
            if id == self.manifest.meta.id {
                return Ok((&*self.local, rel.to_owned()));
            }
            let dep = self
                .dependencies
                .get(id)
                .ok_or_else(|| FileError::Missing(format!("undeclared dependency {id}")))?;
            Ok((&**dep, rel.to_owned()))
        } else {
            Ok((&*self.local, clean))
        }
    }
}

impl SkinFiles for PackageFiles {
    fn cached_skin_manifest(&self) -> Option<&toml::Table> {
        self.local.cached_skin_manifest()
    }
    fn cached_package_manifest(&self) -> Option<&PackageManifest> {
        Some(&self.manifest)
    }
    fn file_len(&self, path: &str) -> Result<u64, FileError> {
        let (target, rel) = self.route(path)?;
        target.file_len(&rel)
    }
    fn exists(&self, path: &str) -> bool {
        self.route(path)
            .is_ok_and(|(target, rel)| target.exists(&rel))
    }
    fn read(&self, path: &str) -> Result<Vec<u8>, FileError> {
        let (target, rel) = self.route(path)?;
        target.read(&rel)
    }
    fn hash_file(&self, path: &str) -> Result<[u8; 32], FileError> {
        let (target, rel) = self.route(path)?;
        target.hash_file(&rel)
    }
    fn list(&self) -> Vec<String> {
        let mut paths: Vec<_> = self
            .local
            .list()
            .into_iter()
            .filter(|p| !p.starts_with("dependencies/"))
            .collect();
        for (id, files) in &self.dependencies {
            paths.extend(
                files
                    .list()
                    .into_iter()
                    .filter(|p| !p.starts_with("dependencies/") && !p.starts_with("pkg:"))
                    .map(|p| format!("pkg:{id}/{p}")),
            );
        }
        paths.sort();
        paths.dedup();
        paths
    }
    fn root(&self) -> Option<&Path> {
        self.local.root()
    }
    fn watch_roots(&self) -> Vec<std::path::PathBuf> {
        let mut roots = self.local.watch_roots();
        roots.extend(self.dependencies.values().flat_map(|f| f.watch_roots()));
        roots.sort();
        roots.dedup();
        roots
    }
}

fn qualify_path(s: &mut String, owner: &str) {
    if !s.is_empty() && !s.starts_with('#') && !s.starts_with("builtin:") && !s.starts_with("pkg:")
    {
        *s = format!("pkg:{owner}/{s}");
    }
}

fn qualify_str_field(table: &mut toml::Table, key: &str, owner: &str) {
    if let Some(toml::Value::String(s)) = table.get_mut(key) {
        qualify_path(s, owner);
    }
}

fn qualify_str_array(table: &mut toml::Table, key: &str, owner: &str) {
    if let Some(toml::Value::Array(items)) = table.get_mut(key) {
        for item in items {
            if let toml::Value::String(s) = item {
                qualify_path(s, owner);
            }
        }
    }
}

fn qualify_str_map(table: &mut toml::Table, key: &str, owner: &str) {
    if let Some(toml::Value::Table(map)) = table.get_mut(key) {
        for (_, value) in map.iter_mut() {
            if let toml::Value::String(s) = value {
                qualify_path(s, owner);
            }
        }
    }
}

fn qualify_frame(table: &mut toml::Table, key: &str, owner: &str) {
    if let Some(toml::Value::Table(frame)) = table.get_mut(key) {
        qualify_str_field(frame, "image", owner);
    }
}

fn qualify_decor_array(table: &mut toml::Table, owner: &str) {
    if let Some(toml::Value::Array(decor)) = table.get_mut("decor") {
        for item in decor {
            if let toml::Value::Table(entry) = item {
                qualify_str_field(entry, "image", owner);
            }
        }
    }
}

fn qualify_dialogue_layout(layout: &mut toml::Table, owner: &str) {
    for part in ["box", "nameplate"] {
        if let Some(toml::Value::Table(t)) = layout.get_mut(part) {
            qualify_frame(t, "frame", owner);
        }
    }
    if let Some(toml::Value::Table(portrait)) = layout.get_mut("portrait") {
        qualify_str_field(portrait, "image", owner);
        qualify_str_map(portrait, "variants", owner);
    }
    if let Some(toml::Value::Table(cont)) = layout.get_mut("continue") {
        qualify_str_field(cont, "image", owner);
    }
    qualify_decor_array(layout, owner);
}

/// Qualify inherited file references with their original package owner using
/// typed manifest paths rather than wildcard key tables.
pub(crate) fn qualify_resources(table: &mut toml::Table, owner: &str) {
    if let Some(toml::Value::Table(meta)) = table.get_mut("meta") {
        qualify_str_field(meta, "preview", owner);
    }
    if let Some(toml::Value::Table(fonts)) = table.get_mut("fonts") {
        for role in ["body", "name", "accent", "latin"] {
            if let Some(toml::Value::Table(spec)) = fonts.get_mut(role) {
                qualify_str_field(spec, "file", owner);
            }
        }
    }
    for group in ["shaders", "materials"] {
        if let Some(toml::Value::Table(specs)) = table.get_mut(group) {
            for (_, spec) in specs.iter_mut() {
                if let Some(spec) = spec.as_table_mut() {
                    qualify_str_field(spec, "source", owner);
                    qualify_str_array(spec, "textures", owner);
                }
            }
        }
    }
    if let Some(toml::Value::Table(pipelines)) = table.get_mut("pipelines") {
        for (_, pipeline) in pipelines.iter_mut() {
            if let Some(inputs) = pipeline
                .as_table_mut()
                .and_then(|p| p.get_mut("inputs"))
                .and_then(toml::Value::as_table_mut)
            {
                for (_, port) in inputs.iter_mut() {
                    if let Some(port) = port.as_table_mut() {
                        qualify_str_field(port, "data", owner);
                    }
                }
            }
        }
    }
    if let Some(toml::Value::Table(dialogue)) = table.get_mut("dialogue") {
        qualify_str_field(dialogue, "background", owner);
        qualify_dialogue_layout(dialogue, owner);
        if let Some(toml::Value::Table(responsive)) = dialogue.get_mut("responsive") {
            for key in ["landscape", "portrait", "single_line"] {
                if let Some(toml::Value::Table(layout)) = responsive.get_mut(key) {
                    qualify_dialogue_layout(layout, owner);
                }
            }
            if let Some(toml::Value::Array(rules)) = responsive.get_mut("rules") {
                for rule in rules {
                    if let Some(layout) = rule
                        .as_table_mut()
                        .and_then(|r| r.get_mut("layout"))
                        .and_then(toml::Value::as_table_mut)
                    {
                        qualify_dialogue_layout(layout, owner);
                    }
                }
            }
        }
    }
    if let Some(toml::Value::Table(history)) = table.get_mut("history") {
        qualify_frame(history, "bubble_frame", owner);
        qualify_decor_array(history, owner);
    }
    if let Some(toml::Value::Table(sounds)) = table.get_mut("sounds") {
        qualify_str_field(sounds, "open", owner);
        qualify_str_field(sounds, "advance", owner);
        qualify_str_map(sounds, "se", owner);
        if let Some(toml::Value::Table(typing)) = sounds.get_mut("typing") {
            qualify_str_array(typing, "files", owner);
        }
        if let Some(toml::Value::Table(keys)) = sounds.get_mut("keys") {
            qualify_str_array(keys, "files", owner);
            qualify_str_field(keys, "enter", owner);
            qualify_str_field(keys, "backspace", owner);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DirFiles, SKIN_SCHEMA, SkinRegistry};
    use std::fs;
    fn put(
        root: &Path,
        id: &str,
        capabilities: Vec<PackageCapability>,
        dependencies: &[(&str, &str)],
        base: Option<&str>,
        skin: Option<&str>,
    ) {
        let dir = root.join(id);
        fs::create_dir_all(&dir).unwrap();
        let package = PackageManifest {
            format: PACKAGE_FORMAT,
            meta: Meta {
                id: id.into(),
                version: "1.0.0".into(),
                base: base.map(str::to_owned),
                ..Default::default()
            },
            capabilities,
            dependencies: dependencies
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
            catalogue_order: 0,
            lua: None,
            script: None,
            data: Default::default(),
            created_at: String::new(),
            licensed_to: String::new(),
            derived_from: String::new(),
        };
        fs::write(
            dir.join(PACKAGE_MANIFEST),
            toml::to_string_pretty(&package).unwrap(),
        )
        .unwrap();
        if let Some(skin) = skin {
            fs::write(dir.join("skin.toml"), skin).unwrap();
        }
    }
    #[test]
    fn namespaces_require_declared_exact_dependencies_and_never_escape_roots() {
        let dir = tempfile::tempdir().unwrap();
        put(
            dir.path(),
            "shared",
            vec![PackageCapability::Resources],
            &[],
            None,
            None,
        );
        fs::write(dir.path().join("shared/note.txt"), "shared").unwrap();
        put(
            dir.path(),
            "consumer",
            vec![PackageCapability::Skin],
            &[("shared", "1.0.0")],
            None,
            Some(""),
        );
        let registry = SkinRegistry::new(Some(dir.path().into()), "1.0.0");
        let files = registry.package_files("consumer").unwrap();
        assert_eq!(files.read("pkg:shared/note.txt").unwrap(), b"shared");
        for path in [
            "pkg:other/note.txt",
            "pkg:shared/../note.txt",
            "pkg:shared/C:/x",
            "https://example.com/file",
            "\\\\server\\file",
        ] {
            assert!(files.read(path).is_err(), "{path}");
        }
        assert!(
            registry
                .package_files("shared")
                .unwrap()
                .read("pkg:consumer/skin.toml")
                .is_err()
        );
        put(
            dir.path(),
            "consumer",
            vec![PackageCapability::Skin],
            &[("shared", "2.0.0")],
            None,
            Some(""),
        );
        assert!(registry.package_files("consumer").is_err());
    }
    #[test]
    fn cycles_missing_dependencies_and_legacy_packages_fail_closed() {
        let dir = tempfile::tempdir().unwrap();
        put(
            dir.path(),
            "a",
            vec![PackageCapability::Resources],
            &[("b", "1.0.0")],
            None,
            None,
        );
        put(
            dir.path(),
            "b",
            vec![PackageCapability::Resources],
            &[("a", "1.0.0")],
            None,
            None,
        );
        for id in ["a", "b"] {
            fs::write(dir.path().join(id).join("note.txt"), id).unwrap();
        }
        let registry = SkinRegistry::new(Some(dir.path().into()), "1.0.0");
        let error = registry.package_files("a").unwrap_err().to_string();
        assert!(error.contains("cyclic"), "{error}");
        put(
            dir.path(),
            "a",
            vec![PackageCapability::Resources],
            &[("absent", "1.0.0")],
            None,
            None,
        );
        assert!(registry.package_files("a").is_err());
        let mut package = PackageManifest::read(&DirFiles::new(dir.path().join("b"))).unwrap();
        package.meta.schema = SKIN_SCHEMA - 1;
        assert!(package.validate().is_err());
    }
    #[test]
    fn full_exports_reinstall_offline_and_can_be_exported_again() {
        let dir = tempfile::tempdir().unwrap();
        let sources = dir.path().join("sources");
        put(
            &sources,
            "shared",
            vec![PackageCapability::Resources],
            &[],
            None,
            None,
        );
        fs::write(sources.join("shared/note.txt"), "portable").unwrap();
        put(
            &sources,
            "consumer",
            vec![PackageCapability::Skin],
            &[("shared", "1.0.0")],
            None,
            Some(""),
        );
        let registry = SkinRegistry::new(Some(sources), "1.0.0");
        let archive = dir.path().join("consumer.ntpkg");
        registry.export("consumer", &archive).unwrap();
        let mut offline = SkinRegistry::new(Some(dir.path().join("offline")), "1.0.0");
        offline.install(&archive).unwrap();
        assert_eq!(
            offline
                .load("consumer")
                .unwrap()
                .files
                .read("pkg:shared/note.txt")
                .unwrap(),
            b"portable"
        );
        let again = dir.path().join("again.ntpkg");
        offline.export("consumer", &again).unwrap();
        offline.inspect_archive(&again).unwrap();
    }
    #[test]
    fn inherited_resources_keep_their_owner_despite_local_filename_collisions() {
        let dir = tempfile::tempdir().unwrap();
        put(
            dir.path(),
            "base",
            vec![PackageCapability::Skin],
            &[],
            None,
            Some("[dialogue]\nbackground='same.png'\n"),
        );
        let mut png = std::io::Cursor::new(Vec::new());
        image::RgbaImage::new(4, 4)
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        fs::write(dir.path().join("base/same.png"), png.into_inner()).unwrap();
        put(
            dir.path(),
            "child",
            vec![PackageCapability::Skin],
            &[("base", "1.0.0")],
            Some("base"),
            Some(""),
        );
        fs::write(dir.path().join("child/same.png"), b"not the base artwork").unwrap();
        let mut registry = SkinRegistry::new(Some(dir.path().into()), "1.0.0");
        let loaded = registry.load("child").unwrap();
        assert_eq!(
            loaded.skin.dialogue.background.as_deref(),
            Some("pkg:base/same.png")
        );
        assert_ne!(
            loaded.files.read("same.png").unwrap(),
            loaded.files.read("pkg:base/same.png").unwrap()
        );
        assert!(registry.remove("base").is_err());
    }
    #[test]
    fn renaming_a_skin_never_changes_its_rendering_contract() {
        let dir = tempfile::tempdir().unwrap();
        let registry = SkinRegistry::new(None, "1.0.0");
        for entry in registry.entries() {
            let original = registry.load(&entry.id).unwrap();
            let new_id = format!("renamed.{}", entry.id);
            let root = dir.path().join(&new_id);
            fs::create_dir_all(&root).unwrap();
            for path in original.files.list() {
                let dest = root.join(&path);
                fs::create_dir_all(dest.parent().unwrap()).unwrap();
                fs::write(dest, original.files.read(&path).unwrap()).unwrap();
            }
            let mut package = PackageManifest::read(&DirFiles::new(&root)).unwrap();
            package.meta.id = new_id;
            fs::write(
                root.join(PACKAGE_MANIFEST),
                toml::to_string_pretty(&package).unwrap(),
            )
            .unwrap();
            let mut expected = (*original.skin).clone();
            expected.meta.id = package.meta.id.clone();
            let loaded = crate::load(
                Arc::new(DirFiles::new(&root)),
                crate::SkinOrigin::Directory(root.clone()),
                &(),
                "1.0.0",
            )
            .unwrap();
            assert_eq!(*loaded.skin, expected, "{}", entry.id);
        }
    }

    #[test]
    fn wrapped_function_packages_import_without_execution_or_skin_entries() {
        use std::io::Write;
        let dir = tempfile::tempdir().unwrap();
        let archive = dir.path().join("wrapped.ntpkg");
        let mut zip = zip::ZipWriter::new(fs::File::create(&archive).unwrap());
        let metadata = "format=1\nschema=3\nid='example.function'\nversion='1.0.0'\ncapabilities=['lua']\n[lua]\nentry='main.lua'\n";
        for (path, bytes) in [
            ("wrapper/package.toml", metadata),
            ("wrapper/main.lua", "while true do end"),
        ] {
            zip.start_file(path, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(bytes.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
        let mut registry = SkinRegistry::new(Some(dir.path().join("installed")), "1.0.0");
        registry.install(&archive).unwrap();
        assert!(
            registry
                .packages()
                .iter()
                .any(|(p, _)| p.meta.id == "example.function")
        );
        assert!(registry.entry("example.function").is_none());
        assert_eq!(
            registry
                .package_files("example.function")
                .unwrap()
                .read("main.lua")
                .unwrap(),
            b"while true do end"
        );
    }

    #[test]
    fn archives_reject_case_collisions_and_windows_device_aliases() {
        use std::io::Write;
        let dir = tempfile::tempdir().unwrap();
        for names in [
            ["image.png", "IMAGE.PNG"],
            ["CON.txt", "normal.txt"],
            ["folder./a", "normal.txt"],
        ] {
            let archive = dir.path().join("bad.ntpkg");
            let mut zip = zip::ZipWriter::new(fs::File::create(&archive).unwrap());
            for name in names {
                zip.start_file(name, zip::write::SimpleFileOptions::default())
                    .unwrap();
                zip.write_all(b"data").unwrap();
            }
            zip.finish().unwrap();
            assert!(crate::ZipFiles::open(&archive).is_err());
        }
        for id in [".other.installing", "...", "nul", "con.example", "valid."] {
            assert!(!valid_id(id), "{id}");
        }
    }

    #[test]
    fn package_budgets_are_checked_before_reading_large_resource_payloads() {
        #[derive(Debug)]
        struct Oversized;
        impl SkinFiles for Oversized {
            fn read(&self, path: &str) -> Result<Vec<u8>, FileError> {
                assert_eq!(
                    path, PACKAGE_MANIFEST,
                    "oversized payload must never be read"
                );
                Ok(b"format=1\nschema=3\nid='large'\nversion='1.0.0'\ncapabilities=['resources']\n".to_vec())
            }
            fn file_len(&self, path: &str) -> Result<u64, FileError> {
                Ok(if path == PACKAGE_MANIFEST {
                    100
                } else {
                    crate::MAX_FILE_BYTES + 1
                })
            }
            fn list(&self) -> Vec<String> {
                vec![PACKAGE_MANIFEST.into(), "payload.bin".into()]
            }
        }
        assert!(
            SkinRegistry::new(None, "1.0.0")
                .resolve_package(Arc::new(Oversized))
                .is_err()
        );
    }

    #[test]
    fn unknown_manifest_keys_are_rejected() {
        let valid = "format=1\nschema=3\nid='x'\nversion='1.0.0'\ncapabilities=['resources']\n";
        assert!(PackageManifest::parse(valid).is_ok());
        for typo in [
            "licenced_to='Someone'",
            "capability=['lua']",
            "[dependency]\n'y'='1.0.0'",
        ] {
            let error = PackageManifest::parse(&format!("{valid}{typo}\n"))
                .unwrap_err()
                .to_string();
            assert!(error.contains("unknown key"), "{typo}: {error}");
        }
    }
    #[test]
    fn builtin_manifests_parse_strictly() {
        // Built-ins ship pre-parsed manifests, so check the authored bytes directly.
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("builtin");
        let mut count = 0;
        for dir in fs::read_dir(root).unwrap() {
            let path = dir.unwrap().path().join(PACKAGE_MANIFEST);
            if path.exists() {
                let text = fs::read_to_string(&path).unwrap();
                PackageManifest::parse(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
                count += 1;
            }
        }
        assert_eq!(count, SkinRegistry::new(None, "1.0.0").entries().len());
    }
    #[test]
    fn capabilities_must_match_content() {
        let dir = tempfile::tempdir().unwrap();
        let registry = SkinRegistry::new(Some(dir.path().into()), "1.0.0");
        let fails = |id: &str| registry.package_files(id).unwrap_err().to_string();
        put(
            dir.path(),
            "styleless",
            vec![PackageCapability::Skin],
            &[],
            None,
            None,
        );
        assert!(fails("styleless").contains("skin.toml"));
        put(
            dir.path(),
            "undeclared",
            vec![PackageCapability::Resources],
            &[],
            None,
            Some(""),
        );
        assert!(fails("undeclared").contains("skin.toml"));
        put(
            dir.path(),
            "empty",
            vec![PackageCapability::Resources],
            &[],
            None,
            None,
        );
        assert!(fails("empty").contains("resource files"));
        fs::write(dir.path().join("empty/note.txt"), "now shipped").unwrap();
        assert!(registry.package_files("empty").is_ok());
        fs::create_dir_all(dir.path().join("script")).unwrap();
        fs::write(
            dir.path().join("script").join(PACKAGE_MANIFEST),
            "format=1\nschema=3\nid='script'\nversion='1.0.0'\ncapabilities=['lua']\n[lua]\nentry='main.lua'\n",
        )
        .unwrap();
        assert!(fails("script").contains("entry"));
        fs::write(dir.path().join("script/main.lua"), "return {}").unwrap();
        assert!(registry.package_files("script").is_ok());
    }
    #[test]
    fn inherited_sounds_and_portrait_variants_keep_their_owner() {
        let dir = tempfile::tempdir().unwrap();
        put(
            dir.path(),
            "base",
            vec![PackageCapability::Skin],
            &[],
            None,
            Some(
                "[sounds]\nopen='open.wav'\nadvance='next.wav'\nse={ding='ding.wav'}\n\
                 [sounds.typing]\nfiles=['key.wav']\n\
                 [sounds.keys]\nfiles=['press.wav']\nenter='enter.wav'\nbackspace='back.wav'\n\
                 [dialogue.portrait]\nvariants={smile='smile.png'}\n",
            ),
        );
        let mut table: toml::Table =
            toml::from_str(&fs::read_to_string(dir.path().join("base/skin.toml")).unwrap())
                .unwrap();
        qualify_resources(&mut table, "base");
        let sounds = &table["sounds"];
        assert_eq!(sounds["open"].as_str(), Some("pkg:base/open.wav"));
        assert_eq!(sounds["advance"].as_str(), Some("pkg:base/next.wav"));
        assert_eq!(sounds["se"]["ding"].as_str(), Some("pkg:base/ding.wav"));
        assert_eq!(
            sounds["typing"]["files"][0].as_str(),
            Some("pkg:base/key.wav")
        );
        assert_eq!(
            sounds["keys"]["files"][0].as_str(),
            Some("pkg:base/press.wav")
        );
        assert_eq!(sounds["keys"]["enter"].as_str(), Some("pkg:base/enter.wav"));
        assert_eq!(
            sounds["keys"]["backspace"].as_str(),
            Some("pkg:base/back.wav")
        );
        assert_eq!(
            table["dialogue"]["portrait"]["variants"]["smile"].as_str(),
            Some("pkg:base/smile.png")
        );
    }

    #[test]
    fn standalone_template_package_validates_and_resolves_against_any_skin() {
        let dir = tempfile::tempdir().unwrap();
        let pkg_dir = dir.path().join("mini_player");
        fs::create_dir_all(&pkg_dir).unwrap();

        // Missing templates/*.vue must fail validate_content
        let pkg_toml = "\
format = 1
schema = 4
id = \"user.mini_player\"
version = \"1.0.0\"
capabilities = [\"template\"]
";
        fs::write(pkg_dir.join(PACKAGE_MANIFEST), pkg_toml).unwrap();
        let files = DirFiles::new(&pkg_dir);
        let manifest = PackageManifest::read(&files).unwrap();
        assert!(manifest.validate_content(&files).is_err());

        // Adding templates/user.mini_player.compact.vue makes it valid
        let sfc = r#"<script setup>
defineMeta({
  default_size: [320, 96],
  overscan: 4,
});
</script>
<template>
  <NanaCard id="card">
    <Text id="title" role="heading">{{ media.title }}</Text>
  </NanaCard>
</template>
"#;
        fs::create_dir_all(pkg_dir.join("templates")).unwrap();
        fs::write(pkg_dir.join("templates/user.mini_player.compact.vue"), sfc).unwrap();
        manifest.validate_content(&files).unwrap();
        let bundle = crate::load_templates_bundle(&files).unwrap();
        assert!(bundle.templates.contains_key("user.mini_player.compact"));

        // Resolves cleanly against any Schema 3 built-in skin using that skin's DesignSystem
        let registry = SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
        let parchment = registry.load("nanatype.parchment").unwrap().skin;
        let resolved = crate::resolve_template(
            "user.mini_player.compact",
            &parchment,
            Some(&bundle.templates),
        )
        .unwrap();
        assert!(!resolved.from_skin_override);
        assert_eq!(resolved.design_system.palette.accent, parchment.chrome.accent);

        // templates/*.vue without Template capability must fail validate_content
        let no_cap_dir = dir.path().join("no_cap");
        fs::create_dir_all(no_cap_dir.join("templates")).unwrap();
        fs::write(
            no_cap_dir.join(PACKAGE_MANIFEST),
            "format = 1\nschema = 4\nid = \"user.no_cap\"\nversion = \"1.0.0\"\ncapabilities = [\"resources\"]\n",
        )
        .unwrap();
        fs::write(no_cap_dir.join("note.txt"), "hi").unwrap();
        fs::write(no_cap_dir.join("templates/user.mini_player.compact.vue"), sfc).unwrap();
        let no_cap_files = DirFiles::new(&no_cap_dir);
        let no_cap_manifest = PackageManifest::read(&no_cap_files).unwrap();
        assert!(no_cap_manifest.validate_content(&no_cap_files).is_err());
    }

    #[test]
    fn lua_components_and_bindings_declarations_validate() {
        let valid = "\
format = 1
schema = 4
id = \"user.meter\"
version = \"1.0.0\"
capabilities = [\"lua\"]
[lua]
entry = \"main.lua\"
components = [\"meter\", \"mini_bar\"]
[lua.bindings]
bpm = \"number\"
\"state.label\" = \"string\"
items = \"list\"
";
        let manifest = PackageManifest::parse(valid).unwrap();
        let lua = manifest.lua.unwrap();
        assert_eq!(lua.components, vec!["meter", "mini_bar"]);
        assert_eq!(lua.bindings.get("items").map(String::as_str), Some("list"));

        let bad_kind = valid.replace("items = \"list\"", "items = \"bogus\"");
        assert!(PackageManifest::parse(&bad_kind).is_err());

        let bad_key = valid.replace("bpm = \"number\"", "\"Bad.Key\" = \"number\"");
        assert!(PackageManifest::parse(&bad_key).is_err());

        let dup_comp = valid.replace("[\"meter\", \"mini_bar\"]", "[\"meter\", \"meter\"]");
        assert!(PackageManifest::parse(&dup_comp).is_err());
    }
}
