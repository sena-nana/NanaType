//! Saved history: lines appended to the session's file as they reach the
//! history (through the persist worker), and the Settings › History viewer's
//! listing, loading, export and deletion on background threads.
use std::path::PathBuf;

use nanatype_model::SourceKind;

use super::App;
use crate::archive::{self, Format, Record};
use crate::bg::background;
use crate::msg::{FileTarget, HistoryMsg, Msg};
use crate::ui::EditShared;

#[derive(Default)]
pub(super) struct Archive {
    /// This session's file, named once its first line is saved.
    file: Option<PathBuf>,
    /// The newest history row already looked at.
    seen: Option<u64>,
    /// The session a save dialog is open for.
    export: Option<String>,
}

fn offset() -> i64 {
    crate::localtime::offset_seconds()
}

impl App {
    fn archive_dir(&self) -> PathBuf {
        self.shell.paths.data.join(archive::DIR)
    }

    /// Delete sessions past the retention, then list the rest.
    pub(super) fn archive_start(&mut self) {
        let dir = self.archive_dir();
        let keep = self.settings.history.archive.keep_days;
        background("history-prune", &self.ctx, move || {
            archive::prune(&dir, keep, nanatype_model::unix_millis(), offset());
            Msg::History(HistoryMsg::Listed(archive::list(&dir)))
        });
    }

    fn archive_list(&self) {
        let dir = self.archive_dir();
        background("history-list", &self.ctx, move || {
            Msg::History(HistoryMsg::Listed(archive::list(&dir)))
        });
    }

    fn archive_save(&mut self, record: Record) {
        let dir = self.archive_dir();
        let created = self.session.archive.file.is_none();
        let file = self.session.archive.file.get_or_insert_with(|| {
            dir.join(format!(
                "{}.jsonl",
                archive::session_name(record.at, offset())
            ))
        });
        self.shell.persist.append(file.clone(), record.line());
        if created
            && self.ui.settings_ui.route.get_untracked()
                == crate::ui::settings::SettingsRoute::DanmakuHistory(
                    crate::ui::settings::DanmakuHistoryTab::History,
                )
        {
            self.archive_list();
        }
    }

    /// Save the history rows added since the last call. Clearing the history
    /// or dropping rows past its cap never reaches the file.
    pub(super) fn archive_rows(&mut self) {
        let a = &self.settings.history.archive;
        let fresh = collect_fresh_records(
            self.session.core.history(),
            self.session.core.danmaku(),
            &mut self.session.archive.seen,
            a.enabled,
            a.chat,
        );
        for record in fresh {
            self.archive_save(record);
        }
    }

    /// The History page came into view: its list may be stale.
    pub(super) fn archive_page_shown(&self) {
        self.archive_list();
    }

    pub(super) fn history_msg(&mut self, msg: HistoryMsg) {
        match msg {
            HistoryMsg::Listed(sessions) => {
                self.ui.settings_ui.archive.edit(|view| {
                    if view
                        .open
                        .as_ref()
                        .is_some_and(|open| !sessions.iter().any(|s| &s.name == open))
                    {
                        view.close();
                    }
                    view.sessions = sessions;
                });
            }
            HistoryMsg::Open(None) => {
                self.ui.settings_ui.archive.edit(|view| view.close());
            }
            HistoryMsg::Earlier => {
                self.ui.settings_ui.archive.edit(|view| view.earlier());
            }
            HistoryMsg::Open(Some(name)) => {
                let dir = self.archive_dir();
                background("history-load", &self.ctx, move || {
                    let records = archive::load(&dir, &name).map_err(|e| e.to_string());
                    let assets = records
                        .as_deref()
                        .map(archive::record_assets)
                        .unwrap_or_default();
                    Msg::History(HistoryMsg::Loaded {
                        name,
                        records,
                        assets,
                    })
                });
            }
            HistoryMsg::Loaded {
                name,
                records,
                assets,
            } => match records {
                Ok(records) => {
                    self.ui
                        .settings_ui
                        .archive
                        .edit(|view| view.open(name, records));
                    // Archived rich records can reference cached chat images;
                    // resolve the pre-extracted URLs before the viewer renders.
                    self.ensure_urls(assets);
                }
                Err(message) => {
                    let text = self
                        .ui
                        .tr("history-saved-failed", &[("message", message.into())]);
                    self.notice(text, true);
                }
            },
            HistoryMsg::Export(format) => {
                if let Some(name) = self.ui.settings_ui.archive.get_untracked().open.clone() {
                    self.session.archive.export = Some(name);
                    self.pick(FileTarget::ExportHistory(format));
                }
            }
            HistoryMsg::Exported(result) => {
                let text = match &result {
                    Ok(path) => self.ui.tr(
                        "history-saved-exported",
                        &[("path", path.display().to_string().into())],
                    ),
                    Err(message) => self.ui.tr(
                        "history-saved-failed",
                        &[("message", message.clone().into())],
                    ),
                };
                self.notice(text, result.is_err());
            }
            HistoryMsg::Delete(name) => {
                let dir = self.archive_dir();
                let Some(path) = archive::path(&dir, &name) else {
                    return;
                };
                // The next line starts a new file rather than reviving this one.
                if self.session.archive.file.as_ref() == Some(&path) {
                    self.session.archive.file = None;
                }
                let ctx = self.ctx.clone();
                let err_text = self.ui.now_t("err-archive-delete");
                background("history-delete", &self.ctx, move || {
                    if let Err(e) = std::fs::remove_file(&path) {
                        nanatype_diag::report!(crate::diag::PERSIST_FAILED; "{}: {e}", path.display());
                        ctx.dispatch(Msg::Notice {
                            text: format!("{err_text}: {e}"),
                            error: true,
                            source: crate::msg::NoticeSource::Persist,
                        });
                    }
                    Msg::History(HistoryMsg::Listed(archive::list(&dir)))
                });
            }
            HistoryMsg::OpenFolder => {
                let dir = self.archive_dir();
                let _ = std::fs::create_dir_all(&dir);
                crate::shell::reveal(&dir);
            }
        }
    }

    /// The save dialog of a history export: the open session's file name.
    pub(super) fn archive_export_name(&self, format: Format) -> String {
        let name = self.session.archive.export.clone().unwrap_or_default();
        format!("NanaType {name}.{}", format.ext())
    }

    /// Write the session the dialog was opened for to `path`.
    pub(super) fn archive_export(&mut self, format: Format, path: PathBuf) {
        let Some(name) = self.session.archive.export.take() else {
            return;
        };
        let dir = self.archive_dir();
        background("history-export", &self.ctx, move || {
            let result = archive::load(&dir, &name)
                .and_then(|records| std::fs::write(&path, format.render(&records, offset())))
                .map(|()| path)
                .map_err(|e| e.to_string());
            Msg::History(HistoryMsg::Exported(result))
        });
    }
}

fn collect_fresh_records(
    history: &std::collections::VecDeque<std::sync::Arc<nanatype_core::HistoryRow>>,
    danmaku: &std::collections::VecDeque<std::sync::Arc<nanatype_core::HistoryRow>>,
    seen: &mut Option<u64>,
    enabled: bool,
    include_chat: bool,
) -> Vec<Record> {
    let newest = [history.back(), danmaku.back()]
        .into_iter()
        .flatten()
        .map(|r| r.key)
        .max();
    let prev_seen = *seen;
    if let Some(newest) = newest {
        *seen = Some(prev_seen.map_or(newest, |k| k.max(newest)));
    }
    if !enabled {
        return Vec::new();
    }
    let mut rows: Vec<_> = history
        .iter()
        .rev()
        .take_while(|row| prev_seen.is_none_or(|k| row.key > k))
        .chain(
            danmaku
                .iter()
                .rev()
                .take_while(|row| prev_seen.is_none_or(|k| row.key > k)),
        )
        .filter(|row| row.item.kind == SourceKind::Typewriter || include_chat)
        .collect();
    rows.sort_by_key(|row| row.key);
    rows.into_iter().map(|row| Record::of(&row.item)).collect()
}

#[cfg(test)]
mod tests {
    use super::collect_fresh_records;
    use nanatype_core::HistoryRow;
    use nanatype_model::{Document, HistoryItem, SourceId, SourceKind};
    use std::collections::VecDeque;
    use std::sync::Arc;

    fn row(key: u64, kind: SourceKind, text: &str) -> Arc<HistoryRow> {
        Arc::new(HistoryRow {
            key,
            item: HistoryItem {
                source: if kind == SourceKind::Typewriter {
                    SourceId::local()
                } else {
                    SourceId("blivechat".into())
                },
                kind,
                line: None,
                author: "nana".into(),
                avatar: None,
                doc: Document::plain(text),
                at: key * 1000,
                uid: None,
                reply: None,
                event: None,
            },
            reveal: None,
        })
    }

    #[test]
    fn tail_scan_collects_only_unseen_rows_in_key_order_and_advances_cursor_when_disabled() {
        let mut history = VecDeque::from([row(1, SourceKind::Typewriter, "h1")]);
        let mut danmaku = VecDeque::from([row(2, SourceKind::Chat, "d2")]);
        let mut seen = None;

        // While disabled, cursor still advances in O(1) and nothing is returned.
        let skipped = collect_fresh_records(&history, &danmaku, &mut seen, false, true);
        assert!(skipped.is_empty());
        assert_eq!(seen, Some(2));

        // Enabling later does not backfill previously skipped rows; only new tail rows export.
        history.push_back(row(4, SourceKind::Typewriter, "h4"));
        danmaku.push_back(row(3, SourceKind::Chat, "d3"));
        danmaku.push_back(row(5, SourceKind::Chat, "d5"));
        let fresh = collect_fresh_records(&history, &danmaku, &mut seen, true, true);
        let texts: Vec<_> = fresh.iter().map(|r| r.text.as_str()).collect();
        assert_eq!(texts, ["d3", "h4", "d5"]);
        assert_eq!(seen, Some(5));

        // Subsequent call with no new rows returns empty.
        assert!(collect_fresh_records(&history, &danmaku, &mut seen, true, true).is_empty());
    }
}
