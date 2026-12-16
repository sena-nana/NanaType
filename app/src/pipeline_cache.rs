//! The GPU device's shader and pipeline cache, kept in the cache folder
//! between runs so a warm start skips most shader compilation (DXC on DX12,
//! the driver's pipeline compiler on Vulkan).
//!
//! NanaUI decides when to load and save and checks what it reads back (a
//! file from another adapter, backend or build is refused and the device
//! compiles as usual), so this store only moves bytes. Nothing here is worth
//! reporting: a missing or unwritable file costs one slower start.

use std::fs;
use std::path::PathBuf;

use nana_ui::{PipelineCacheKey, PipelineCacheStore};

/// One file per [`PipelineCacheKey::file_stem`] in `dir`.
pub struct DiskPipelineCache {
    dir: PathBuf,
}

impl DiskPipelineCache {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    fn path(&self, stem: &str) -> PathBuf {
        self.dir.join(format!("{stem}.bin"))
    }

    fn read(&self, stem: &str) -> Option<Vec<u8>> {
        fs::read(self.path(stem))
            .ok()
            .filter(|bytes| !bytes.is_empty())
    }

    fn write(&self, stem: &str, bytes: &[u8]) -> std::io::Result<()> {
        nanatype_platform::fs::write_atomic_to(&self.path(stem), bytes)
    }
}

impl PipelineCacheStore for DiskPipelineCache {
    fn load(&self, key: &PipelineCacheKey) -> Option<Vec<u8>> {
        self.read(key.file_stem())
    }

    fn save(&self, key: &PipelineCacheKey, bytes: &[u8]) {
        let _ = self.write(key.file_stem(), bytes);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_bytes_load_back_per_stem() {
        let dir = tempfile::tempdir().unwrap();
        let store = DiskPipelineCache::new(dir.path().join("gpu"));
        assert_eq!(store.read("dx12"), None);

        store.write("dx12", b"first").unwrap();
        store.write("vulkan-10de-2684", b"other").unwrap();
        store.write("dx12", b"second").unwrap();

        assert_eq!(store.read("dx12").as_deref(), Some(&b"second"[..]));
        assert_eq!(
            store.read("vulkan-10de-2684").as_deref(),
            Some(&b"other"[..])
        );
        let leftovers: Vec<_> = fs::read_dir(dir.path().join("gpu"))
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.path().extension().is_some_and(|x| x == "tmp"))
            .collect();
        assert!(leftovers.is_empty());
    }

    #[test]
    fn an_empty_file_counts_as_nothing_saved() {
        let dir = tempfile::tempdir().unwrap();
        let store = DiskPipelineCache::new(dir.path().to_path_buf());
        fs::write(store.path("dx12"), b"").unwrap();
        assert_eq!(store.read("dx12"), None);
    }
}
