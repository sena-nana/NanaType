//! Where the files shipped beside the executable are: the built-in skins and
//! their fonts are folders of the package, not part of the binary.

use std::path::{Component, Path, PathBuf};

/// The shipped folder `name`, the first of:
///
/// 1. the environment variable `env`, when set (and then nothing else);
/// 2. the packaged layout's runtime resources: `runtime/resources/<name>`
///    beside the executable, `Contents/Resources/<name>` in a macOS bundle;
/// 3. `source`, the source tree's folder, which only a development build
///    knows (see `build.rs`). If that absolute path was reused from another
///    checkout sharing the same target directory, the equivalent path under
///    the current working tree is tried as well.
///
/// `None` when that is not a folder.
pub fn locate(env: &str, name: &str, source: Option<&str>) -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os(env) {
        return Some(PathBuf::from(dir)).filter(|dir| dir.is_dir());
    }
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe()
        && let Some(bin) = exe.parent()
    {
        candidates.push(bin.join("runtime").join("resources").join(name));
        if let Some(contents) = bin.parent() {
            candidates.push(contents.join("Resources").join(name));
        }
    }
    let source = source.map(PathBuf::from);
    candidates.extend(source.clone());
    if let Some(relative) = source.as_deref().and_then(source_tree_relative)
        && let Ok(cwd) = std::env::current_dir()
    {
        candidates.extend(cwd.ancestors().take(5).map(|root| root.join(&relative)));
    }
    candidates.into_iter().find(|dir| dir.is_dir())
}

/// The source folder's path from the workspace's `crates` directory onward.
///
/// Build scripts embed an absolute path. Cargo target directories can be
/// reused by another checkout, leaving that absolute path elsewhere; the
/// relative tail still identifies the same source folder in this workspace.
fn source_tree_relative(path: &Path) -> Option<PathBuf> {
    let mut relative = PathBuf::new();
    let mut in_crates = false;
    for component in path.components() {
        if !in_crates {
            in_crates = component == Component::Normal("crates".as_ref());
            if in_crates {
                relative.push(component.as_os_str());
            }
            continue;
        }
        let Component::Normal(part) = component else {
            return None;
        };
        relative.push(part);
    }
    (in_crates && relative.components().count() > 1).then_some(relative)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_tree_path_is_relocatable_at_the_crates_directory() {
        assert_eq!(
            source_tree_relative(Path::new("/private/tmp/checkout/crates/skin/builtin")),
            Some(PathBuf::from("crates/skin/builtin"))
        );
        #[cfg(windows)]
        assert_eq!(
            source_tree_relative(Path::new(r"C:\checkout\crates\skin\fonts")),
            Some(PathBuf::from(r"crates\skin\fonts"))
        );
        assert_eq!(source_tree_relative(Path::new("relative/skin")), None);
    }
}
