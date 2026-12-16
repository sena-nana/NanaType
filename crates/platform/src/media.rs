//! Shared image extension filtering, file URL encoding, MIME sniffing, and bounded decoding helpers.

use std::path::Path;
#[cfg(feature = "media")]
use std::sync::Arc;

/// Supported raster image extensions across stickers, scene portraits, and media assets.
pub const IMAGE_EXTS: &[&str] = &["png", "jpg", "jpeg", "gif", "webp", "bmp"];

/// Default bounded cover decode dimensions and allocation cap.
pub const DEFAULT_DECODE_MAX_SIDE: u32 = 4096;
pub const DEFAULT_DECODE_MAX_ALLOC: u64 = 64 * 1024 * 1024;

/// Returns `true` when `path` has a recognized raster image extension.
pub fn is_image(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| IMAGE_EXTS.contains(&e.to_ascii_lowercase().as_str()))
}

/// Format a local filesystem path as a percent-escaped `file://` URL.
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

/// Sniff MIME type from leading image file magic bytes (PNG, JPEG, WebP, GIF).
pub fn sniff_image_mime(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if bytes.len() >= 3 && bytes[0] == 0xFF && bytes[1] == 0xD8 && bytes[2] == 0xFF {
        Some("image/jpeg")
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("image/webp")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("image/gif")
    } else {
        None
    }
}

/// Bounded RGBA8 image decoded off the UI thread for shader sampling or thumbnails.
#[cfg(feature = "media")]
#[derive(Debug, Clone)]
pub struct DecodedRgbaImage {
    pub size: [u32; 2],
    pub bytes: Arc<[u8]>,
}

/// Build an `image::Limits` bounding decoded dimensions and heap allocation.
#[cfg(feature = "media")]
pub fn image_limits(max_side: u32, max_alloc: u64) -> image::Limits {
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(max_side);
    limits.max_image_height = Some(max_side);
    limits.max_alloc = Some(max_alloc);
    limits
}

#[cfg(feature = "media")]
fn decode_cover_image(bytes: &[u8]) -> Option<image::DynamicImage> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    reader.limits(image_limits(
        DEFAULT_DECODE_MAX_SIDE,
        DEFAULT_DECODE_MAX_ALLOC,
    ));
    reader.decode().ok()
}

#[cfg(feature = "media")]
fn resize_cover_rgba(img: image::DynamicImage, max_side: u32) -> Option<DecodedRgbaImage> {
    let (w, h) = (img.width(), img.height());
    let resized = if w > max_side || h > max_side {
        img.resize(max_side, max_side, image::imageops::FilterType::Triangle)
    } else {
        img
    };
    let rgba = resized.to_rgba8();
    let (rw, rh) = rgba.dimensions();
    (rw > 0 && rh > 0).then(|| DecodedRgbaImage {
        size: [rw, rh],
        bytes: Arc::from(rgba.into_raw()),
    })
}

/// Extract a representative dominant accent `[r, g, b]` colour from encoded
/// image bytes, favouring saturated mid-luminance pixels with a mean fallback.
#[cfg(feature = "media")]
pub fn extract_dominant_accent_rgb(bytes: &[u8]) -> Option<[u8; 3]> {
    let img = decode_cover_image(bytes)?;
    extract_dominant_accent_from_image(&img)
}

/// Decode encoded image bytes into a bounded RGBA8 buffer scaled to `max_side`.
#[cfg(feature = "media")]
pub fn decode_cover_rgba(bytes: &[u8], max_side: u32) -> Option<DecodedRgbaImage> {
    let img = decode_cover_image(bytes)?;
    resize_cover_rgba(img, max_side)
}

/// Decode both dominant accent `[r, g, b]` and bounded RGBA8 buffer in one pass.
#[cfg(feature = "media")]
pub fn decode_cover_accent_and_rgba(
    bytes: &[u8],
    max_side: u32,
) -> (Option<[u8; 3]>, Option<DecodedRgbaImage>) {
    let Some(img) = decode_cover_image(bytes) else {
        return (None, None);
    };
    let accent = extract_dominant_accent_from_image(&img);
    let texture = resize_cover_rgba(img, max_side);
    (accent, texture)
}

#[cfg(feature = "media")]
fn extract_dominant_accent_from_image(img: &image::DynamicImage) -> Option<[u8; 3]> {
    let small = img
        .resize_exact(24, 24, image::imageops::FilterType::Triangle)
        .to_rgba8();
    let mut best_score = 0.0f32;
    let mut best_rgb = None;
    let mut sum_r = 0u64;
    let mut sum_g = 0u64;
    let mut sum_b = 0u64;
    let mut count = 0u64;

    for px in small.pixels() {
        let [r, g, b, a] = px.0;
        if a < 128 {
            continue;
        }
        sum_r += u64::from(r);
        sum_g += u64::from(g);
        sum_b += u64::from(b);
        count += 1;

        let rf = f32::from(r) / 255.0;
        let gf = f32::from(g) / 255.0;
        let bf = f32::from(b) / 255.0;
        let max = rf.max(gf).max(bf);
        let min = rf.min(gf).min(bf);
        let delta = max - min;
        if delta < 0.08 {
            continue;
        }
        let sat = if max > 0.0 { delta / max } else { 0.0 };
        let lum = 0.2126 * rf + 0.7152 * gf + 0.0722 * bf;
        if !(0.08..=0.92).contains(&lum) {
            continue;
        }
        let mid_bias = 1.0 - (lum - 0.5).abs() * 1.4;
        let score = sat * sat * mid_bias.max(0.1);
        if score > best_score {
            best_score = score;
            best_rgb = Some([r, g, b]);
        }
    }

    if let Some(best) = best_rgb {
        Some(best)
    } else {
        Some([
            sum_r.checked_div(count)? as u8,
            sum_g.checked_div(count)? as u8,
            sum_b.checked_div(count)? as u8,
        ])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn image_extension_check_is_case_insensitive() {
        assert!(is_image(Path::new("cover.PNG")));
        assert!(is_image(Path::new("anim.webp")));
        assert!(!is_image(Path::new("notes.txt")));
    }

    #[test]
    fn file_url_escapes_special_characters() {
        assert_eq!(
            file_url(Path::new("C:\\my art\\100%?#test.png")),
            "file:///C:/my%20art/100%25%3F%23test.png"
        );
        assert_eq!(file_url(Path::new("/tmp/a b.jpg")), "file:///tmp/a%20b.jpg");
    }

    #[test]
    fn sniff_image_mime_identifies_formats() {
        assert_eq!(
            sniff_image_mime(b"\x89PNG\r\n\x1a\nxxxx"),
            Some("image/png")
        );
        assert_eq!(
            sniff_image_mime(&[0xFF, 0xD8, 0xFF, 0xE0]),
            Some("image/jpeg")
        );
        assert_eq!(sniff_image_mime(b"RIFF1234WEBP"), Some("image/webp"));
        assert_eq!(sniff_image_mime(b"GIF89a..."), Some("image/gif"));
        assert_eq!(sniff_image_mime(b"plain text"), None);
    }
}
