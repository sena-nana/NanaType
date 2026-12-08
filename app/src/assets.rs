//! Pictures referenced by documents: sticker libraries, the active skin's
//! files, picked files and pasted images. NanaUI decodes and caches images
//! itself, so resolving an [`AssetRef`] means finding a `file://` URL it is
//! allowed to read; [`crate::media`] makes one for pictures
//! outside its base.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use nanatype_model::AssetRef;
use nanatype_theme::LoadedSkin;

use crate::media;

/// Standard, padded base64 (for `data:` URLs).
pub fn base64(bytes: &[u8]) -> String {
    use ::base64::Engine as _;
    ::base64::engine::general_purpose::STANDARD.encode(bytes)
}

const IMAGE_EXTS: &[&str] = &["png", "jpg", "jpeg", "gif", "webp", "bmp"];

/// Decoder limits for images from outside the app: a few compressed bytes
/// must not decode into hundreds of megabytes.
pub fn image_limits(max_side: u32, max_alloc: u64) -> image::Limits {
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(max_side);
    limits.max_image_height = Some(max_side);
    limits.max_alloc = Some(max_alloc);
    limits
}

/// Decode untrusted image bytes under [`image_limits`].
pub fn decode_image(
    bytes: &[u8],
    max_side: u32,
    max_alloc: u64,
) -> image::ImageResult<image::DynamicImage> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format()?;
    reader.limits(image_limits(max_side, max_alloc));
    reader.decode()
}

pub fn is_image(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| IMAGE_EXTS.contains(&e.to_ascii_lowercase().as_str()))
}

/// `skin:<path>` → URL for local, embedded and inherited skin artwork.
pub fn skin_urls(files: &dyn nanatype_theme::SkinFiles) -> HashMap<String, String> {
    skin_image_urls(files, files.list())
}

/// Static picker artwork only. GPU input textures are decoded by the effect
/// loader and need not also be materialized into the UI's image cache.
pub fn skin_preview_urls(
    skin: &nanatype_theme::Skin,
    files: &dyn nanatype_theme::SkinFiles,
) -> HashMap<String, String> {
    let mut paths: Vec<_> = skin
        .referenced_files()
        .into_iter()
        .filter(|(field, _, kind)| {
            matches!(
                kind,
                nanatype_theme::FileKind::Image | nanatype_theme::FileKind::NineSlice(_)
            ) && !matches!(*field, "shaders.textures" | "materials.textures")
        })
        .map(|(_, path, _)| path.to_owned())
        .collect();
    paths.sort();
    paths.dedup();
    skin_image_urls(files, paths)
}

pub fn skin_image_urls(
    files: &dyn nanatype_theme::SkinFiles,
    paths: Vec<String>,
) -> HashMap<String, String> {
    paths
        .into_iter()
        .filter(|path| is_image(Path::new(path)))
        .filter_map(|path| {
            // SkinFiles enforces its resource jail. Immutable content URLs
            // invalidate the painter when a local image is saved in place.
            let bytes = files.read(&path).ok()?;
            let url = media::global()?.bytes_url(&path, &bytes)?;
            Some((format!("skin:{path}"), url))
        })
        .collect()
}

/// URL of the skin file `path` (as the manifest names it) under `root`.
pub fn skin_file_url(root: &Path, path: &str) -> Option<String> {
    let clean = nanatype_theme::clean_path(path).ok()?;
    media::url(&root.join(clean), Some(root))
}

pub fn file_url(path: &Path) -> String {
    let s = path.to_string_lossy().replace('\\', "/");
    let encoded: String = s
        .chars()
        .flat_map(|c| match c {
            ' ' => "%20".chars().collect::<Vec<_>>(),
            '#' => "%23".chars().collect(),
            '%' => "%25".chars().collect(),
            '?' => "%3F".chars().collect(),
            c => vec![c],
        })
        .collect();
    if encoded.starts_with('/') {
        format!("file://{encoded}")
    } else {
        format!("file:///{encoded}")
    }
}

/// The path of a [`file_url`]; `None` for anything else.
pub fn file_path(url: &str) -> Option<PathBuf> {
    let raw = url.strip_prefix("file://")?;
    // `file:///C:/x` carries a drive after the authority's slash.
    let raw = if raw.as_bytes().get(2) == Some(&b':') && raw.starts_with('/') {
        &raw[1..]
    } else {
        raw
    };
    // `%25` last, so an encoded `%` never re-forms another escape.
    Some(PathBuf::from(
        raw.replace("%20", " ")
            .replace("%23", "#")
            .replace("%3F", "?")
            .replace("%25", "%"),
    ))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sticker {
    pub lib: String,
    pub name: String,
    pub path: PathBuf,
    /// The sticker folder from the settings that it was found in.
    pub root: PathBuf,
}

impl Sticker {
    pub fn asset(&self) -> AssetRef {
        AssetRef::Library {
            lib: self.lib.clone(),
            name: self.name.clone(),
        }
    }

    /// A URL NanaUI will load, or `None` when the picture cannot be shown.
    pub fn url(&self) -> Option<String> {
        media::url(&self.path, Some(&self.root))
    }
}

#[derive(Debug, Default)]
pub struct AssetLibrary {
    pub stickers: Vec<Sticker>,
    sticker_index: HashMap<(String, String), usize>,
    blob_dir: PathBuf,
}

/// Pasted images keep detail up to a normal document-display size, then are
/// stored once in their reduced form. The pixels are already in memory, so
/// any size is accepted and reduced here.
const MAX_PASTE_EDGE: u32 = 800;

impl AssetLibrary {
    pub fn new(blob_dir: PathBuf) -> Self {
        Self {
            stickers: Vec::new(),
            sticker_index: HashMap::new(),
            blob_dir,
        }
    }

    /// Scan sticker folders: images directly inside a folder belong to the
    /// library named after it; sub-folders become their own libraries.
    pub fn scan(&mut self, dirs: &[String]) {
        let mut out = Vec::new();
        for dir in dirs {
            let root = PathBuf::from(dir);
            let lib = root
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "stickers".into());
            collect(&root, &root, &lib, &mut out, 0);
        }
        out.sort_by(|a, b| (&a.lib, &a.name).cmp(&(&b.lib, &b.name)));
        out.dedup_by(|a, b| a.lib == b.lib && a.name == b.name);
        self.sticker_index = out
            .iter()
            .enumerate()
            .map(|(i, s)| ((s.lib.clone(), s.name.clone()), i))
            .collect();
        self.stickers = out;
    }

    /// Replace the active sticker list and rebuild the O(1) lookup index.
    pub fn set_stickers(&mut self, stickers: Vec<Sticker>) {
        self.sticker_index = stickers
            .iter()
            .enumerate()
            .map(|(i, s)| ((s.lib.clone(), s.name.clone()), i))
            .collect();
        self.stickers = stickers;
    }

    pub fn resolve(&self, asset: &AssetRef, skin: Option<&LoadedSkin>) -> Option<PathBuf> {
        self.locate(asset, skin).map(|(path, _)| path)
    }

    /// The file of `asset` and the folder it must stay inside, if any.
    fn locate(
        &self,
        asset: &AssetRef,
        skin: Option<&LoadedSkin>,
    ) -> Option<(PathBuf, Option<PathBuf>)> {
        match asset {
            // A file the user picked or typed: no folder to stay in.
            AssetRef::File(path) => Some(PathBuf::from(path))
                .filter(|p| p.is_file())
                .map(|p| (p, None)),
            AssetRef::Blob(hash) => {
                let path = self.blob_dir.join(format!("{hash}.png"));
                path.is_file()
                    .then_some((path, Some(self.blob_dir.clone())))
            }
            AssetRef::Library { lib, name } => self
                .sticker_index
                .get(&(lib.clone(), name.clone()))
                .and_then(|&idx| self.stickers.get(idx))
                .map(|s| (s.path.clone(), Some(s.root.clone()))),
            AssetRef::Skin(path) => {
                let skin = skin?;
                let root = skin.files.root()?;
                let clean = nanatype_theme::clean_path(path).ok()?;
                let full = root.join(clean);
                full.is_file().then(|| (full, Some(root.to_path_buf())))
            }
        }
    }

    /// A URL NanaUI will load for `asset`, or `None` when it cannot be shown.
    pub fn url(&self, asset: &AssetRef, skin: Option<&LoadedSkin>) -> Option<String> {
        if let AssetRef::Skin(path) = asset {
            if !is_image(Path::new(path)) {
                return None;
            }
            let bytes = skin?.files.read(path).ok()?;
            return media::global()?.bytes_url(path, &bytes);
        }
        let (path, root) = self.locate(asset, skin)?;
        media::url(&path, root.as_deref())
    }

    /// Store pasted RGBA pixels as a PNG named by content.
    pub fn store_rgba(&self, width: u32, height: u32, rgba: &[u8]) -> Result<AssetRef, String> {
        let expected = u64::from(width)
            .checked_mul(u64::from(height))
            .and_then(|pixels| pixels.checked_mul(4));
        if width == 0 || height == 0 || expected != Some(rgba.len() as u64) {
            return Err("bad image size".into());
        }
        // Borrow the pasted pixels; only the reduced (or small) image is owned.
        let view = image::ImageBuffer::<image::Rgba<u8>, &[u8]>::from_raw(width, height, rgba)
            .ok_or_else(|| "bad image size".to_string())?;
        let image = if width > MAX_PASTE_EDGE || height > MAX_PASTE_EDGE {
            // `imageops::thumbnail` fills the box it is given; fit the long
            // edge to it here, as `DynamicImage::thumbnail` would.
            let scale = f64::from(MAX_PASTE_EDGE) / f64::from(width.max(height));
            let fit = |side: u32| ((f64::from(side) * scale).round() as u32).max(1);
            image::imageops::thumbnail(&view, fit(width), fit(height))
        } else {
            image::RgbaImage::from_raw(width, height, rgba.to_vec())
                .ok_or_else(|| "bad image size".to_string())?
        };
        let (width, height) = image.dimensions();
        let mut hash = blake3::Hasher::new();
        hash.update(&width.to_le_bytes());
        hash.update(&height.to_le_bytes());
        hash.update(image.as_raw());
        let name = hash.finalize().to_hex()[..16].to_owned();
        let path = self.blob_dir.join(format!("{name}.png"));
        if !path.exists() {
            let mut png = Vec::new();
            image
                .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
                .map_err(|e| e.to_string())?;
            // Atomic: a crash mid-write must not leave a truncated file that
            // every later paste of the same picture would reuse.
            nanatype_settings::write_atomic(&path, &png).map_err(|e| e.to_string())?;
        }
        Ok(AssetRef::Blob(name))
    }
}

fn collect(root: &Path, dir: &Path, lib: &str, out: &mut Vec<Sticker>, depth: u32) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if depth < 2 {
                let sub = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                collect(root, &path, &sub, out, depth + 1);
            }
        } else if is_image(&path) {
            let name = path
                .file_stem()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            out.push(Sticker {
                lib: lib.to_owned(),
                name,
                path,
                root: root.to_path_buf(),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_pads() {
        assert_eq!(super::base64(b"ab"), "YWI=");
        assert_eq!(super::base64(b"abc"), "YWJj");
    }

    #[test]
    fn file_urls_escape_spaces_and_hashes() {
        let url = file_url(Path::new(r"C:\My Stickers\#1.png"));
        assert_eq!(url, "file:///C:/My%20Stickers/%231.png");
        assert_eq!(file_url(Path::new("/tmp/a b.png")), "file:///tmp/a%20b.png");
        for path in [
            "/Users/a b/#1%3F?.png",
            "/tmp/表情.png",
            "C:/My Stickers/x.png",
        ] {
            assert_eq!(
                file_path(&file_url(Path::new(path))).unwrap(),
                Path::new(path)
            );
        }
        assert_eq!(file_path("https://example.test/a.png"), None);
    }

    #[test]
    fn sticker_folders_become_libraries() {
        let tmp = std::env::temp_dir().join(format!("nanatype-stickers-{}", std::process::id()));
        let cats = tmp.join("cats");
        fs::create_dir_all(cats.join("sub")).unwrap();
        fs::write(cats.join("hello.png"), b"x").unwrap();
        fs::write(cats.join("notes.txt"), b"x").unwrap();
        fs::write(cats.join("sub").join("wave.gif"), b"x").unwrap();
        let mut lib = AssetLibrary::new(tmp.join("blobs"));
        lib.scan(&[cats.display().to_string()]);
        let names: Vec<_> = lib
            .stickers
            .iter()
            .map(|s| format!("{}/{}", s.lib, s.name))
            .collect();
        assert_eq!(names, vec!["cats/hello", "sub/wave"]);
        let asset: AssetRef = "lib:cats/hello".parse().unwrap();
        assert!(lib.resolve(&asset, None).is_some());
        let blob = lib.store_rgba(1, 1, &[255, 0, 0, 255]).unwrap();
        assert!(lib.resolve(&blob, None).is_some());
        let large = vec![128u8; 1600 * 800 * 4];
        let reduced = lib.store_rgba(1600, 800, &large).unwrap();
        let reduced_path = lib.resolve(&reduced, None).unwrap();
        assert_eq!(image::image_dimensions(reduced_path).unwrap(), (800, 400));
        assert!(lib.store_rgba(2, 2, &[0; 3]).is_err());
        assert!(lib.store_rgba(0, 1, &[]).is_err());
        // Wider than any decoder limit: the pixels are already in memory and
        // are reduced, not refused.
        let wide = vec![64u8; 5000 * 10 * 4];
        let wide = lib.store_rgba(5000, 10, &wide).unwrap();
        let wide_path = lib.resolve(&wide, None).unwrap();
        assert_eq!(image::image_dimensions(wide_path).unwrap().0, 800);
        let _ = fs::remove_dir_all(&tmp);
    }
}
