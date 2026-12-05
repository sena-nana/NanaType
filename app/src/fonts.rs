//! The font families the font pickers offer: the built-in ones, every
//! installed family (system-wide and per-user, read the way the text engine
//! reads them) and the files imported into NanaType's own font folder.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use nana_text::font::{FaceDescriptor, FontSystem};

/// The file types a font import accepts.
pub const EXTENSIONS: [&str; 4] = ["ttf", "otf", "ttc", "otc"];

/// A family name and the other (localized) names it also answers to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Family {
    /// The name a profile or rich text stores: English when the font has one.
    pub name: String,
    /// The family's other names, such as its Chinese or Japanese one.
    pub aliases: Vec<String>,
}

impl Family {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            aliases: Vec::new(),
        }
    }

    /// The first other name, shown beside the family's own.
    pub fn hint(&self) -> Option<&str> {
        self.aliases.first().map(String::as_str)
    }

    /// Whether any of the family's names contains `query`, ignoring case.
    /// A blank query matches every family.
    pub fn matches(&self, query: &str) -> bool {
        let query = query.trim().to_lowercase();
        query.is_empty()
            || std::iter::once(&self.name)
                .chain(&self.aliases)
                .any(|n| n.to_lowercase().contains(&query))
    }
}

/// Families keyed by lowercase name, so a family two faces (or two sources)
/// name differently in case is offered once, with every alias either gives.
#[derive(Default)]
struct Families(BTreeMap<String, Family>);

impl Families {
    /// One face's names: its own first, then its localized ones.
    fn add(&mut self, names: &[impl AsRef<str>]) {
        let Some((first, rest)) = names.split_first() else {
            return;
        };
        let first = first.as_ref().trim();
        // Hidden platform UI families (macOS `.SF…`) and nameless faces.
        if first.is_empty() || first.starts_with('.') {
            return;
        }
        let family = self
            .0
            .entry(first.to_lowercase())
            .or_insert_with(|| Family::new(first));
        for alias in rest.iter().map(|a| a.as_ref().trim()) {
            let known = alias.is_empty()
                || alias.eq_ignore_ascii_case(&family.name)
                || family.aliases.iter().any(|a| a.eq_ignore_ascii_case(alias));
            if !known {
                family.aliases.push(alias.to_owned());
            }
        }
    }

    fn extend(&mut self, families: &[Family]) {
        for f in families {
            let mut names = vec![f.name.as_str()];
            names.extend(f.aliases.iter().map(String::as_str));
            self.add(&names);
        }
    }

    fn into_vec(self) -> Vec<Family> {
        self.0.into_values().collect()
    }
}

fn faces_of(fonts: &FontSystem) -> Vec<Family> {
    let mut families = Families::default();
    for id in fonts.faces() {
        if let Some(face) = fonts.describe(id) {
            families.add(&face.families);
        }
    }
    families.into_vec()
}

/// Every installed family, system-wide and per-user. Scans the font folders,
/// so the app runs it off the UI thread at startup. Empty under test, so
/// views stay the same on every machine.
pub fn scan_installed() -> Vec<Family> {
    if cfg!(test) {
        return Vec::new();
    }
    let mut fonts = FontSystem::hermetic();
    fonts.load_system_fonts();
    faces_of(&fonts)
}

/// The families NanaType ships.
fn builtin() -> Vec<Family> {
    nanatype_theme::BuiltinFonts::shipped()
        .fonts()
        .iter()
        .filter_map(|f| f.family())
        .map(Family::new)
        .collect()
}

/// What a picker offers: the built-in, `installed` and `imported` families,
/// each once, by name.
pub fn catalog(installed: &[Family], imported: &[Family]) -> Vec<Family> {
    let mut families = Families::default();
    families.extend(&builtin());
    families.extend(installed);
    families.extend(imported);
    families.into_vec()
}

/// The families of each face in the font file at `path`.
pub fn families_in(path: &Path) -> Result<Vec<Family>, String> {
    let mut fonts = FontSystem::hermetic();
    fonts
        .register_file(path, &FaceDescriptor::default())
        .map_err(|e| format!("{e:?}"))?;
    let families = faces_of(&fonts);
    if families.is_empty() {
        return Err("no font family".into());
    }
    Ok(families)
}

/// Where imported fonts are kept, under NanaType's data folder.
pub fn dir(data: &Path) -> PathBuf {
    data.join("fonts")
}

/// Whether `path` names a font file by its extension.
pub fn is_font_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| EXTENSIONS.iter().any(|x| x.eq_ignore_ascii_case(e)))
}

/// The font files in `dir`, sorted; none when it does not exist yet.
pub fn files(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.is_file() && is_font_file(p))
        .collect();
    files.sort();
    files
}

/// Copy `src` into `dir` under its own name, or the name with `-2`, `-3`…
/// when another file has it. A file already there with the same bytes is
/// reused, so importing a font twice keeps one copy. Returns the copy's path
/// and whether this call created it.
pub fn copy_in(dir: &Path, src: &Path) -> io::Result<(PathBuf, bool)> {
    std::fs::create_dir_all(dir)?;
    let same_dir = match (
        src.parent().map(std::fs::canonicalize),
        std::fs::canonicalize(dir),
    ) {
        (Some(Ok(a)), Ok(b)) => a == b,
        _ => false,
    };
    if same_dir {
        return Ok((src.to_path_buf(), false));
    }
    let bytes: Arc<[u8]> = std::fs::read(src)?.into();
    let stem = src
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("font");
    let ext = src.extension().and_then(|e| e.to_str()).unwrap_or("ttf");
    for n in 1..1000 {
        let name = if n == 1 {
            format!("{stem}.{ext}")
        } else {
            format!("{stem}-{n}.{ext}")
        };
        let to = dir.join(name);
        match std::fs::read(&to) {
            Ok(there) if *there == *bytes => return Ok((to, false)),
            Ok(_) => continue,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                std::fs::write(&to, &bytes)?;
                return Ok((to, true));
            }
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "too many fonts with this name",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn families_merge_by_name_and_keep_their_aliases() {
        let mut f = Families::default();
        f.add(&["Microsoft YaHei", "微软雅黑"]);
        f.add(&["microsoft yahei", "Microsoft YaHei", "微软雅黑"]);
        f.add(&[".SFNS"]);
        f.add(&[""]);
        f.add(&["Arial"]);
        let all = f.into_vec();
        assert_eq!(
            all,
            vec![
                Family::new("Arial"),
                Family {
                    name: "Microsoft YaHei".into(),
                    aliases: vec!["微软雅黑".into()],
                },
            ]
        );
    }

    #[test]
    fn a_query_matches_any_name_ignoring_case() {
        let f = Family {
            name: "Microsoft YaHei".into(),
            aliases: vec!["微软雅黑".into()],
        };
        assert!(f.matches(""));
        assert!(f.matches("  yahei "));
        assert!(f.matches("雅黑"));
        assert!(!f.matches("SimSun"));
        assert_eq!(f.hint(), Some("微软雅黑"));
    }

    #[test]
    fn the_catalog_offers_the_built_in_and_imported_families_once() {
        let imported = [Family::new("My Hand"), Family::new("my hand")];
        let all = catalog(&[], &imported);
        assert_eq!(
            all.iter()
                .filter(|f| f.name.eq_ignore_ascii_case("my hand"))
                .count(),
            1
        );
        for b in builtin() {
            assert!(all.iter().any(|f| f.name.eq_ignore_ascii_case(&b.name)));
        }
    }

    #[test]
    fn copying_in_keeps_one_copy_of_a_file_and_renames_another() {
        let root = std::env::temp_dir().join(format!("nanatype-fonts-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let src = root.join("src");
        let dir = root.join("fonts");
        std::fs::create_dir_all(&src).unwrap();
        let a = src.join("Hand.TTF");
        std::fs::write(&a, b"one").unwrap();
        let first = dir.join("Hand.TTF");
        assert_eq!(copy_in(&dir, &a).unwrap(), (first.clone(), true));
        assert_eq!(copy_in(&dir, &a).unwrap(), (first.clone(), false));
        assert_eq!(copy_in(&dir, &first).unwrap(), (first.clone(), false));
        std::fs::write(&a, b"two").unwrap();
        assert_eq!(copy_in(&dir, &a).unwrap(), (dir.join("Hand-2.TTF"), true));
        assert_eq!(files(&dir).len(), 2);
        assert!(files(&root.join("missing")).is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_file_that_is_not_a_font_has_no_families() {
        let path =
            std::env::temp_dir().join(format!("nanatype-not-a-font-{}.ttf", std::process::id()));
        std::fs::write(&path, b"not a font").unwrap();
        assert!(families_in(&path).is_err());
        let _ = std::fs::remove_file(&path);
    }
}
