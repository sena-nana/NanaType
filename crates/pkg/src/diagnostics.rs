//! Shared package and skin diagnostics, origin metadata, layered file reading,
//! and manifest TOML helpers.

use std::path::PathBuf;
use std::sync::Arc;

use toml::{Table, Value};

use crate::files::{FileError, SkinFiles};

pub const MANIFEST: &str = "skin.toml";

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
    pub fn error(field: impl Into<String>, message: impl Into<String>) -> Self {
        let field = field.into();
        let target = default_target(&field);
        Self {
            severity: Severity::Error,
            field,
            message: message.into(),
            target,
        }
    }

    pub fn warning(field: impl Into<String>, message: impl Into<String>) -> Self {
        let field = field.into();
        let target = default_target(&field);
        Self {
            severity: Severity::Warning,
            field,
            message: message.into(),
            target,
        }
    }

    pub fn with_target(mut self, target: DiagnosticTarget) -> Self {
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
    pub fn new(layers: Vec<Arc<dyn SkinFiles>>) -> Self {
        Self { layers }
    }

    fn try_layers<T>(
        &self,
        path: &str,
        f: impl Fn(&dyn SkinFiles, &str) -> Result<T, FileError>,
    ) -> Result<T, FileError> {
        if let Some((owner, relative)) = path
            .strip_prefix("pkg:")
            .and_then(|rest| rest.split_once('/'))
        {
            for layer in &self.layers {
                let package_id = layer
                    .cached_package_manifest()
                    .map(|manifest| manifest.meta.id.as_str())
                    .or_else(|| {
                        layer
                            .cached_skin_manifest()
                            .and_then(|table| table.get("meta"))
                            .and_then(toml::Value::as_table)
                            .and_then(|meta| meta.get("id"))
                            .and_then(toml::Value::as_str)
                    });
                if package_id == Some(owner) {
                    return f(&**layer, relative);
                }
            }
        }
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

pub fn read_skin_table(files: &dyn SkinFiles) -> Result<Table, SkinDiagnostic> {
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

pub fn read_package_meta(files: &dyn SkinFiles) -> Result<crate::Meta, SkinDiagnostic> {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::PackageManifest;
    use crate::files::MemoryFiles;

    #[derive(Debug)]
    struct NamedFiles {
        files: MemoryFiles,
        manifest: PackageManifest,
    }

    impl SkinFiles for NamedFiles {
        fn read(&self, path: &str) -> Result<Vec<u8>, FileError> {
            self.files.read(path)
        }

        fn list(&self) -> Vec<String> {
            self.files.list()
        }

        fn cached_package_manifest(&self) -> Option<&PackageManifest> {
            Some(&self.manifest)
        }
    }

    fn named(id: &str, files: &[(&'static str, &'static [u8])]) -> Arc<dyn SkinFiles> {
        let manifest = PackageManifest::parse(&format!(
            "format = 1\nschema = 6\nid = \"{id}\"\nversion = \"1.0.0\"\ncapabilities = [\"skin\"]\n"
        ))
        .unwrap();
        Arc::new(NamedFiles {
            files: MemoryFiles::new(files),
            manifest,
        })
    }

    #[test]
    fn layered_files_routes_package_qualified_resources_to_the_owning_layer() {
        let child = named("child", &[("images/same.png", b"child")]);
        let base = named(
            "base",
            &[
                ("images/same.png", b"base"),
                ("images/base.png", b"base-only"),
            ],
        );
        let layered = LayeredFiles::new(vec![child, base]);
        assert_eq!(layered.read("images/same.png").unwrap(), b"child");
        assert_eq!(layered.read("pkg:child/images/same.png").unwrap(), b"child");
        assert_eq!(layered.read("pkg:base/images/same.png").unwrap(), b"base");
        assert_eq!(
            layered.read("pkg:base/images/base.png").unwrap(),
            b"base-only"
        );
        assert!(layered.read("pkg:missing/images/base.png").is_err());
    }
}
