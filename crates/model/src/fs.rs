//! Legacy forwarding shim to [`nanatype_platform::fs`] retained until
//! unmigrated theme callers switch directly to `nanatype_platform::fs`.

use std::io;
use std::path::Path;

/// Forwarding wrapper around [`nanatype_platform::fs::write_atomic_with`].
pub fn write_atomic_with<E>(
    path: &Path,
    write_fn: impl FnOnce(&mut std::fs::File) -> Result<(), E>,
    map_io: impl Fn(io::Error) -> E,
) -> Result<(), E> {
    nanatype_platform::fs::write_atomic_with(path, write_fn, map_io)
}

/// Forwarding wrapper around [`nanatype_platform::fs::rename_atomic_part`].
pub fn rename_atomic_part(tmp: &Path, path: &Path) -> io::Result<()> {
    nanatype_platform::fs::rename_atomic_part(tmp, path)
}

/// Forwarding wrapper around [`nanatype_platform::fs::write_atomic_to`].
pub fn write_atomic_to(path: &Path, bytes: &[u8]) -> io::Result<()> {
    nanatype_platform::fs::write_atomic_to(path, bytes)
}
