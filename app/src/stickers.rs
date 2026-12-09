//! Sticker packs, frame cache, and GPU animation playback.

pub use nanatype_stickers::{
    Event, Manager, PackRow, Phase, Prepared, Preset, add_folders, definition, folder, telegram,
};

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
