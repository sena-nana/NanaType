//! General's profiles and backup sections, and the import confirmation.
use super::assets::remove_button;
use super::*;
use crate::msg::{BackupMsg, ProfileMsg};
use nana_ui::runtime::{
    ConfirmDialog, ConfirmIntent, DialogCloseRequested, TextInput, TextSubmitted,
};
use nanatype_settings::ImportMode;

/// The profiles: each one's name, switch, save, duplicate and delete; then
/// a name and "Save as profile". Adding, removing or switching rebuilds the
/// list; typing a name does not.
pub(super) fn profiles(ui: Ui) -> Vec<(Row, Shown)> {
    let list = dynamic(
        move || {
            let ids: Vec<String> = ui
                .settings_ui
                .backup
                .with(|b| b.profiles.iter().map(|(id, _)| id.clone()).collect());
            (ids, ui.settings.with(|s| s.general.profile.clone()))
        },
        move |(ids, active)| {
            let rows: Vec<Row> = ids
                .iter()
                .map(|id| profile_row(ui, id.clone(), active.as_ref() == Some(id)))
                .collect();
            Row::inset(widget(Stack::column(0.0)).children(crate::ui::kit::rows(rows)))
        },
    );
    let name = signal(String::new());
    let field = widget(
        Stack::row(0.0)
            .width(LengthSpec::Px(field::MD))
            .shrink(1.0)
            .with_layout(|l| l.min_width = Some(LengthSpec::Px(field::XS))),
    )
    .children(
        widget(
            crate::ui::kit::text_input(String::new())
                .placeholder(ui.now_t("profile-name-placeholder"))
                .size(ControlSize::Small),
        )
        .bind(move |input: &mut nana_ui::runtime::TextInput| {
            let v = name.get();
            if input.state.value.as_ref() != v.as_str() {
                input.state.replace_value(v);
            }
        })
        .on(move |e: &TextChanged| name.set(e.value.to_string()))
        .on_cx(move |_, _: &nana_ui::runtime::TextSubmitted, cx| {
            let v = name.get_untracked();
            name.set(String::new());
            cx.dispatch_program_all(Msg::Profile(ProfileMsg::SaveAs(v)));
        }),
    );
    let save = widget(
        Button::new(ui.now_t("profile-save-as"))
            .icon(ti::PLUS)
            .kind(ButtonKind::Primary)
            .size(ControlSize::Small),
    )
    .key("profile-save-as-btn")
    .on_cx(move |_, _: &Activate, cx| {
        let v = name.get_untracked();
        name.set(String::new());
        cx.dispatch_program_all(Msg::Profile(ProfileMsg::SaveAs(v)));
    })
    .into_any();
    vec![
        shown_if(list, move || {
            ui.settings_ui.backup.with(|b| !b.profiles.is_empty())
        }),
        (
            row(
                ui,
                "profile-new",
                Some("profile-hint"),
                controls(vec![field.into_any(), save]),
            ),
            None,
        ),
    ]
}

fn profile_row(ui: Ui, id: String, active: bool) -> Row {
    let name = ui.settings_ui.backup.with_untracked(|b| {
        b.profiles
            .iter()
            .find(|(p, _)| *p == id)
            .map(|(_, n)| n.clone())
            .unwrap_or_default()
    });
    let rename = {
        let id = id.clone();
        let draft = signal(name.clone());
        let saved = signal(name);
        let commit = {
            let id = id.clone();
            move || {
                let next = draft.get_untracked();
                if next.trim().is_empty() {
                    draft.set(saved.get_untracked());
                    return None;
                }
                if next == saved.get_untracked() {
                    return None;
                }
                saved.set(next.clone());
                Some(Msg::Profile(ProfileMsg::Rename {
                    id: id.clone(),
                    name: next,
                }))
            }
        };
        let commit_enter = commit.clone();
        widget(
            Stack::row(0.0)
                .gap_step(gap::step::TIGHT)
                .align(AlignSpec::Center)
                .shrink(1.0)
                .with_layout(|l| l.min_width = Some(LengthSpec::Px(field::XS))),
        )
        .children((
            widget(Stack::row(0.0).width(LengthSpec::Px(field::MD)).shrink(1.0)).children(
                widget(
                    crate::ui::kit::text_input("")
                        .label(ui.now_t("profile-name-placeholder"))
                        .size(ControlSize::Small),
                )
                .bind(move |input: &mut TextInput| {
                    let cur = draft.get();
                    if input.state.value.as_ref() != cur.as_str() {
                        input.state.replace_value(cur);
                    }
                })
                .on(move |e: &TextChanged| draft.set(e.value.to_string()))
                .on_cx(move |_, _: &TextSubmitted, cx| {
                    if let Some(msg) = commit_enter() {
                        cx.dispatch_program_all(msg);
                    }
                }),
            ),
            widget(
                IconButton::new(ti::CHECK, ui.now_t("profile-rename-save"))
                    .size(ControlSize::Small)
                    .with_tooltip(ui.now_t("profile-rename-save")),
            )
            .visible(move || {
                let cur = draft.get();
                !cur.trim().is_empty() && cur != saved.get()
            })
            .on_cx(move |_, _: &Activate, cx| {
                if let Some(msg) = commit() {
                    cx.dispatch_program_all(msg);
                }
            }),
        ))
    };
    // The one in use is the selected mark; any other switches to itself.
    let switch = {
        let id = id.clone();
        let key = if active {
            "profile-active"
        } else {
            "profile-switch"
        };
        let glyph = if active { ti::CIRCLE_CHECK } else { ti::CIRCLE };
        widget(
            IconButton::new(glyph, ui.now_t(key))
                .size(ControlSize::Small)
                .selected(active)
                .with_tooltip(ui.now_t(key)),
        )
        .on_cx(move |_, _: &Activate, cx| {
            if !active {
                cx.dispatch_program_all(Msg::Profile(ProfileMsg::Switch(id.clone())))
            }
        })
        .into_any()
    };
    let update = {
        let id = id.clone();
        icon_action(ui, "profile-update", ti::DEVICE_FLOPPY, move || {
            Msg::Profile(ProfileMsg::Update(id.clone()))
        })
    };
    let duplicate = {
        let id = id.clone();
        icon_action(ui, "profile-duplicate", ti::COPY, move || {
            Msg::Profile(ProfileMsg::Duplicate(id.clone()))
        })
    };
    let delete = confirm(
        *ui,
        ui.now_t("profile-delete-confirm"),
        ui.now_t("assets-remove"),
        move |armed| remove_button(ui, armed),
        move || Msg::Profile(ProfileMsg::Delete(id.clone())),
    );
    crate::ui::kit::line(rename, controls(vec![switch, update, duplicate, delete]))
}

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
                confirm(
                    *ui,
                    ui.now_t("backup-reset-confirm"),
                    ui.now_t("backup-reset-button"),
                    move |armed| {
                        widget(
                            IconButton::new(ti::RESTORE, ui.now_t("backup-reset-button"))
                                .size(ControlSize::Small)
                                .with_tooltip(ui.now_t("backup-reset-button")),
                        )
                        .on(move |_: &Activate| armed.set(true))
                        .into_any()
                    },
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
