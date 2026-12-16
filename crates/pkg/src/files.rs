//! Where a skin's files come from: memory, a folder, or a `.ntpkg` zip.

use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::sync::{Mutex, OnceLock};

/// Largest single file a skin may carry.
pub const MAX_FILE_BYTES: u64 = 64 * 1024 * 1024;
/// Largest total unpacked size of a skin.
pub const MAX_PACKAGE_BYTES: u64 = 256 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileError {
    /// Absolute, `..`, drive-prefixed or otherwise escaping path.
    UnsafePath(String),
    Missing(String),
    TooLarge {
        path: String,
        bytes: u64,
    },
    Io(String),
}

impl std::fmt::Display for FileError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnsafePath(p) => write!(f, "unsafe path `{p}`"),
            Self::Missing(p) => write!(f, "missing file `{p}`"),
            Self::TooLarge { path, bytes } => write!(f, "`{path}` is too large ({bytes} bytes)"),
            Self::Io(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for FileError {}

/// Normalize a manifest path: forward slashes, no leading `./`, and never
/// leaving the skin root.
pub fn clean_path(path: &str) -> Result<String, FileError> {
    let unsafe_path = || FileError::UnsafePath(path.to_owned());
    let normalized = path.replace('\\', "/");
    if normalized.is_empty()
        || normalized.len() > 1024
        || normalized.starts_with('/')
        || normalized.contains(':')
    {
        return Err(unsafe_path());
    }
    let mut parts = Vec::new();
    for component in Path::new(&normalized).components() {
        match component {
            Component::Normal(part) => {
                let part = part.to_str().ok_or_else(unsafe_path)?;
                let stem = part.split('.').next().unwrap_or("").to_ascii_uppercase();
                let device = matches!(
                    stem.as_str(),
                    "CON"
                        | "PRN"
                        | "AUX"
                        | "NUL"
                        | "CONIN$"
                        | "CONOUT$"
                        | "CLOCK$"
                        | "COM¹"
                        | "COM²"
                        | "COM³"
                        | "LPT¹"
                        | "LPT²"
                        | "LPT³"
                ) || (stem.len() == 4
                    && (stem.starts_with("COM") || stem.starts_with("LPT"))
                    && matches!(stem.as_bytes()[3], b'1'..=b'9'));
                if device
                    || part.ends_with(['.', ' '])
                    || part
                        .chars()
                        .any(|c| c.is_control() || matches!(c, '<' | '>' | '"' | '|' | '?' | '*'))
                {
                    return Err(unsafe_path());
                }
                parts.push(part);
            }
            Component::CurDir => {}
            _ => return Err(unsafe_path()),
        }
    }
    if parts.is_empty() {
        return Err(unsafe_path());
    }
    if parts.len() > 32 {
        return Err(unsafe_path());
    }
    Ok(parts.join("/"))
}

pub fn bundled_path(path: &str) -> Result<String, FileError> {
    if let Some(rest) = path.strip_prefix("pkg:") {
        let (id, path) = rest
            .split_once('/')
            .ok_or_else(|| FileError::UnsafePath(path.into()))?;
        clean_path(&format!("dependencies/{id}/{path}"))
    } else {
        clean_path(path)
    }
}

/// Read-only access to a skin's files by cleaned relative path.
pub trait SkinFiles: Send + Sync + std::fmt::Debug {
    /// Immutable sources may supply parsed data; mutable sources are read anew.
    fn cached_skin_manifest(&self) -> Option<&toml::Table> {
        None
    }
    fn cached_package_manifest(&self) -> Option<&crate::PackageManifest> {
        None
    }
    fn read(&self, path: &str) -> Result<Vec<u8>, FileError>;
    fn file_len(&self, path: &str) -> Result<u64, FileError> {
        self.read(path).map(|b| b.len() as u64)
    }
    fn exists(&self, path: &str) -> bool {
        self.read(path).is_ok()
    }
    fn hash_file(&self, path: &str) -> Result<[u8; 32], FileError> {
        Ok(*blake3::hash(&self.read(path)?).as_bytes())
    }
    /// A real directory on disk when there is one (for hot reload and "open folder").
    fn root(&self) -> Option<&Path> {
        None
    }
    /// All mutable layers contributing resources to this skin.
    fn watch_roots(&self) -> Vec<PathBuf> {
        self.root().map(Path::to_path_buf).into_iter().collect()
    }
    fn list(&self) -> Vec<String>;
}

#[derive(Debug, Default)]
pub struct MemoryFiles {
    files: BTreeMap<String, &'static [u8]>,
}

impl MemoryFiles {
    pub fn new(files: &[(&'static str, &'static [u8])]) -> Self {
        Self {
            files: files.iter().map(|(p, b)| ((*p).to_owned(), *b)).collect(),
        }
    }
}

impl SkinFiles for MemoryFiles {
    fn file_len(&self, path: &str) -> Result<u64, FileError> {
        let path = clean_path(path)?;
        self.files
            .get(&path)
            .map(|b| b.len() as u64)
            .ok_or(FileError::Missing(path))
    }
    fn exists(&self, path: &str) -> bool {
        clean_path(path).is_ok_and(|p| self.files.contains_key(&p))
    }
    fn hash_file(&self, path: &str) -> Result<[u8; 32], FileError> {
        let path = clean_path(path)?;
        let bytes = self.files.get(&path).ok_or(FileError::Missing(path))?;
        Ok(*blake3::hash(bytes).as_bytes())
    }
    fn read(&self, path: &str) -> Result<Vec<u8>, FileError> {
        let path = clean_path(path)?;
        self.files
            .get(&path)
            .map(|b| b.to_vec())
            .ok_or(FileError::Missing(path))
    }

    fn list(&self) -> Vec<String> {
        self.files.keys().cloned().collect()
    }
}

#[derive(Debug)]
pub struct DirFiles {
    root: PathBuf,
    canonical_root: OnceLock<PathBuf>,
}

impl DirFiles {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            canonical_root: OnceLock::new(),
        }
    }

    fn resolve_path(&self, path: &str) -> Result<(String, PathBuf), FileError> {
        let path = clean_path(path)?;
        let root = if let Some(root) = self.canonical_root.get() {
            root
        } else {
            let root =
                fs::canonicalize(&self.root).map_err(|_| FileError::Missing(path.clone()))?;
            let _ = self.canonical_root.set(root);
            self.canonical_root
                .get()
                .expect("canonical_root initialized")
        };
        let full =
            fs::canonicalize(root.join(&path)).map_err(|_| FileError::Missing(path.clone()))?;
        if !full.starts_with(root) {
            return Err(FileError::UnsafePath(path));
        }
        Ok((path, full))
    }
}

impl SkinFiles for DirFiles {
    fn file_len(&self, path: &str) -> Result<u64, FileError> {
        let (_, full) = self.resolve_path(path)?;
        fs::metadata(full)
            .map(|m| m.len())
            .map_err(|e| FileError::Io(e.to_string()))
    }
    fn exists(&self, path: &str) -> bool {
        self.resolve_path(path)
            .is_ok_and(|(_, full)| full.is_file())
    }
    fn read(&self, path: &str) -> Result<Vec<u8>, FileError> {
        let (path, full) = self.resolve_path(path)?;
        let meta = fs::metadata(&full).map_err(|_| FileError::Missing(path.clone()))?;
        if meta.len() > MAX_FILE_BYTES {
            return Err(FileError::TooLarge {
                path,
                bytes: meta.len(),
            });
        }
        fs::read(&full).map_err(|e| FileError::Io(e.to_string()))
    }

    fn root(&self) -> Option<&Path> {
        Some(&self.root)
    }

    fn list(&self) -> Vec<String> {
        fn walk(dir: &Path, prefix: &str, out: &mut Vec<String>) {
            let Ok(entries) = fs::read_dir(dir) else {
                return;
            };
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                let rel = if prefix.is_empty() {
                    name.clone()
                } else {
                    format!("{prefix}/{name}")
                };
                match entry.file_type() {
                    Ok(t) if t.is_dir() => walk(&entry.path(), &rel, out),
                    Ok(t) if t.is_file() => out.push(rel),
                    _ => {}
                }
            }
        }
        let mut out = Vec::new();
        walk(&self.root, "", &mut out);
        out.sort();
        out
    }
}

/// A `.ntpkg` archive read in place (preview before installing).
#[derive(Debug)]
pub struct ZipFiles {
    archive: Mutex<zip::ZipArchive<fs::File>>,
    /// Clean relative path -> (archive entry name, declared size).
    entries: BTreeMap<String, (String, u64)>,
}

impl ZipFiles {
    pub fn open(path: &Path) -> Result<Self, FileError> {
        let file = fs::File::open(path).map_err(|e| FileError::Io(e.to_string()))?;
        let bytes = file
            .metadata()
            .map_err(|e| FileError::Io(e.to_string()))?
            .len();
        if bytes > MAX_PACKAGE_BYTES {
            return Err(FileError::TooLarge {
                path: path.display().to_string(),
                bytes,
            });
        }
        let mut archive = zip::ZipArchive::new(file).map_err(|e| FileError::Io(e.to_string()))?;
        if archive.len() > 4096 {
            return Err(FileError::Io("package exceeds 4096 entries".into()));
        }
        let mut total = 0u64;
        let mut names = Vec::new();
        let mut unique = std::collections::BTreeSet::new();
        for i in 0..archive.len() {
            let entry = archive
                .by_index_raw(i)
                .map_err(|e| FileError::Io(e.to_string()))?;
            // An entry whose name does not decode is refused, not guessed at.
            let raw = entry
                .name()
                .map_err(|e| FileError::UnsafePath(e.to_string()))?
                .into_owned();
            if entry.enclosed_name().is_none() {
                return Err(FileError::UnsafePath(raw));
            }
            let name = raw.replace('\\', "/");
            let clean = clean_path(name.trim_end_matches('/'))?;
            if !unique.insert(clean.to_lowercase()) {
                return Err(FileError::UnsafePath(format!(
                    "duplicate/case-colliding archive entry {name}"
                )));
            }
            if entry.size() > MAX_FILE_BYTES {
                return Err(FileError::TooLarge {
                    path: raw,
                    bytes: entry.size(),
                });
            }
            total += entry.size();
            names.push((raw, name, entry.size()));
        }
        if total > MAX_PACKAGE_BYTES {
            return Err(FileError::TooLarge {
                path: path.display().to_string(),
                bytes: total,
            });
        }
        let prefix = if names.iter().any(|(_, n, _)| n == crate::PACKAGE_MANIFEST) {
            String::new()
        } else {
            names
                .iter()
                .find_map(|(_, n, _)| {
                    n.strip_suffix(crate::PACKAGE_MANIFEST)
                        .filter(|p| p.matches('/').count() == 1)
                })
                .unwrap_or_default()
                .to_owned()
        };
        let mut entries = BTreeMap::new();
        for (raw, norm, size) in names {
            if let Some(rel) = norm.strip_prefix(&prefix)
                && !rel.ends_with('/')
                && !rel.is_empty()
                && let Ok(clean) = clean_path(rel)
            {
                entries.insert(clean, (raw, size));
            }
        }
        Ok(Self {
            archive: Mutex::new(archive),
            entries,
        })
    }
}

impl SkinFiles for ZipFiles {
    fn file_len(&self, path: &str) -> Result<u64, FileError> {
        let path = clean_path(path)?;
        self.entries
            .get(&path)
            .map(|(_, size)| *size)
            .ok_or(FileError::Missing(path))
    }
    fn exists(&self, path: &str) -> bool {
        clean_path(path).is_ok_and(|p| self.entries.contains_key(&p))
    }
    fn read(&self, path: &str) -> Result<Vec<u8>, FileError> {
        let path = clean_path(path)?;
        let raw_name = self
            .entries
            .get(&path)
            .map(|(raw, _)| raw.as_str())
            .ok_or_else(|| FileError::Missing(path.clone()))?;
        let mut archive = self.archive.lock().expect("zip lock");
        let mut entry = archive
            .by_name(raw_name)
            .map_err(|_| FileError::Missing(path.clone()))?;
        // `open` budgeted the declared sizes, and the decoder does not enforce
        // them: an entry inflating past its declaration would let an archive
        // under the package budget write far more than it to disk.
        let declared = entry.size();
        let mut out = Vec::with_capacity(declared as usize);
        entry
            .by_ref()
            .take(declared.min(MAX_FILE_BYTES) + 1)
            .read_to_end(&mut out)
            .map_err(|e| FileError::Io(e.to_string()))?;
        if out.len() as u64 > MAX_FILE_BYTES {
            return Err(FileError::TooLarge {
                path,
                bytes: out.len() as u64,
            });
        }
        if out.len() as u64 != declared {
            return Err(FileError::Io(format!(
                "{path}: archive entry size does not match its declaration"
            )));
        }
        Ok(out)
    }

    fn list(&self) -> Vec<String> {
        self.entries.keys().cloned().collect()
    }
}
