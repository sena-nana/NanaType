//! Path normalization utilities across host platforms.

use std::path::{Path, PathBuf};

/// Strip Win32 extended-length verbatim prefixes (`\\?\` and `\\?\UNC\`) so
/// canonical paths remain usable by UI URL builders and shell integrations.
pub fn strip_win32_verbatim(path: &Path) -> PathBuf {
    strip_win32_verbatim_inner(path, cfg!(windows))
}

fn strip_win32_verbatim_inner(path: &Path, enabled: bool) -> PathBuf {
    if !enabled {
        return path.to_path_buf();
    }
    let spelling = path.to_string_lossy();
    if let Some(unc) = spelling.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{unc}"))
    } else if let Some(rest) = spelling.strip_prefix(r"\\?\") {
        PathBuf::from(rest)
    } else {
        path.to_path_buf()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_verbatim_drive_and_unc_prefixes_when_enabled() {
        assert_eq!(
            strip_win32_verbatim_inner(Path::new(r"\\?\C:\Users\demo\file.png"), true),
            PathBuf::from(r"C:\Users\demo\file.png")
        );
        assert_eq!(
            strip_win32_verbatim_inner(Path::new(r"\\?\UNC\server\share\file.png"), true),
            PathBuf::from(r"\\server\share\file.png")
        );
        assert_eq!(
            strip_win32_verbatim_inner(Path::new(r"C:\Users\demo\file.png"), true),
            PathBuf::from(r"C:\Users\demo\file.png")
        );
        assert_eq!(
            strip_win32_verbatim_inner(Path::new(r"\\?\C:\Users\demo\file.png"), false),
            PathBuf::from(r"\\?\C:\Users\demo\file.png")
        );
    }
}
