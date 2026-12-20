//! Script: the editor holds the script's next line, the window lists what
//! follows, and every send loads the line after it. It is a switch of its own
//! (`general.script`), on top of either input mode.
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::App;
use crate::msg::{FileTarget, ScriptMsg};
use nanatype_core::script::{LineState, Script, SplitRules};

/// The largest script file read from disk.
const MAX_FILE_BYTES: u64 = 4 * 1024 * 1024;
/// Characters of the first line a pasted script is named after.
const TITLE_CHARS: usize = 16;

#[derive(Default)]
pub struct ScriptSession {
    script: Option<Script>,
    /// Each line's text without tags, for the window's lists.
    texts: Vec<String>,
    /// The editor holds the current line as it was loaded, changed or not.
    /// Emptying the editor or recalling another line into it clears this, so
    /// a line typed in between is sent without moving through the script.
    loaded: bool,
}

/// What the input window shows of the script.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct View {
    pub title: String,
    pub lines: Vec<LineView>,
    /// The line the editor holds next; `lines.len()` once all are read.
    pub cursor: usize,
    pub sent: usize,
    /// The editor holds the current line; otherwise it holds something
    /// typed in between, and the current line loads after it is sent.
    pub loaded: bool,
}

impl View {
    pub fn finished(&self) -> bool {
        self.cursor >= self.lines.len()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct LineView {
    pub text: String,
    pub paragraph: bool,
    pub state: LineState,
}

/// The import form while it is open.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Form {
    pub title: String,
    pub source: String,
    pub rules: SplitRules,
    /// Bumped when the text is replaced from outside the field (a file), so
    /// the field takes it.
    pub revision: u64,
}

impl Form {
    /// The form's title, or the start of its first line.
    pub fn effective_title(&self) -> String {
        let title = self.title.trim();
        if !title.is_empty() {
            return title.to_owned();
        }
        let first = self
            .source
            .lines()
            .map(str::trim)
            .find(|l| !l.is_empty())
            .unwrap_or_default();
        let plain = nanatype_markup::parse(first).doc.plain_text();
        let mut out: String = plain.chars().take(TITLE_CHARS).collect();
        if plain.chars().count() > TITLE_CHARS {
            out.push('…');
        }
        out
    }
}

fn plain(markup: &str) -> String {
    nanatype_markup::parse(markup)
        .doc
        .plain_text()
        .replace(['\r', '\n'], " ")
}

impl App {
    fn script_path(&self) -> PathBuf {
        self.shell.paths.config.join("script.json")
    }

    fn script_mode(&self) -> bool {
        self.settings.general.script
    }

    fn set_script_mode(&mut self, on: bool) {
        self.settings_msg(crate::msg::SettingsMsg::SetScript(on));
    }

    /// Read the script left from the last run; with script on, load its line.
    pub(super) fn restore_script(&mut self) {
        let loaded: Option<Script> = nanatype_settings::load_json(&self.script_path()).value;
        if let Some(mut script) = loaded.filter(|s| !s.lines.is_empty()) {
            script.sanitize();
            self.set_script(Some(script));
        }
        if self.script_mode() && self.session.core.draft().is_blank() {
            self.script_load_current();
        }
        self.publish_script();
    }

    fn set_script(&mut self, script: Option<Script>) {
        let s = &mut self.session.script;
        s.texts = script
            .iter()
            .flat_map(|s| s.lines.iter().map(|l| plain(&l.markup)))
            .collect();
        s.script = script;
        s.loaded = false;
    }

    fn save_script(&self) {
        match &self.session.script.script {
            Some(script) => self.shell.persist.json(self.script_path(), script),
            None => self.shell.persist.remove(self.script_path()),
        }
    }

    pub(crate) fn publish_script(&self) {
        let view = self.session.script.script.as_ref().map(|s| {
            Arc::new(View {
                title: s.title.clone(),
                lines: s
                    .lines
                    .iter()
                    .zip(&self.session.script.texts)
                    .map(|(l, text)| LineView {
                        text: text.clone(),
                        paragraph: l.paragraph,
                        state: l.state,
                    })
                    .collect(),
                cursor: s.cursor,
                sent: s.sent_count(),
                loaded: self.session.script.loaded,
            })
        });
        if self.ui.input.script.with_untracked(|v| *v != view) {
            self.ui.input.script.set(view);
        }
    }

    /// The editor holds the current line: whether it was changed there.
    pub(super) fn script_line_in_editor(&self) -> Option<bool> {
        if !self.script_mode() || !self.session.script.loaded {
            return None;
        }
        let line = self.session.script.script.as_ref()?.current()?;
        Some(nanatype_markup::parse(&line.markup).doc != *self.session.core.draft())
    }

    /// Called for every command before it runs.
    pub(super) fn script_before(&mut self, cmd: &nanatype_core::Cmd) {
        use nanatype_core::Cmd;
        let leaves = match cmd {
            Cmd::Recall(_) => true,
            Cmd::DraftChanged(doc) => doc.is_blank(),
            _ => false,
        };
        if leaves && self.session.script.loaded {
            self.session.script.loaded = false;
            self.publish_script();
        }
    }

    /// A send went out: `line` is [`Self::script_line_in_editor`] from just
    /// before it. Move on, and give the emptied editor the next line.
    pub(super) fn script_sent(&mut self, line: Option<bool>) {
        if !self.script_mode() {
            return;
        }
        if let (Some(edited), Some(script)) = (line, self.session.script.script.as_mut()) {
            script.sent(edited);
            self.save_script();
        }
        self.session.script.loaded = false;
        if self.session.core.draft().is_blank() {
            self.script_load_current();
        }
        self.publish_script();
    }

    /// Put the current line in the editor.
    fn script_load_current(&mut self) {
        let markup = self
            .session
            .script
            .script
            .as_ref()
            .and_then(Script::current)
            .map(|l| l.markup.clone());
        match markup {
            Some(markup) => {
                self.load_markup_draft(&markup);
                self.session.script.loaded = true;
            }
            None => {
                if self.session.script.loaded {
                    self.set_draft(nanatype_model::Document::new(), Default::default());
                }
                self.session.script.loaded = false;
            }
        }
    }

    /// After the cursor moved: show the new line, unless the editor holds
    /// something the user wrote.
    fn script_moved(&mut self) {
        if self.session.script.loaded || self.session.core.draft().is_blank() {
            self.script_load_current();
        }
        self.save_script();
        self.publish_script();
    }

    /// The editor still holds the line exactly as it was loaded.
    fn editor_holds_unchanged_line(&self) -> bool {
        self.script_line_in_editor() == Some(false)
    }

    pub(super) fn script_mode_changed(&mut self) {
        if self.script_mode() {
            self.shell.windows.open_script();
            self.mark_dirty(crate::app::AppDirty::WINDOWS);
            if self.session.script.script.is_none() {
                self.open_script_form(false);
            } else if self.session.core.draft().is_blank() {
                self.script_load_current();
            }
        } else {
            self.shell.windows.close_script();
            self.mark_dirty(crate::app::AppDirty::WINDOWS);
            // Leaving: an untouched line goes; anything typed stays.
            let unchanged = self.session.script.loaded
                && self
                    .session
                    .script
                    .script
                    .as_ref()
                    .and_then(Script::current)
                    .is_some_and(|l| {
                        nanatype_markup::parse(&l.markup).doc == *self.session.core.draft()
                    });
            if unchanged {
                self.set_draft(nanatype_model::Document::new(), Default::default());
            }
            self.session.script.loaded = false;
            self.ui.input.script_form.set(None);
        }
        self.publish_script();
    }

    fn open_script_form(&mut self, edit: bool) {
        let previous = self
            .ui
            .input
            .script_form
            .with_untracked(|f| f.as_ref().map_or(0, |f| f.revision));
        let form = match (&self.session.script.script, edit) {
            (Some(s), true) => Form {
                title: s.title.clone(),
                source: s.source.clone(),
                rules: s.rules,
                revision: previous + 1,
            },
            _ => Form {
                revision: previous + 1,
                ..Default::default()
            },
        };
        self.ui.input.script_form.set(Some(Arc::new(form)));
    }

    fn start_script(&mut self) {
        let Some(form) = self.ui.input.script_form.get_untracked() else {
            return;
        };
        let script = Script::new(form.effective_title(), form.source.clone(), form.rules);
        if script.lines.is_empty() {
            return;
        }
        let was_loaded = self.editor_holds_unchanged_line();
        self.set_script(Some(script));
        self.ui.input.script_form.set(None);
        self.save_script();
        if !self.script_mode() {
            self.set_script_mode(true);
        }
        // Starting is asked for: the first line replaces an untouched line or
        // an empty editor, and anything else the user wrote stays.
        if was_loaded || self.session.core.draft().is_blank() {
            self.script_load_current();
        }
        self.publish_script();
        self.draft.focus_editor = true;
    }

    fn close_script(&mut self) {
        if self.editor_holds_unchanged_line() {
            self.set_draft(nanatype_model::Document::new(), Default::default());
        }
        self.set_script(None);
        self.save_script();
        self.ui.input.script_form.set(None);
        self.publish_script();
        if self.script_mode() {
            self.set_script_mode(false);
        }
    }

    pub(super) fn script_file_chosen(&mut self, path: &Path) {
        let text = std::fs::metadata(path)
            .map_err(|e| e.to_string())
            .and_then(|m| {
                if m.len() > MAX_FILE_BYTES {
                    Err(self.ui.now_t("script-file-too-large"))
                } else {
                    std::fs::read(path).map_err(|e| e.to_string())
                }
            })
            .map(|bytes| {
                let text = String::from_utf8_lossy(&bytes).into_owned();
                text.trim_start_matches('\u{feff}').to_owned()
            });
        match text {
            Ok(source) => {
                let title = path
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let mut form = self
                    .ui
                    .input
                    .script_form
                    .get_untracked()
                    .map(|f| (*f).clone())
                    .unwrap_or_default();
                form.title = title;
                form.source = source;
                form.revision += 1;
                self.ui.input.script_form.set(Some(Arc::new(form)));
            }
            Err(e) => {
                let text = format!("{}: {e}", self.ui.now_t("script-file-failed"));
                self.notice(text, true);
            }
        }
    }

    pub(super) fn script_msg(&mut self, msg: ScriptMsg) {
        match msg {
            ScriptMsg::OpenImport { edit } => {
                self.shell.windows.open_script();
                self.mark_dirty(crate::app::AppDirty::WINDOWS);
                self.open_script_form(edit);
            }
            ScriptMsg::CancelImport => {
                self.ui.input.script_form.set(None);
                if self.script_mode() && self.session.script.script.is_none() {
                    self.set_script_mode(false);
                }
            }
            ScriptMsg::PickFile => self.pick(FileTarget::ScriptFile),
            ScriptMsg::Start => self.start_script(),
            ScriptMsg::Close => self.close_script(),
            ScriptMsg::Fill => {
                if !self.script_mode()
                    || self
                        .session
                        .script
                        .script
                        .as_ref()
                        .is_none_or(Script::is_finished)
                {
                    return;
                }
                self.script_load_current();
                self.publish_script();
            }
            ScriptMsg::Back | ScriptMsg::Skip | ScriptMsg::Jump(_) | ScriptMsg::Restart => {
                if !self.script_mode() {
                    self.set_script_mode(true);
                }
                let Some(script) = self.session.script.script.as_mut() else {
                    return;
                };
                match msg {
                    ScriptMsg::Back => {
                        if !script.back() {
                            return;
                        }
                    }
                    ScriptMsg::Skip => {
                        if script.is_finished() {
                            return;
                        }
                        script.skip();
                    }
                    ScriptMsg::Jump(i) => script.jump(i),
                    _ => script.restart(),
                }
                self.script_moved();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pasted_script_is_named_after_its_first_words() {
        let form = Form {
            source: "\n\n  [b]大家晚上好[/b]，欢迎来到今晚的直播。\n第二行".into(),
            ..Default::default()
        };
        assert_eq!(form.effective_title(), "大家晚上好，欢迎来到今晚的直播。");
        let long = Form {
            source: "一二三四五六七八九十一二三四五六七八".into(),
            ..Default::default()
        };
        assert_eq!(long.effective_title(), "一二三四五六七八九十一二三四五六…");
        let named = Form {
            title: " 开场 ".into(),
            ..long
        };
        assert_eq!(named.effective_title(), "开场");
    }
}
