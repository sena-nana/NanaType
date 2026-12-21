//! `NANATYPE_PREVIEW_SCALE_AUDIT`: tall and maximum canvases in the preview.

use super::*;

pub fn audit(ui: Ui, out: &std::path::Path, theme: Arc<nana_ui::CompiledTheme>) {
    ui.settings_ui
        .route
        .set(settings::SettingsRoute::LookPlayback(
            settings::LookPlaybackTab::Components,
        ));
    ui.settings_ui.skin_settings.set(true);
    let id = ui.chrome.settings.with_untracked(|s| s.skin.id.clone());
    for (name, [w, h], font) in [
        ("tall", [300, 1200], 48),
        ("very-tall", [800, 2400], 48),
        ("maximum-height", [160, 8192], 200),
        ("maximum-square", [8192, 8192], 200),
        ("maximum-width", [8192, 96], 48),
    ] {
        let mut sized = (*ui.chrome.settings.get_untracked()).clone();
        sized.overlays.display.size = Some([w as f32, h as f32]);
        sized.overlays.history.size = Some([w as f32, h as f32]);
        ui.chrome.settings.set(std::sync::Arc::new(sized));
        let mut draft = settings::preview::load_draft(&ui.chrome.settings.get_untracked(), &id, ui);
        for key in ["display", "history"] {
            draft.pane_mut(key).size = font.to_string();
        }
        ui.preview.skin_drafts.update(|drafts| {
            drafts.insert(id.clone(), draft);
        });
        shot(
            &format!("preview-{name}"),
            out,
            920,
            1000,
            theme.clone(),
            |doc, id| {
                doc.context_mut()
                    .mount_view_root(id, move || settings::settings_window(ui))
                    .unwrap();
            },
        );
    }
}
