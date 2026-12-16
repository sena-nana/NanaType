//! Sticker packs, frame cache, and GPU animation playback.

use std::path::{Path, PathBuf};

pub use nanatype_stickers::{
    Event, Manager, PackRow, Phase, Prepared, Preset, add_folders, definition, telegram,
};

/// Canonical identity, with the Win32 long-path prefix removed. Missing preset
/// directories still have a stable absolute identity before their first download.
pub fn folder(path: &Path) -> PathBuf {
    let path = path.canonicalize().unwrap_or_else(|_| {
        if path.is_absolute() {
            path.into()
        } else {
            std::env::current_dir().unwrap_or_default().join(path)
        }
    });
    nanatype_platform::path::strip_win32_verbatim(&path)
}

pub mod cache {
    pub use nanatype_stickers::cache::*;

    /// Publish decoded sticker images to both the sticker lookup catalog and the
    /// rich-text animated picture table.
    pub fn publish(images: impl Iterator<Item = std::sync::Arc<CachedImage>>) {
        nanatype_stickers::cache::publish(images);
        let animated = animations()
            .into_iter()
            .map(|c| {
                let picture = crate::ui::rich::AnimatedPicture {
                    slot: c.slot(),
                    width: c.width,
                    height: c.height,
                };
                (c.url(), picture)
            })
            .collect();
        crate::ui::rich::publish_animated(animated);
    }
}

#[path = "stickers_playback.rs"]
pub mod playback;
