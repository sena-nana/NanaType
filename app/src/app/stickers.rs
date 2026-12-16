use super::App;
use crate::msg::StickerMsg;
use crate::ui::EditShared;
use std::sync::Arc;

impl App {
    /// Sticker packs and the Telegram importer.
    pub(super) fn sticker_msg(&mut self, msg: StickerMsg) {
        match msg {
            StickerMsg::ImportFolders(paths) => self.import_sticker_folders(paths),
            StickerMsg::Telegram(mut command) => {
                if let crate::stickers::telegram::Command::Download { proxy, .. } = &mut command
                    && proxy.trim().is_empty()
                {
                    *proxy = self.settings.assets.telegram.proxy.clone();
                }
                if matches!(command, crate::stickers::telegram::Command::Cancel) {
                    let _ = self.media.telegram.send(command);
                } else if !self.ui.media.telegram.with_untracked(|s| s.busy) {
                    self.ui.media.telegram.edit(|state| {
                        state.busy = true;
                        state.error = None;
                    });
                    if let Err(error) = self.media.telegram.send(command) {
                        self.ui.media.telegram.edit(|state| {
                            state.busy = false;
                            state.error = Some(error);
                        });
                    }
                }
            }
            StickerMsg::TelegramEvent(event) => match event {
                crate::stickers::telegram::Event::State(state) => {
                    self.ui.media.telegram.set(Arc::new(state))
                }
                crate::stickers::telegram::Event::Downloaded(root) => {
                    self.import_sticker_folders(vec![root])
                }
            },
            StickerMsg::AssetsChanged => {
                self.media
                    .sticker_manager
                    .rebuild(&self.settings.assets.sticker_dirs);
                self.publish_sticker_packs();
            }
            StickerMsg::Event(event) => {
                let completed = matches!(&event, crate::stickers::Event::Done { .. });
                if let Some(root) = self.media.sticker_manager.accept(event) {
                    let path = root.display().to_string();
                    if !self
                        .settings
                        .assets
                        .sticker_dirs
                        .iter()
                        .any(|d| crate::stickers::folder(std::path::Path::new(d)) == root)
                    {
                        let mut next = self.settings.clone();
                        next.assets.sticker_dirs.push(path);
                        self.commit_settings(next);
                    }
                }
                if completed {
                    self.refresh_assets();
                } else {
                    self.publish_sticker_packs();
                }
            }
            StickerMsg::Download(preset) => {
                if let Some(root) = self
                    .media
                    .sticker_manager
                    .rows
                    .iter()
                    .find(|r| r.preset == Some(preset))
                    .map(|r| r.root.clone())
                {
                    self.media
                        .sticker_manager
                        .set_proxy(&self.settings.update.proxy);
                    self.media.sticker_manager.start(&root, Some(preset));
                    self.publish_sticker_packs();
                }
            }
            StickerMsg::Retry(root) => {
                self.media.sticker_manager.start(&root, None);
                self.publish_sticker_packs();
            }
            StickerMsg::Repository(root) => {
                if let Some(url) = self
                    .media
                    .sticker_manager
                    .rows
                    .iter()
                    .find(|r| r.root == root)
                    .and_then(|r| r.repository.as_deref())
                    .filter(|url| {
                        url.starts_with("https://") && !url.chars().any(char::is_whitespace)
                    })
                {
                    crate::shell::open_url(url);
                }
            }
            StickerMsg::Remove(root) => {
                self.media.sticker_manager.remove(&root);
                let mut next = self.settings.clone();
                next.assets
                    .sticker_dirs
                    .retain(|d| crate::stickers::folder(std::path::Path::new(d)) != root);
                self.commit_settings(next);
                self.refresh_assets();
            }
        }
    }
}
