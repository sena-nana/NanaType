//! Fonts the user imports into NanaType's own font folder: registered at
//! startup and on import, offered by every font picker beside the installed
//! ones.

use std::path::Path;
use std::sync::Arc;

use super::App;
use crate::fonts::{self, Family};
use crate::msg::{FontImportFor, Tool};

impl App {
    /// Register every font in the font folder (startup).
    pub(super) fn load_user_fonts(&mut self) {
        let dir = fonts::dir(&self.shell.paths.data);
        for path in fonts::files(&dir) {
            if let Err(e) = self.register_user_font(&path) {
                let text = self.ui.tr(
                    "font-import-failed",
                    &[("message", format!("{}: {e}", path.display()).into())],
                );
                self.notice(text, true);
            }
        }
        self.publish_fonts();
    }

    /// Register the font file at `path` (once) and return its families.
    fn register_user_font(&mut self, path: &Path) -> Result<Vec<Family>, String> {
        // One key per file however its path is spelt (Windows ignores case).
        let key = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        if let Some(families) = self.appearance.user_font_files.get(&key) {
            return Ok(families.clone());
        }
        // Parsed on its own first: the engine takes a file whose faces it
        // cannot name, and the picker needs the names grouped by face.
        let families = fonts::families_in(path)?;
        self.appearance
            .user_fonts
            .add_file(path)
            .map_err(|e| e.to_string())?;
        self.appearance
            .user_font_files
            .insert(key, families.clone());
        Ok(families)
    }

    /// Publish the imported families and the pickers' catalogue.
    pub(super) fn publish_fonts(&mut self) {
        let mut all: Vec<Family> = Vec::new();
        for f in self.appearance.user_font_files.values().flatten() {
            if !all.iter().any(|a| a.name.eq_ignore_ascii_case(&f.name)) {
                all.push(f.clone());
            }
        }
        all.sort_by_key(|f| f.name.to_lowercase());
        let catalog = fonts::catalog(&self.appearance.installed_fonts, &all);
        self.ui.media.font_catalog.set(Arc::new(catalog));
        self.ui.media.user_fonts.set(Arc::new(all));
    }

    /// Copy the font file at `src` into the font folder, register it and use
    /// its family where the import was asked for.
    pub(super) fn import_font(&mut self, src: &Path) {
        let target = self.appearance.font_import_for.take();
        let dir = fonts::dir(&self.shell.paths.data);
        let failed = |app: &mut Self, message: String| {
            let text = app
                .ui
                .tr("font-import-failed", &[("message", message.into())]);
            app.notice(text, true);
        };
        if !fonts::is_font_file(src) {
            return failed(self, src.display().to_string());
        }
        let (copy, created) = match fonts::copy_in(&dir, src) {
            Ok(copy) => copy,
            Err(e) => return failed(self, e.to_string()),
        };
        let families = match self.register_user_font(&copy) {
            Ok(families) => families,
            Err(e) => {
                if created {
                    let _ = std::fs::remove_file(&copy);
                }
                return failed(self, e);
            }
        };
        self.publish_fonts();
        let family = families[0].name.clone();
        let text = self
            .ui
            .tr("font-imported", &[("family", family.clone().into())]);
        self.notice(text, false);
        match target {
            Some(FontImportFor::Selection) => {
                self.tool(Tool::Font(Some(nanatype_model::FontSlot::Family(family))))
            }
            Some(FontImportFor::SkinPane { skin, surface }) => {
                crate::ui::settings::preview::set_font(self.ui, &skin, &surface, &family);
            }
            None => {}
        }
    }
}
