use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_TMP_SEQ: AtomicU64 = AtomicU64::new(0);

fn sibling_part_path(path: &Path) -> PathBuf {
    let seq = NEXT_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    let mut name = path
        .file_name()
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| std::ffi::OsStr::new("nanatype"))
        .to_owned();
    name.push(format!(".{pid}.{seq}.part"));
    path.with_file_name(name)
}

/// Write atomically to `path` via a sibling `.part` temporary file produced by
/// `write_fn`, flushing to disk (`sync_all`) before renaming into place.
pub fn write_atomic_with<E>(
    path: &Path,
    write_fn: impl FnOnce(&mut std::fs::File) -> Result<(), E>,
    map_io: impl Fn(io::Error) -> E,
) -> Result<(), E> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent).map_err(&map_io)?;
    }

    let (tmp, mut file) = loop {
        let candidate = sibling_part_path(path);
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(file) => break (candidate, file),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(map_io(e)),
        }
    };

    let write_res = (|| -> Result<(), E> {
        write_fn(&mut file)?;
        file.sync_all().map_err(&map_io)?;
        Ok(())
    })();
    drop(file);

    if let Err(err) = write_res {
        let _ = fs::remove_file(&tmp);
        return Err(err);
    }

    rename_atomic_part(&tmp, path).map_err(map_io)
}

/// Atomically move a completed `.part` file into `path`, handling Windows
/// `AlreadyExists` replacement semantics and cleaning up `tmp` on error.
pub fn rename_atomic_part(tmp: &Path, path: &Path) -> io::Result<()> {
    match fs::rename(tmp, path) {
        Ok(()) => Ok(()),
        #[cfg(windows)]
        Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {
            if let Err(rm_err) = fs::remove_file(path) {
                let _ = fs::remove_file(tmp);
                return Err(rm_err);
            }
            if let Err(rename_err) = fs::rename(tmp, path) {
                let _ = fs::remove_file(tmp);
                return Err(rename_err);
            }
            Ok(())
        }
        Err(err) => {
            let _ = fs::remove_file(tmp);
            Err(err)
        }
    }
}

/// Write `bytes` atomically to `path` via a sibling `.part` temporary file,
/// flushing to disk (`sync_all`) before renaming into place.
pub fn write_atomic_to(path: &Path, bytes: &[u8]) -> io::Result<()> {
    write_atomic_with(path, |file| file.write_all(bytes), |e| e)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn write_atomic_to_creates_parents_overwrites_and_cleans_up() {
        let unique = format!(
            "nanatype-model-atomic-{}-{}",
            std::process::id(),
            NEXT_TMP_SEQ.fetch_add(1, Ordering::Relaxed)
        );
        let root = std::env::temp_dir().join(unique);
        let target = root.join("nested").join("data.bin");

        write_atomic_to(&target, b"first payload").unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"first payload");

        write_atomic_to(&target, b"second payload").unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"second payload");

        let leftovers: Vec<_> = fs::read_dir(target.parent().unwrap())
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.path().extension().is_some_and(|ext| ext == "part"))
            .collect();
        assert!(leftovers.is_empty());

        let _ = fs::remove_dir_all(&root);
    }
}
