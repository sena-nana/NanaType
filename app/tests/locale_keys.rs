//! Every message is looked up somewhere: removed UI leaves no dead strings
//! for translators to maintain.
use std::path::Path;

/// Keys built at runtime (`format!("skins-tag-{tag}")`).
const DYNAMIC_PREFIXES: &[&str] = &["skins-tag-"];

/// Settings rows look up `{key}-hint` for their label key (`hint_key`).
fn referenced(code: &str, key: &str) -> bool {
    code.contains(&format!("\"{key}\""))
        || key
            .strip_suffix("-hint")
            .is_some_and(|base| code.contains(&format!("\"{base}\"")))
}

fn sources(dir: &Path, out: &mut String) {
    if !dir.exists() {
        return;
    }
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            sources(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push_str(&std::fs::read_to_string(&path).unwrap());
        }
    }
}

fn root() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn code(dirs: &[&str]) -> String {
    let mut code = String::new();
    for dir in dirs {
        sources(&root().join(dir), &mut code);
    }
    code
}

/// NanaType's own code: the app and the crates only it links.
fn app_code() -> String {
    let mut dirs = vec!["app/src".to_owned()];
    for entry in std::fs::read_dir(root().join("crates")).unwrap().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        // Only crate folders: Finder leaves `.DS_Store` files beside them.
        if entry.path().is_dir() {
            dirs.push(format!("crates/{name}"));
        }
    }
    code(&dirs.iter().map(String::as_str).collect::<Vec<_>>())
}

/// The keys of the English locale file (`app/locales/en-US.ftl`).
fn keys() -> Vec<String> {
    let path = root().join("app/locales/en-US.ftl");
    if !path.exists() {
        return Vec::new();
    }
    let ftl = std::fs::read_to_string(path).unwrap();
    ftl.lines()
        .filter_map(|line| line.split_once(" = ").map(|(k, _)| k.trim()))
        .filter(|k| !k.is_empty() && !k.starts_with('#') && !k.starts_with(' '))
        .map(str::to_owned)
        .collect()
}

fn unused(keys: &[String], code: &str) -> Vec<String> {
    keys.iter()
        .filter(|k| !DYNAMIC_PREFIXES.iter().any(|p| k.starts_with(p)))
        .filter(|k| !referenced(code, k))
        .cloned()
        .collect()
}

#[test]
fn every_locale_key_is_referenced_by_the_app() {
    let app = app_code();
    assert_eq!(
        unused(&keys(), &app),
        Vec::<String>::new(),
        "unused locale keys"
    );
}
