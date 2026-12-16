//! Fonts shipped with the app for the built-in skins.
//!
//! A skin folder ships its own font files (`file = "fonts/X.ttf"`); the
//! built-in skins share a few, so they name a shipped font instead:
//! `file = "builtin:fonts/X.ttf"`. Those live in a folder beside the
//! executable ([`builtin_fonts_dir`]; `crates/skin/fonts/` in the source
//! tree), each font with its licence.
//!
//! Startup indexes available font names and license paths without reading any
//! font bytes from disk; each font is read lazily on first demand and cached
//! for the lifetime of the process when the `builtin-fonts` feature is active.
//! A reference to a font this build does not carry is not an error: the role
//! falls back to its `families`, exactly as if the skin had named no file.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use crate::manifest::FontSpec;
use nanatype_pkg::clean_path;

/// What a skin writes before a built-in font's path.
pub const BUILTIN_FONT_PREFIX: &str = "builtin:";

/// One shipped font and the licence that ships with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BuiltinFont {
    /// `fonts/<name>.ttf`.
    pub path: &'static str,
    pub bytes: &'static [u8],
    pub license: &'static str,
}

/// A table of built-in fonts; [`BuiltinFonts::shipped`] is this process's.
#[derive(Debug, Clone, Copy)]
pub struct BuiltinFonts {
    inner: BuiltinFontsInner,
}

#[derive(Debug, Clone, Copy)]
enum BuiltinFontsInner {
    Static {
        fonts: &'static [BuiltinFont],
        known: &'static [&'static str],
    },
    Shipped(&'static ShippedIndex),
}

/// The folder the built-in fonts are read from: `NANATYPE_BUILTIN_FONTS`
/// when set, else `runtime/resources/fonts` beside the executable
/// (`Contents/Resources/fonts` in a macOS bundle), else, in a development
/// build, `crates/skin/fonts` of the source tree. `None` when that is not a
/// folder; every `builtin:` role falls back to its families then.
pub fn builtin_fonts_dir() -> Option<&'static Path> {
    static DIR: OnceLock<Option<PathBuf>> = OnceLock::new();
    DIR.get_or_init(|| {
        crate::shipped::locate(
            "NANATYPE_BUILTIN_FONTS",
            "fonts",
            option_env!("NANATYPE_SOURCE_FONTS"),
        )
    })
    .as_deref()
}

/// Known family names for the shipped fonts so startup UI catalogues and
/// family lookups never have to read `.ttf` bytes from disk. Verified by unit
/// test against `font_family(font.bytes)` for every shipped font.
const SHIPPED_FONT_FAMILIES: &[(&str, &str)] = &[
    (
        "fonts/FusionPixel12pxProportionalSC.ttf",
        "Fusion Pixel 12px Prop zh-Hans",
    ),
    ("fonts/LXGWWenKai-Regular.ttf", "LXGW WenKai"),
    ("fonts/Tangerine-Bold.ttf", "Tangerine"),
];

fn known_shipped_family(path: &str) -> Option<&'static str> {
    SHIPPED_FONT_FAMILIES
        .iter()
        .find_map(|(p, fam)| (*p == path).then_some(*fam))
}

#[derive(Debug)]
struct ShippedFontEntry {
    path: String,
    font_file: PathBuf,
    license_file: PathBuf,
    bytes: OnceLock<Option<Vec<u8>>>,
    license: OnceLock<Option<String>>,
    view: OnceLock<Option<BuiltinFont>>,
}

impl ShippedFontEntry {
    fn load(&'static self) -> Option<&'static BuiltinFont> {
        self.view
            .get_or_init(|| {
                if !cfg!(feature = "builtin-fonts") {
                    return None;
                }
                let bytes = self
                    .bytes
                    .get_or_init(|| std::fs::read(&self.font_file).ok())
                    .as_deref()?;
                let license = self
                    .license
                    .get_or_init(|| std::fs::read_to_string(&self.license_file).ok())
                    .as_deref()?;
                Some(BuiltinFont {
                    path: &self.path,
                    bytes,
                    license,
                })
            })
            .as_ref()
    }

    #[cfg(test)]
    fn is_loaded(&self) -> bool {
        self.bytes.get().is_some() || self.license.get().is_some() || self.view.get().is_some()
    }
}

#[derive(Debug)]
struct ShippedIndex {
    entries: Vec<ShippedFontEntry>,
    known: Vec<String>,
    known_strs: OnceLock<Vec<&'static str>>,
    all_loaded: OnceLock<Vec<BuiltinFont>>,
}

impl ShippedIndex {
    fn known_slice(&'static self) -> &'static [&'static str] {
        self.known_strs
            .get_or_init(|| self.known.iter().map(String::as_str).collect())
            .as_slice()
    }

    fn all_fonts(&'static self) -> &'static [BuiltinFont] {
        self.all_loaded
            .get_or_init(|| {
                self.entries
                    .iter()
                    .filter_map(|e| e.load().copied())
                    .collect()
            })
            .as_slice()
    }
}

/// Index available shipped fonts and their license paths without reading any
/// font bytes from disk.
fn index_shipped() -> ShippedIndex {
    let Some(dir) = builtin_fonts_dir() else {
        return ShippedIndex {
            entries: Vec::new(),
            known: Vec::new(),
            known_strs: OnceLock::new(),
            all_loaded: OnceLock::new(),
        };
    };
    index_shipped_dir(dir)
}

fn index_shipped_dir(dir: &Path) -> ShippedIndex {
    let mut entries = Vec::new();
    let mut known = Vec::new();
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().is_file())
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|name| {
            let lower = name.to_ascii_lowercase();
            lower.ends_with(".ttf") || lower.ends_with(".otf")
        })
        .collect();
    names.sort();
    for name in names {
        let path = format!("fonts/{name}");
        known.push(path.clone());
        if !cfg!(feature = "builtin-fonts") {
            continue;
        }
        let license_file = dir.join(format!("{}.LICENSE.txt", &name[..name.len() - 4]));
        if license_file.is_file() {
            entries.push(ShippedFontEntry {
                path,
                font_file: dir.join(&name),
                license_file,
                bytes: OnceLock::new(),
                license: OnceLock::new(),
                view: OnceLock::new(),
            });
        }
    }
    ShippedIndex {
        entries,
        known,
        known_strs: OnceLock::new(),
        all_loaded: OnceLock::new(),
    }
}

impl BuiltinFonts {
    /// A table of `fonts`; `known` are the paths a reference may name even
    /// when their bytes are not carried.
    pub const fn new(fonts: &'static [BuiltinFont], known: &'static [&'static str]) -> Self {
        Self {
            inner: BuiltinFontsInner::Static { fonts, known },
        }
    }

    /// The fonts shipped with this build: indexed lazily from the fonts folder
    /// without reading `.ttf`/`.otf` bytes until a font is actually requested.
    pub fn shipped() -> Self {
        static INDEX: OnceLock<ShippedIndex> = OnceLock::new();
        Self {
            inner: BuiltinFontsInner::Shipped(INDEX.get_or_init(index_shipped)),
        }
    }

    /// All carried fonts (triggers lazy loading of any unread shipped fonts).
    pub fn fonts(&self) -> &'static [BuiltinFont] {
        match self.inner {
            BuiltinFontsInner::Static { fonts, .. } => fonts,
            BuiltinFontsInner::Shipped(index) => index.all_fonts(),
        }
    }

    /// Whether any shipped fonts are available in this build without reading font bytes.
    pub fn has_fonts(&self) -> bool {
        match self.inner {
            BuiltinFontsInner::Static { fonts, .. } => !fonts.is_empty(),
            BuiltinFontsInner::Shipped(index) => !index.entries.is_empty(),
        }
    }

    /// Family names of carried fonts without reading known shipped `.ttf` files
    /// from disk.
    pub fn families(&self) -> Vec<String> {
        match self.inner {
            BuiltinFontsInner::Static { fonts, .. } => {
                fonts.iter().filter_map(|f| f.family()).collect()
            }
            BuiltinFontsInner::Shipped(index) => index
                .entries
                .iter()
                .filter_map(|e| {
                    known_shipped_family(&e.path)
                        .map(str::to_owned)
                        .or_else(|| e.load().and_then(|f| f.family()))
                })
                .collect(),
        }
    }

    /// Resolve a carried font by its family name (case-insensitive), loading
    /// only the matching font on first demand and reading zero bytes when
    /// `family` does not match any shipped font.
    pub fn resolve_by_family(&self, family: &str) -> Option<&'static BuiltinFont> {
        match self.inner {
            BuiltinFontsInner::Static { fonts, .. } => fonts
                .iter()
                .find(|f| f.family().is_some_and(|g| g.eq_ignore_ascii_case(family))),
            BuiltinFontsInner::Shipped(index) => {
                for entry in &index.entries {
                    if let Some(known) = known_shipped_family(&entry.path) {
                        if known.eq_ignore_ascii_case(family) {
                            return entry.load();
                        }
                    } else if let Some(font) = entry.load()
                        && font
                            .family()
                            .is_some_and(|g| g.eq_ignore_ascii_case(family))
                    {
                        return Some(font);
                    }
                }
                None
            }
        }
    }

    /// Whether `reference` names a font carried by this build, without reading
    /// font bytes from disk.
    pub fn is_carried(&self, reference: &str) -> bool {
        let Some(path) = builtin_path(reference) else {
            return false;
        };
        match self.inner {
            BuiltinFontsInner::Static { fonts, .. } => fonts.iter().any(|f| f.path == path),
            BuiltinFontsInner::Shipped(index) => index.entries.iter().any(|e| e.path == path),
        }
    }

    /// Every font path in the fonts folder, carried or not.
    pub fn known(&self) -> &'static [&'static str] {
        match self.inner {
            BuiltinFontsInner::Static { known, .. } => known,
            BuiltinFontsInner::Shipped(index) => index.known_slice(),
        }
    }

    /// Bytes of font data the table holds.
    pub fn total_bytes(&self) -> usize {
        self.fonts().iter().map(|f| f.bytes.len()).sum()
    }

    /// The font a `builtin:` reference names, when this table carries it.
    /// Reads only the requested font from disk on first demand.
    pub fn resolve(&self, reference: &str) -> Option<&'static BuiltinFont> {
        let path = builtin_path(reference)?;
        match self.inner {
            BuiltinFontsInner::Static { fonts, .. } => fonts.iter().find(|f| f.path == path),
            BuiltinFontsInner::Shipped(index) => index
                .entries
                .iter()
                .find(|e| e.path == path)
                .and_then(|e| e.load()),
        }
    }

    /// Whether `reference` names a font in the fonts folder, carried or
    /// not. Does not read any font bytes from disk.
    pub fn knows(&self, reference: &str) -> bool {
        let Some(p) = builtin_path(reference) else {
            return false;
        };
        match self.inner {
            BuiltinFontsInner::Static { fonts, known } => {
                known.contains(&p.as_str()) || fonts.iter().any(|f| f.path == p)
            }
            BuiltinFontsInner::Shipped(index) => index.known.iter().any(|k| k == &p),
        }
    }
}

/// Whether a manifest path names a built-in font rather than a skin file.
pub fn is_builtin_font(reference: &str) -> bool {
    reference.starts_with(BUILTIN_FONT_PREFIX)
}

/// The cleaned path (`fonts/<name>.ttf`) of a `builtin:` reference.
pub fn builtin_path(reference: &str) -> Option<String> {
    clean_path(reference.strip_prefix(BUILTIN_FONT_PREFIX)?).ok()
}

/// The shipped bytes for a `builtin:` reference; `None` when the reference
/// is not one or the font is not shipped, and the role falls back.
pub fn builtin_font(reference: &str) -> Option<&'static [u8]> {
    BuiltinFonts::shipped().resolve(reference).map(|f| f.bytes)
}

/// The family a font file registers under: its typographic family name
/// (name ID 16) when it has one, else its family name (ID 1); the English
/// record before localized ones (a CJK face also names itself in Chinese).
pub fn font_family(bytes: &[u8]) -> Option<String> {
    font_name(bytes, ttf_parser::name_id::TYPOGRAPHIC_FAMILY)
        .or_else(|| font_name(bytes, ttf_parser::name_id::FAMILY))
}

/// One record of a font file's name table (`name_id`, see
/// `ttf_parser::name_id`), the English record before localized ones.
pub fn font_name(bytes: &[u8], name_id: u16) -> Option<String> {
    let face = ttf_parser::Face::parse(bytes, 0).ok()?;
    let mut found: Vec<_> = face
        .names()
        .into_iter()
        .filter(|n| n.name_id == name_id && n.is_unicode())
        .collect();
    found.sort_by_key(|n| n.language() != ttf_parser::Language::English_UnitedStates);
    found.into_iter().find_map(|n| n.to_string())
}

/// What the OFL 1.1 text says of itself, in every upstream `OFL.txt`.
const OFL_1_1_MARK: &str = "SIL OPEN FONT LICENSE Version 1.1";

impl BuiltinFont {
    /// The family the font registers under ([`font_family`]).
    pub fn family(&self) -> Option<String> {
        font_family(self.bytes)
    }

    /// Who made it: the designer (name ID 9), else the manufacturer (8).
    pub fn author(&self) -> Option<String> {
        font_name(self.bytes, ttf_parser::name_id::DESIGNER)
            .or_else(|| font_name(self.bytes, ttf_parser::name_id::MANUFACTURER))
    }

    /// The version string (name ID 5).
    pub fn version(&self) -> Option<String> {
        font_name(self.bytes, ttf_parser::name_id::VERSION)
    }

    /// The licence's name, when its text is one this crate recognises.
    pub fn license_name(&self) -> Option<&'static str> {
        self.license
            .contains(OFL_1_1_MARK)
            .then_some("SIL Open Font License 1.1")
    }
}

impl FontSpec {
    /// Whether the role brings a font file that will actually be used: a
    /// skin file (validated on load), or a built-in font this build ships.
    pub fn has_usable_file(&self) -> bool {
        match self.file.as_deref() {
            None => false,
            Some(f) if is_builtin_font(f) => BuiltinFonts::shipped().is_carried(f),
            Some(_) => true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lazy_shipped_index_reads_zero_bytes_until_resolved() {
        let dir =
            std::env::temp_dir().join(format!("nanatype-lazy-fonts-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        std::fs::write(dir.join("LXGWWenKai-Regular.ttf"), b"fake-ttf-a").unwrap();
        std::fs::write(dir.join("LXGWWenKai-Regular.LICENSE.txt"), "OFL-A").unwrap();
        std::fs::write(dir.join("Tangerine-Bold.ttf"), b"fake-ttf-b").unwrap();
        std::fs::write(dir.join("Tangerine-Bold.LICENSE.txt"), "OFL-B").unwrap();

        let index: &'static ShippedIndex = Box::leak(Box::new(index_shipped_dir(&dir)));
        let fonts = BuiltinFonts {
            inner: BuiltinFontsInner::Shipped(index),
        };

        // Indexing, `has_fonts`, `knows`, `is_carried`, `families`, and
        // non-matching `resolve_by_family` must not read any font bytes.
        assert!(fonts.has_fonts());
        assert!(fonts.knows("builtin:fonts/LXGWWenKai-Regular.ttf"));
        assert!(fonts.knows("builtin:fonts/Tangerine-Bold.ttf"));
        assert!(fonts.is_carried("builtin:fonts/LXGWWenKai-Regular.ttf"));
        assert_eq!(fonts.families(), vec!["LXGW WenKai", "Tangerine"]);
        assert!(fonts.resolve_by_family("Arial").is_none());
        assert!(
            index.entries.iter().all(|e| !e.is_loaded()),
            "startup index/catalog queries must not load any font bytes"
        );

        // Resolving one font loads ONLY that entry and leaves the other unread.
        let resolved = fonts
            .resolve("builtin:fonts/LXGWWenKai-Regular.ttf")
            .expect("first font resolves");
        assert_eq!(resolved.bytes, b"fake-ttf-a");
        assert_eq!(resolved.license, "OFL-A");
        assert!(index.entries[0].is_loaded());
        assert!(
            !index.entries[1].is_loaded(),
            "resolving one font must leave all other shipped fonts unread"
        );

        // Resolving by family loads ONLY the requested font.
        let by_family = fonts
            .resolve_by_family("tangerine")
            .expect("second font resolves by family");
        assert_eq!(by_family.bytes, b"fake-ttf-b");
        assert!(index.entries[1].is_loaded());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn shipped_font_families_table_matches_ttf_names() {
        let shipped = BuiltinFonts::shipped();
        for font in shipped.fonts() {
            let expected = font.family().expect("shipped font has SFNT family");
            assert_eq!(
                known_shipped_family(font.path),
                Some(expected.as_str()),
                "SHIPPED_FONT_FAMILIES out of sync for {}",
                font.path
            );
        }
    }
}
