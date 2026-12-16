//! A script: long text cut into lines that are sent one at a time.
//!
//! [`split`] comes directly from [`nanatype_markup::split`].

use serde::{Deserialize, Serialize};

pub use nanatype_markup::split::{LONG_LINE_CHARS, Piece, SplitRules, split};

/// Whether a line was said.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LineState {
    #[default]
    Pending,
    Sent,
    Skipped,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScriptLine {
    pub markup: String,
    #[serde(default)]
    pub paragraph: bool,
    #[serde(default)]
    pub state: LineState,
    /// It was changed in the editor before it was sent.
    #[serde(default)]
    pub edited: bool,
}

/// A script and how far it has been read. `cursor` is the line the editor
/// holds next; past the last line, the script is finished.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Script {
    pub title: String,
    /// The text as it was imported, to edit again.
    pub source: String,
    pub rules: SplitRules,
    pub lines: Vec<ScriptLine>,
    pub cursor: usize,
}

impl Script {
    pub fn new(title: String, source: String, rules: SplitRules) -> Self {
        let lines = split(&source, &rules)
            .into_iter()
            .map(|p| ScriptLine {
                markup: p.markup,
                paragraph: p.paragraph,
                state: LineState::Pending,
                edited: false,
            })
            .collect();
        Self {
            title,
            source,
            rules,
            lines,
            cursor: 0,
        }
    }

    /// Repair a cursor from an edited or older file.
    pub fn sanitize(&mut self) {
        self.cursor = self.cursor.min(self.lines.len());
    }

    pub fn current(&self) -> Option<&ScriptLine> {
        self.lines.get(self.cursor)
    }

    pub fn is_finished(&self) -> bool {
        self.cursor >= self.lines.len()
    }

    /// The current line went out (`edited`: changed first); hold the next.
    pub fn sent(&mut self, edited: bool) {
        if let Some(line) = self.lines.get_mut(self.cursor) {
            line.state = LineState::Sent;
            line.edited |= edited;
            self.cursor += 1;
        }
    }

    /// Pass over the current line without sending it.
    pub fn skip(&mut self) {
        if let Some(line) = self.lines.get_mut(self.cursor) {
            if line.state == LineState::Pending {
                line.state = LineState::Skipped;
            }
            self.cursor += 1;
        }
    }

    /// Hold the line before the current one again. What was sent stays sent.
    pub fn back(&mut self) -> bool {
        if self.cursor == 0 {
            return false;
        }
        self.cursor -= 1;
        true
    }

    pub fn jump(&mut self, index: usize) {
        self.cursor = index.min(self.lines.len());
    }

    /// Read it again from the first line.
    pub fn restart(&mut self) {
        self.cursor = 0;
        for line in &mut self.lines {
            line.state = LineState::Pending;
            line.edited = false;
        }
    }

    pub fn sent_count(&self) -> usize {
        self.lines
            .iter()
            .filter(|l| l.state == LineState::Sent)
            .count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn script_moves_line_by_line() {
        let mut s = Script::new("t".into(), "一。二。三。".into(), SplitRules::default());
        assert_eq!(s.current().unwrap().markup, "一。");
        s.sent(true);
        s.skip();
        assert_eq!(s.current().unwrap().markup, "三。");
        assert!(s.back());
        assert_eq!(s.lines[1].state, LineState::Skipped);
        s.sent(false);
        assert_eq!(s.lines[1].state, LineState::Sent);
        assert!(s.lines[0].edited && !s.lines[1].edited);
        s.sent(false);
        assert!(s.is_finished() && s.current().is_none());
        s.sent(false);
        assert_eq!(s.cursor, 3);
        assert_eq!(s.sent_count(), 3);
        s.restart();
        assert_eq!((s.cursor, s.sent_count()), (0, 0));
        s.jump(99);
        assert!(s.is_finished());
        let json = serde_json::to_string(&s).unwrap();
        let mut back: Script = serde_json::from_str(&json).unwrap();
        back.cursor = 42;
        back.sanitize();
        assert_eq!(back.cursor, 3);
    }
}
