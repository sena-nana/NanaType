//! Cut raw markup sources into self-contained sentence pieces without losing
//! nested tags or quoted tag arguments.

use serde::{Deserialize, Serialize};

/// Where [`split`] ends a line. The full stop (`。` `．`) always does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SplitRules {
    /// `！` `？` (and Latin `!` `?` with [`Self::latin`]) end a line.
    pub question: bool,
    /// `……` and `...` end a line.
    pub ellipsis: bool,
    /// Every line break ends a line.
    pub line_break: bool,
    /// A blank line ends a line and starts a paragraph.
    pub blank_line: bool,
    /// Latin `.` (and `!` `?` with [`Self::question`]) end a line when no
    /// letter or digit follows; `3.14` and `Mr.` do not.
    pub latin: bool,
    /// A line already this many characters long is cut again at its next
    /// comma.
    pub long_at_comma: Option<u16>,
}

impl Default for SplitRules {
    fn default() -> Self {
        Self {
            question: true,
            ellipsis: false,
            line_break: false,
            blank_line: true,
            latin: true,
            long_at_comma: None,
        }
    }
}

/// The length [`SplitRules::long_at_comma`] offers.
pub const LONG_LINE_CHARS: u16 = 60;

/// One line [`split`] cut.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Piece {
    /// Markup that parses on its own.
    pub markup: String,
    /// A blank line comes before it.
    pub paragraph: bool,
    /// Characters it shows, tags and spaces aside.
    pub chars: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SplitKind {
    Char(char),
    Open(String),
    Close(String),
    Atom,
}

#[derive(Debug)]
struct Tok<'a> {
    kind: SplitKind,
    raw: &'a str,
}

/// The end of the tag that starts at `start` (`[`), past its `]`. Quoted
/// values may hold `]`.
fn tag_end(source: &str, start: usize) -> Option<usize> {
    let mut quoted = false;
    let mut escaped = false;
    for (i, c) in source[start + 1..].char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match c {
            '\\' if quoted => escaped = true,
            '"' => quoted = !quoted,
            ']' if !quoted => return Some(start + 1 + i + 1),
            '\n' if !quoted => return None,
            _ => {}
        }
    }
    None
}

fn tokens(source: &str) -> Vec<Tok<'_>> {
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(c) = source[i..].chars().next() {
        if c == '[' {
            if source[i + 1..].starts_with('[') {
                out.push(Tok {
                    kind: SplitKind::Char('['),
                    raw: &source[i..i + 2],
                });
                i += 2;
                continue;
            }
            if let Some(end) = tag_end(source, i) {
                let raw = &source[i..end];
                let inner = &raw[1..raw.len() - 1];
                let kind = if let Some(name) = inner.strip_prefix('/') {
                    SplitKind::Close(name.trim().to_ascii_lowercase())
                } else if inner.starts_with('@') {
                    SplitKind::Atom
                } else {
                    let name: String = inner
                        .chars()
                        .take_while(|c| !c.is_whitespace() && *c != '=')
                        .collect();
                    if name.is_empty() {
                        SplitKind::Atom
                    } else {
                        SplitKind::Open(name.to_ascii_lowercase())
                    }
                };
                out.push(Tok { kind, raw });
                i = end;
                continue;
            }
        }
        let len = c.len_utf8();
        out.push(Tok {
            kind: SplitKind::Char(c),
            raw: &source[i..i + len],
        });
        i += len;
    }
    out
}

/// Opening tags closed later on, and the closing tags that close them.
/// Everything else (`[wait=500]`, `[se=coin]`, a stray `[/b]`) stands alone.
fn paired(toks: &[Tok<'_>]) -> Vec<bool> {
    let mut paired = vec![false; toks.len()];
    let mut open: Vec<usize> = Vec::new();
    for (i, t) in toks.iter().enumerate() {
        match &t.kind {
            SplitKind::Open(_) => open.push(i),
            SplitKind::Close(name) => {
                if let Some(at) = open
                    .iter()
                    .rposition(|&o| matches!(&toks[o].kind, SplitKind::Open(n) if n == name))
                {
                    paired[open.remove(at)] = true;
                    paired[i] = true;
                }
            }
            _ => {}
        }
    }
    paired
}

fn is_closing_mark(c: char) -> bool {
    matches!(
        c,
        '」' | '』' | '”' | '’' | '）' | ')' | '】' | '〉' | '》' | '"' | '\'' | '］' | '｝'
    )
}

fn is_terminator(c: char) -> bool {
    matches!(c, '。' | '．' | '！' | '？' | '!' | '?' | '…' | '.')
}

fn is_comma(c: char) -> bool {
    matches!(c, '，' | ',' | '、' | '；' | ';')
}

/// Words a Latin `.` follows without ending the sentence.
const ABBREVIATIONS: &[&str] = &[
    "mr", "mrs", "ms", "dr", "prof", "st", "jr", "sr", "vs", "etc", "no", "vol", "fig",
];

struct Builder {
    out: Vec<Piece>,
    buf: String,
    /// Paired tags in effect: name and the opening tag as written.
    open: Vec<(String, String)>,
    chars: usize,
    paragraph: bool,
    /// The Latin word just written, for abbreviations.
    word: String,
}

impl Builder {
    fn push_char(&mut self, c: char, raw: &str) {
        if c.is_whitespace() {
            self.word.clear();
            if self.chars == 0 {
                return;
            }
        } else {
            self.chars += 1;
            if c.is_ascii_alphanumeric() || c == '.' {
                self.word.push(c);
            } else {
                self.word.clear();
            }
        }
        self.buf.push_str(raw);
    }

    fn push_tag(&mut self, tok: &Tok<'_>, paired: bool) {
        self.buf.push_str(tok.raw);
        if !paired {
            return;
        }
        match &tok.kind {
            SplitKind::Open(name) => self.open.push((name.clone(), tok.raw.to_owned())),
            SplitKind::Close(name) => {
                if let Some(at) = self.open.iter().rposition(|(n, _)| n == name) {
                    self.open.remove(at);
                }
            }
            _ => {}
        }
    }

    /// End the line here. Nothing shown yet: keep gathering, so a lone tag
    /// joins the line that follows it.
    fn cut(&mut self) {
        if self.chars == 0 {
            return;
        }
        let mut markup = self.buf.trim_end().to_owned();
        for (name, _) in self.open.iter().rev() {
            markup.push_str("[/");
            markup.push_str(name);
            markup.push(']');
        }
        self.out.push(Piece {
            markup,
            paragraph: self.paragraph,
            chars: self.chars,
        });
        self.buf.clear();
        for (_, raw) in &self.open {
            self.buf.push_str(raw);
        }
        self.chars = 0;
        self.paragraph = false;
        self.word.clear();
    }

    fn finish(mut self) -> Vec<Piece> {
        self.cut();
        // Tags after the last words belong to the last line.
        let rest = self.buf.trim();
        let reopened: String = self.open.iter().map(|(_, raw)| raw.as_str()).collect();
        if rest != reopened.trim()
            && let Some(last) = self.out.last_mut()
        {
            last.markup.push_str(rest);
        }
        self.out
    }
}

/// Cut `source` into lines at the ends of sentences.
pub fn split(source: &str, rules: &SplitRules) -> Vec<Piece> {
    let toks = tokens(source);
    let paired = paired(&toks);
    let mut b = Builder {
        out: Vec::new(),
        buf: String::new(),
        open: Vec::new(),
        chars: 0,
        paragraph: false,
        word: String::new(),
    };
    let next_char = |j: usize| match toks.get(j).map(|t| &t.kind) {
        Some(SplitKind::Char(c)) => Some(*c),
        _ => None,
    };
    let mut i = 0;
    while i < toks.len() {
        let tok = &toks[i];
        let c = match tok.kind {
            SplitKind::Char(c) => c,
            _ => {
                b.push_tag(tok, paired[i]);
                i += 1;
                continue;
            }
        };
        if c == '\r' {
            i += 1;
            continue;
        }
        if c == '\n' {
            let mut newlines = 0;
            let mut j = i;
            while let Some(w) = next_char(j).filter(|w| w.is_whitespace()) {
                newlines += usize::from(w == '\n');
                j += 1;
            }
            if newlines >= 2 && rules.blank_line {
                b.cut();
                b.paragraph = !b.out.is_empty();
            } else if rules.line_break {
                b.cut();
            } else if b.chars > 0 {
                for _ in 0..newlines.min(2) {
                    b.buf.push('\n');
                }
                b.word.clear();
            }
            i = j;
            continue;
        }
        if is_terminator(c) {
            let word = std::mem::take(&mut b.word);
            // The run of terminators, then closing quotes and closing tags.
            let mut run = String::new();
            let mut j = i;
            while let Some(t) = next_char(j).filter(|t| is_terminator(*t)) {
                run.push(t);
                b.push_char(t, toks[j].raw);
                j += 1;
            }
            loop {
                match toks.get(j).map(|t| &t.kind) {
                    Some(SplitKind::Char(q)) if is_closing_mark(*q) => {
                        b.push_char(*q, toks[j].raw);
                    }
                    Some(SplitKind::Close(_)) if paired[j] => b.push_tag(&toks[j], true),
                    _ => break,
                }
                j += 1;
            }
            let followed_by_word = next_char(j).is_some_and(|n| n.is_ascii_alphanumeric());
            if ends_sentence(&run, &word, followed_by_word, rules) {
                b.cut();
            }
            i = j;
            continue;
        }
        b.push_char(c, tok.raw);
        if is_comma(c)
            && rules
                .long_at_comma
                .is_some_and(|n| b.chars >= usize::from(n))
        {
            b.cut();
        }
        i += 1;
    }
    b.finish()
}

fn ends_sentence(run: &str, word: &str, followed_by_word: bool, rules: &SplitRules) -> bool {
    let full_stop = run.contains(['。', '．']);
    let question = run.contains(['！', '？'])
        || (rules.latin && !followed_by_word && run.contains(['!', '?']));
    let dots = run.chars().filter(|&c| c == '.').count();
    let latin_stop = rules.latin
        && dots == 1
        && !followed_by_word
        && !word.contains('.')
        && !ABBREVIATIONS.contains(&word.to_ascii_lowercase().as_str());
    let ellipsis = run.contains('…') || dots >= 2;
    full_stop || latin_stop || (rules.question && question) || (rules.ellipsis && ellipsis)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cut(source: &str) -> Vec<String> {
        cut_with(source, &SplitRules::default())
    }

    fn cut_with(source: &str, rules: &SplitRules) -> Vec<String> {
        split(source, rules).into_iter().map(|p| p.markup).collect()
    }

    #[test]
    fn sentence_ends_cut_and_spaces_between_drop() {
        assert_eq!(
            cut("大家好。今天也来了！真的吗？  还有一句"),
            ["大家好。", "今天也来了！", "真的吗？", "还有一句"]
        );
        let no_questions = SplitRules {
            question: false,
            ..Default::default()
        };
        assert_eq!(cut_with("真的吗？好。", &no_questions), ["真的吗？好。"]);
    }

    #[test]
    fn closing_quotes_and_repeated_marks_stay_with_their_sentence() {
        assert_eq!(
            cut("他说：“好。”然后走了。「真的？！」嗯。"),
            ["他说：“好。”", "然后走了。", "「真的？！」", "嗯。"]
        );
    }

    #[test]
    fn paired_tags_close_at_a_cut_and_open_again_after_it() {
        assert_eq!(
            cut("[b]第一句。第二句[/b]。第三句"),
            ["[b]第一句。[/b]", "[b]第二句[/b]。", "第三句"]
        );
        assert_eq!(
            cut("[color=#e86a92][wave]一。二。[/wave][/color]三。"),
            [
                "[color=#e86a92][wave]一。[/wave][/color]",
                "[color=#e86a92][wave]二。[/wave][/color]",
                "三。"
            ]
        );
        // A closing tag right after the full stop is absorbed, not reopened.
        assert_eq!(cut("[b]强调。[/b]普通。"), ["[b]强调。[/b]", "普通。"]);
        for line in cut("[b]第一句。第二句[/b]。[i]三[/i]。") {
            let parsed = crate::parse(&line);
            assert!(
                parsed.diagnostics.is_empty(),
                "{line}: {:?}",
                parsed.diagnostics
            );
        }
    }

    #[test]
    fn single_tags_stay_where_they_were_written() {
        assert_eq!(
            cut("停一下[wait=500]再说。[se=coin]好的。完。[se=end]"),
            ["停一下[wait=500]再说。", "[se=coin]好的。", "完。[se=end]"]
        );
        // A stray closing tag and a header are kept as written.
        assert_eq!(
            cut("[@auto=1500]开场。多余[/b]的。"),
            ["[@auto=1500]开场。", "多余[/b]的。"]
        );
    }

    #[test]
    fn literal_brackets_and_quoted_values_are_not_tags_to_cut_inside() {
        assert_eq!(cut("数组[[0]。下一句。"), ["数组[[0]。", "下一句。"]);
        assert_eq!(
            cut("[font=\"A. B\"]字。[/font]后。"),
            ["[font=\"A. B\"]字。[/font]", "后。"]
        );
    }

    #[test]
    fn latin_periods_skip_numbers_and_abbreviations() {
        assert_eq!(
            cut("Hello Mr. Smith. It costs 3.14 dollars! Wow... ok. e.g. this one."),
            [
                "Hello Mr. Smith.",
                "It costs 3.14 dollars!",
                "Wow... ok.",
                "e.g. this one."
            ]
        );
        let cjk_only = SplitRules {
            latin: false,
            ..Default::default()
        };
        assert_eq!(cut_with("One. Two.", &cjk_only), ["One. Two."]);
    }

    #[test]
    fn blank_lines_start_paragraphs_and_single_breaks_are_optional() {
        let pieces = split("一。\n\n  二。\n三\n四。", &SplitRules::default());
        let lines: Vec<_> = pieces.iter().map(|p| p.markup.as_str()).collect();
        assert_eq!(lines, ["一。", "二。", "三\n四。"]);
        assert_eq!(
            pieces.iter().map(|p| p.paragraph).collect::<Vec<_>>(),
            [false, true, false]
        );
        let every = SplitRules {
            line_break: true,
            ..Default::default()
        };
        assert_eq!(cut_with("三\r\n四。", &every), ["三", "四。"]);
    }

    #[test]
    fn ellipses_cut_only_when_asked() {
        assert_eq!(cut("嗯……好吧。"), ["嗯……好吧。"]);
        let rules = SplitRules {
            ellipsis: true,
            ..Default::default()
        };
        assert_eq!(cut_with("嗯……好吧。", &rules), ["嗯……", "好吧。"]);
    }

    #[test]
    fn long_lines_cut_again_at_a_comma() {
        let rules = SplitRules {
            long_at_comma: Some(6),
            ..Default::default()
        };
        assert_eq!(
            cut_with("一二三，四五六七，八九。短，句。", &rules),
            ["一二三，四五六七，", "八九。", "短，句。"]
        );
        let pieces = split("一二三，四五六七，八九。", &rules);
        assert_eq!(pieces[0].chars, 9);
    }
}
