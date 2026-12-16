//! Bounded disk cache with atomic writes, `mtime` LRU cap eviction, and age pruning.

use std::collections::HashSet;
use std::fs::{self, OpenOptions};
use std::io;
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, SystemTime};

/// Bounded disk cache rooted at a single directory.
#[derive(Debug, Clone)]
pub struct DiskCache {
    root: PathBuf,
    max_bytes: u64,
    max_age: Option<Duration>,
}

impl DiskCache {
    /// Create a disk cache rooted at `root`, bounded to `max_bytes` total and
    /// optionally expiring entries whose `mtime` is older than `max_age`.
    pub fn new(root: PathBuf, max_bytes: u64, max_age: Option<Duration>) -> Self {
        Self {
            root,
            max_bytes,
            max_age,
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn max_bytes(&self) -> u64 {
        self.max_bytes
    }

    pub fn max_age(&self) -> Option<Duration> {
        self.max_age
    }

    /// Resolve a safe single-segment cache filename inside [`Self::root`].
    pub fn path_for(&self, key: &str) -> io::Result<PathBuf> {
        let p = Path::new(key);
        let mut components = p.components();
        match (components.next(), components.next()) {
            (Some(Component::Normal(name)), None)
                if !name.is_empty() && !key.contains('/') && !key.contains('\\') =>
            {
                Ok(self.root.join(name))
            }
            _ => Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("invalid cache key: {key}"),
            )),
        }
    }

    /// Read cached bytes for `key`, deleting and returning `Ok(None)` if
    /// expired, and updating `mtime` on cache hit for LRU ordering.
    pub fn get(&self, key: &str) -> io::Result<Option<Vec<u8>>> {
        let path = self.path_for(key)?;
        let meta = match fs::metadata(&path) {
            Ok(m) => m,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e),
        };
        if !meta.is_file() {
            return Ok(None);
        }
        let now = SystemTime::now();
        if let Some(max_age) = self.max_age
            && let Ok(mtime) = meta.modified()
            && now.duration_since(mtime).is_ok_and(|age| age > max_age)
        {
            let _ = fs::remove_file(&path);
            return Ok(None);
        }
        let bytes = match fs::read(&path) {
            Ok(b) => b,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e),
        };
        touch_mtime(&path, now);
        Ok(Some(bytes))
    }

    /// Atomically write `bytes` under `key`, then prune expired or over-budget entries.
    pub fn put(&self, key: &str, bytes: &[u8]) -> io::Result<PathBuf> {
        let path = self.path_for(key)?;
        if self.max_bytes > 0 && bytes.len() as u64 > self.max_bytes {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "cache entry exceeds max_bytes budget",
            ));
        }
        crate::fs::write_atomic_to(&path, bytes)?;
        let _ = self.prune_except(Some(key));
        Ok(path)
    }

    /// Remove a single cached entry if present.
    pub fn remove(&self, key: &str) -> io::Result<()> {
        let path = self.path_for(key)?;
        match fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e),
        }
    }

    /// Remove all regular files directly inside [`Self::root`].
    pub fn clear(&self) -> io::Result<()> {
        if !self.root.exists() {
            return Ok(());
        }
        for entry in fs::read_dir(&self.root)?.flatten() {
            let path = entry.path();
            if path.is_file() {
                let _ = fs::remove_file(path);
            }
        }
        Ok(())
    }

    /// Enforce `max_age` and `max_bytes` across cached files, evicting oldest
    /// `mtime` entries first. Returns surviving total byte count.
    pub fn prune(&self) -> io::Result<u64> {
        self.prune_except(None)
    }

    fn prune_except(&self, keep_name: Option<&str>) -> io::Result<u64> {
        if !self.root.exists() {
            return Ok(0);
        }
        let now = SystemTime::now();
        let mut live: Vec<(SystemTime, PathBuf, u64, bool)> = Vec::new();
        for entry in fs::read_dir(&self.root)?.flatten() {
            let path = entry.path();
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if !meta.is_file() {
                continue;
            }
            let name = entry.file_name();
            let name_str = name.to_string_lossy();
            let mtime = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            if name_str.ends_with(".part") || name_str.ends_with(".tmp") {
                if now
                    .duration_since(mtime)
                    .is_ok_and(|age| age > Duration::from_secs(300))
                {
                    let _ = fs::remove_file(&path);
                }
                continue;
            }
            let protected = keep_name.is_some_and(|k| k == name_str);
            if !protected
                && let Some(max_age) = self.max_age
                && now.duration_since(mtime).is_ok_and(|age| age > max_age)
            {
                let _ = fs::remove_file(&path);
                continue;
            }
            live.push((mtime, path, meta.len(), protected));
        }

        let mut total: u64 = live.iter().map(|(_, _, len, _)| *len).sum();
        if self.max_bytes == 0 || total <= self.max_bytes {
            return Ok(total);
        }

        live.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        for (_, path, len, protected) in &live {
            if total <= self.max_bytes {
                break;
            }
            if !protected && fs::remove_file(path).is_ok() {
                total = total.saturating_sub(*len);
            }
        }
        Ok(total)
    }

    /// Enforce `max_bytes` across top-level entry subdirectories in [`Self::root`],
    /// preserving any directory name present in `protected`. Evicts oldest `mtime`
    /// directories first and returns the surviving total bytes.
    pub fn prune_dirs_protected(&self, protected: &HashSet<String>) -> io::Result<u64> {
        if !self.root.exists() {
            return Ok(0);
        }
        let mut dirs: Vec<(PathBuf, String, u64, SystemTime)> = Vec::new();
        for entry in fs::read_dir(&self.root)?.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            let bytes = dir_size(&path);
            let mtime = entry
                .metadata()
                .and_then(|m| m.modified())
                .unwrap_or(SystemTime::UNIX_EPOCH);
            dirs.push((path, name, bytes, mtime));
        }
        let mut total: u64 = dirs.iter().map(|d| d.2).sum();
        if self.max_bytes == 0 || total <= self.max_bytes {
            return Ok(total);
        }
        dirs.sort_by(|a, b| a.3.cmp(&b.3).then_with(|| a.1.cmp(&b.1)));
        for (path, name, bytes, _) in dirs {
            if total <= self.max_bytes {
                break;
            }
            if !protected.contains(&name) && fs::remove_dir_all(path).is_ok() {
                total = total.saturating_sub(bytes);
            }
        }
        Ok(total)
    }
}

fn touch_mtime(path: &Path, now: SystemTime) {
    if let Ok(file) = OpenOptions::new().write(true).open(path) {
        let _ = file.set_modified(now);
    }
}

fn dir_size(dir: &Path) -> u64 {
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    entries
        .flatten()
        .map(|entry| {
            let path = entry.path();
            if path.is_dir() {
                dir_size(&path)
            } else {
                entry.metadata().map_or(0, |m| m.len())
            }
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set_mtime(path: &Path, secs_ago: u64) {
        let t = SystemTime::now() - Duration::from_secs(secs_ago);
        OpenOptions::new()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(t)
            .unwrap();
    }

    #[test]
    fn put_and_get_round_trip_and_rejects_traversal() {
        let dir = tempfile::tempdir().unwrap();
        let cache = DiskCache::new(dir.path().to_path_buf(), 1024, None);
        assert!(cache.get("missing.bin").unwrap().is_none());
        assert!(cache.put("../escape.bin", b"bad").is_err());
        assert!(cache.put("sub/nested.bin", b"bad").is_err());

        let path = cache.put("item.bin", b"hello cache").unwrap();
        assert_eq!(path, dir.path().join("item.bin"));
        assert_eq!(cache.get("item.bin").unwrap().unwrap(), b"hello cache");

        cache.remove("item.bin").unwrap();
        assert!(cache.get("item.bin").unwrap().is_none());
    }

    #[test]
    fn expires_entries_past_max_age() {
        let dir = tempfile::tempdir().unwrap();
        let cache = DiskCache::new(
            dir.path().to_path_buf(),
            4096,
            Some(Duration::from_secs(60)),
        );
        let p = cache.put("stale.json", b"{}").unwrap();
        set_mtime(&p, 120);
        assert!(cache.get("stale.json").unwrap().is_none());
        assert!(!p.exists());
    }

    #[test]
    fn lru_evicts_oldest_mtime_beyond_max_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let cache = DiskCache::new(dir.path().to_path_buf(), 10, None);
        let a = cache.put("a.bin", b"aaaa").unwrap();
        set_mtime(&a, 100);
        let b = cache.put("b.bin", b"bbbb").unwrap();
        set_mtime(&b, 50);

        // Reading `a.bin` refreshes its mtime, so `b.bin` becomes the oldest entry.
        assert_eq!(cache.get("a.bin").unwrap().unwrap(), b"aaaa");
        let _c = cache.put("c.bin", b"cccc").unwrap();

        assert!(dir.path().join("a.bin").exists());
        assert!(!dir.path().join("b.bin").exists());
        assert!(dir.path().join("c.bin").exists());
    }

    #[test]
    fn prune_dirs_protected_keeps_pinned_dirs() {
        let dir = tempfile::tempdir().unwrap();
        let cache = DiskCache::new(dir.path().to_path_buf(), 6, None);
        let d1 = dir.path().join("pinned");
        let d2 = dir.path().join("evict");
        fs::create_dir_all(&d1).unwrap();
        fs::create_dir_all(&d2).unwrap();
        fs::write(d1.join("f"), b"12345").unwrap();
        fs::write(d2.join("f"), b"67890").unwrap();
        let mut protected = HashSet::new();
        protected.insert("pinned".to_owned());

        let remaining = cache.prune_dirs_protected(&protected).unwrap();
        assert_eq!(remaining, 5);
        assert!(d1.exists());
        assert!(!d2.exists());
    }
}
