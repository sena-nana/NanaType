//! The characters page's backup section, and the import confirmation.
use super::*;
use crate::msg::BackupMsg;
use nana_ui::runtime::{ConfirmDialog, ConfirmIntent, DialogCloseRequested};
use nanatype_settings::ImportMode;

/// Export, import, the backup and reset.
pub(super) fn backup(ui: Ui) -> Vec<(Row, Shown)> {
    let export = icon_action(ui, "backup-export-button", ti::UPLOAD, || {
        Msg::Backup(BackupMsg::Export)
    });
    vec![
        (
            row(ui, "backup-export", Some("backup-export-hint"), export),
            None,
        ),
        (
            row(
                ui,
                "backup-import",
                Some("backup-import-hint"),
                icon_action(ui, "backup-import-button", ti::DOWNLOAD, || {
                    Msg::Backup(BackupMsg::Import)
                }),
            ),
            None,
        ),
        shown_if(
            row(
                ui,
                "backup-restore",
                Some("backup-restore-hint"),
                icon_action(ui, "backup-restore-button", ti::ARROW_BACK_UP, || {
                    Msg::Backup(BackupMsg::Restore)
                }),
            ),
            move || ui.settings_ui.backup.with(|b| b.has_previous),
        ),
        (
            row(
                ui,
                "backup-reset",
                Some("backup-reset-hint"),
                confirm_icon(
                    *ui,
                    ti::RESTORE,
                    ui.now_t("backup-reset-button"),
                    ui.now_t("backup-reset-confirm"),
                    ui.now_t("backup-reset-button"),
                    || Msg::Backup(BackupMsg::Reset),
                ),
            ),
            None,
        ),
    ]
}

/// What a checked import will change, with Merge, Replace and Cancel.
pub fn import_dialog(ui: Ui) -> AnyView {
    // It opens on Merge: Enter merges (a backup is kept), Esc cancels.
    let merge = nana_ui::runtime::view::entity_ref::<Button>();
    widget(ConfirmDialog::new(
        ui.now_t("backup-import-title"),
        String::new(),
    ))
    .cancel(widget(
        Button::new(ui.now_t("common-cancel"))
            .kind(ButtonKind::Ghost)
            .size(ControlSize::Small),
    ))
    .secondary(widget(crate::ui::kit::soft_danger_button(
        ui.now_t("backup-import-replace"),
    )))
    .confirm(
        widget(
            Button::new(ui.now_t("backup-import-merge"))
                .kind(ButtonKind::Primary)
                .size(ControlSize::Small),
        )
        .entity_ref(merge),
    )
    .initial_focus_on(merge)
    .bind(move |dialog: &mut ConfirmDialog| {
        if let Some(p) = &ui.settings_ui.backup.get().pending {
            dialog.message = crate::app::backup::summary(ui, p).into();
        }
    })
    .open(move || ui.settings_ui.backup.with(|b| b.pending.is_some()))
    .on_cx(|_, intent: &ConfirmIntent, cx| {
        let mode = match intent {
            ConfirmIntent::Confirm { .. } => Some(ImportMode::Merge),
            ConfirmIntent::Secondary => Some(ImportMode::Replace),
            ConfirmIntent::Cancel => None,
        };
        cx.dispatch_program_all(Msg::Backup(BackupMsg::Confirm(mode)))
    })
    .on_cx(|_, _: &DialogCloseRequested, cx| {
        cx.dispatch_program_all(Msg::Backup(BackupMsg::Confirm(None)))
    })
    .into_any()
}
