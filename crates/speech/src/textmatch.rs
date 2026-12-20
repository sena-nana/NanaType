//! Text matching: find the words of a list in a piece of text.
//!
//! One building block for every place that looks for words: the speech
//! style profile today, replacements on recognised speech or chat read
//! aloud later. Auto-match in the input box uses regular expressions
//! instead (`nanatype_markup::rules`). Matching is forgiving the way people
//! dodge filters:
//!
//! - width and case fold, so `ＡＢＣ`, `abc` and `ABC` are one word;
//! - with [`Options::skip_symbols`], spaces and punctuation typed between the
//!   characters of a word are looked through (`敏*感` still matches `敏感`);
//! - a word made only of ASCII letters and digits matches whole words, so
//!   `ass` does not fire inside `class`. Other words (Chinese, Japanese)
//!   match anywhere, as those scripts have no spaces between words.
//!
//! Hits come back as byte ranges of the original text.

use std::ops::Range;

use aho_corasick::{AhoCorasick, AhoCorasickBuilder, MatchKind};

/// How the words are looked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Options {
    /// Look through spaces and punctuation between a word's characters.
    pub skip_symbols: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self { skip_symbols: true }
    }
}

/// One word found in the text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    /// Byte range in the text searched, from the word's first character to
    /// its last (symbols skipped inside it included).
    pub range: Range<usize>,
    /// Index of the word in the list the matcher was built from.
    pub word: usize,
}

/// A compiled word list. Cheap to search; build it again when the list
/// changes.
#[derive(Clone)]
pub struct Matcher {
    ac: Option<AhoCorasick>,
    /// The list as given, by index.
    words: Vec<String>,
    /// For each searchable pattern: its word, and whether it matches whole
    /// ASCII words only.
    patterns: Vec<(usize, bool)>,
    options: Options,
}

impl std::fmt::Debug for Matcher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Matcher")
            .field("words", &self.words.len())
            .field("options", &self.options)
            .finish()
    }
}

impl Default for Matcher {
    fn default() -> Self {
        Self::new(std::iter::empty::<&str>(), Options::default())
    }
}

impl PartialEq for Matcher {
    fn eq(&self, other: &Self) -> bool {
        self.words == other.words && self.options == other.options
    }
}

impl Matcher {
    /// A matcher for `words`. Words that fold to nothing (blank, or only
    /// symbols when they are skipped) are kept in the list but never match.
    pub fn new<I, S>(words: I, options: Options) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let words: Vec<String> = words.into_iter().map(|w| w.as_ref().to_owned()).collect();
        let mut folded = Vec::new();
        let mut patterns = Vec::new();
        for (i, word) in words.iter().enumerate() {
            let f = fold(word, options.skip_symbols).text;
            if f.is_empty() {
                continue;
            }
            let ascii_word = f.chars().all(|c| c.is_ascii_alphanumeric());
            folded.push(f);
            patterns.push((i, ascii_word));
        }
        let ac = (!folded.is_empty()).then(|| {
            AhoCorasickBuilder::new()
                .match_kind(MatchKind::LeftmostLongest)
                .build(&folded)
                .expect("plain string patterns always build")
        });
        Self {
            ac,
            words,
            patterns,
            options,
        }
    }

    /// The list this matcher was built from.
    pub fn words(&self) -> &[String] {
        &self.words
    }

    /// No word can match.
    pub fn is_empty(&self) -> bool {
        self.ac.is_none()
    }

    /// Every word in `text`, left to right, longest first where two start at
    /// the same place, never overlapping.
    pub fn find(&self, text: &str) -> Vec<Hit> {
        let Some(ac) = &self.ac else {
            return Vec::new();
        };
        let folded = fold(text, self.options.skip_symbols);
        let mut hits = Vec::new();
        for m in ac.find_iter(&folded.text) {
            let (word, ascii_word) = self.patterns[m.pattern().as_usize()];
            let start = folded.origin[m.start()];
            // The last folded byte's character ends where the next begins.
            let last = folded.origin[m.end() - 1];
            let end = last + text[last..].chars().next().map_or(0, char::len_utf8);
            if ascii_word && !whole_word(text, start..end) {
                continue;
            }
            hits.push(Hit {
                range: start..end,
                word,
            });
        }
        hits
    }

    /// Whether any word is in `text`.
    pub fn is_match(&self, text: &str) -> bool {
        !self.find(text).is_empty()
    }

    /// The distinct words found in `text`, as the list spells them, in the
    /// order first found.
    pub fn found_words(&self, text: &str) -> Vec<&str> {
        let mut seen = Vec::new();
        for hit in self.find(text) {
            let word = self.words[hit.word].as_str();
            if !seen.contains(&word) {
                seen.push(word);
            }
        }
        seen
    }

    /// `text` with every hit replaced by what `with` makes of it (given the
    /// hit and the text it covers).
    pub fn replace(&self, text: &str, mut with: impl FnMut(&Hit, &str) -> String) -> String {
        let mut out = String::with_capacity(text.len());
        let mut at = 0;
        for hit in self.find(text) {
            out.push_str(&text[at..hit.range.start]);
            out.push_str(&with(&hit, &text[hit.range.clone()]));
            at = hit.range.end;
        }
        out.push_str(&text[at..]);
        out
    }
}

/// `range` of `text` is not part of a longer ASCII word.
fn whole_word(text: &str, range: Range<usize>) -> bool {
    let word_char = |c: char| c.is_ascii_alphanumeric() || is_fullwidth_alnum(c);
    let before = text[..range.start].chars().next_back();
    let after = text[range.end..].chars().next();
    !before.is_some_and(word_char) && !after.is_some_and(word_char)
}

fn is_fullwidth_alnum(c: char) -> bool {
    matches!(c, '０'..='９' | 'Ａ'..='Ｚ' | 'ａ'..='ｚ')
}

/// Text as it is matched, with where each of its bytes came from.
struct Folded {
    text: String,
    /// For each byte of `text`, the byte offset in the original of the
    /// character it was folded from.
    origin: Vec<usize>,
}

/// Fold width and case, and drop what is skipped.
fn fold(text: &str, skip_symbols: bool) -> Folded {
    let mut out = Folded {
        text: String::with_capacity(text.len()),
        origin: Vec::with_capacity(text.len()),
    };
    for (at, c) in text.char_indices() {
        for lower in narrow(c).to_lowercase() {
            if skip_symbols && skippable(lower) {
                continue;
            }
            out.text.push(lower);
            out.origin.extend(std::iter::repeat_n(at, lower.len_utf8()));
        }
    }
    out
}

/// Full-width ASCII and the ideographic space as their plain forms.
fn narrow(c: char) -> char {
    match c {
        '\u{3000}' => ' ',
        '\u{FF01}'..='\u{FF5E}' => char::from_u32(c as u32 - 0xFEE0).unwrap_or(c),
        _ => c,
    }
}

/// Spaces, punctuation and symbols: what people type between characters to
/// get a word past a filter. Letters, digits and ideographs never are.
fn skippable(c: char) -> bool {
    !c.is_alphanumeric()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(list: &[&str], text: &str) -> Vec<String> {
        Matcher::new(list, Options::default())
            .found_words(text)
            .into_iter()
            .map(str::to_owned)
            .collect()
    }

    #[test]
    fn chinese_words_match_anywhere() {
        assert_eq!(words(&["敏感"], "这句话很敏感啊"), ["敏感"]);
        assert!(words(&["敏感"], "这句话很正常").is_empty());
    }

    #[test]
    fn symbols_typed_inside_a_word_are_looked_through() {
        assert_eq!(words(&["敏感"], "很敏 * 感"), ["敏感"]);
        assert_eq!(words(&["敏感"], "敏、感"), ["敏感"]);
        let strict = Matcher::new(
            ["敏感"],
            Options {
                skip_symbols: false,
            },
        );
        assert!(strict.find("敏*感").is_empty());
        assert!(!strict.find("敏感").is_empty());
    }

    #[test]
    fn width_and_case_fold() {
        assert_eq!(words(&["NG"], "これはＮｇワード"), ["NG"]);
        assert!(words(&["NG"], "ＫＩＮＧ").is_empty(), "inside a word");
        assert_eq!(words(&["abc"], "ＡＢＣ!"), ["abc"]);
    }

    #[test]
    fn ascii_words_match_whole_words_only() {
        assert!(words(&["ass"], "a classic pass").is_empty());
        assert_eq!(words(&["ass"], "what an ASS."), ["ass"]);
        // Next to Chinese counts as a word boundary.
        assert_eq!(words(&["ass"], "你ass"), ["ass"]);
    }

    #[test]
    fn hits_map_back_to_the_original_text() {
        let m = Matcher::new(["敏感", "词"], Options::default());
        let text = "a敏-感b词";
        let hits = m.find(text);
        assert_eq!(&text[hits[0].range.clone()], "敏-感");
        assert_eq!(&text[hits[1].range.clone()], "词");
        assert_eq!(hits[1].word, 1);
    }

    #[test]
    fn the_longest_word_wins_and_hits_never_overlap() {
        let m = Matcher::new(["敏感", "敏感词"], Options::default());
        let hits = m.find("敏感词敏感");
        assert_eq!(hits.iter().map(|h| h.word).collect::<Vec<_>>(), [1, 0]);
    }

    #[test]
    fn found_words_are_distinct_and_spelled_as_listed() {
        assert_eq!(words(&["Bad", "坏"], "bad 坏 BAD 坏"), ["Bad", "坏"]);
    }

    #[test]
    fn blank_and_symbol_only_words_never_match() {
        let m = Matcher::new(["", "  ", "***"], Options::default());
        assert!(m.is_empty());
        assert!(m.find("*** anything").is_empty());
        assert_eq!(m.words().len(), 3);
        assert!(Matcher::default().find("x").is_empty());
    }

    #[test]
    fn replace_rewrites_each_hit() {
        let m = Matcher::new(["敏感"], Options::default());
        let out = m.replace("很敏*感的话", |_, hit| "□".repeat(hit.chars().count()));
        assert_eq!(out, "很□□□的话");
    }

    #[test]
    fn case_folding_that_changes_length_still_maps_back() {
        // 'İ' lowercases to two characters.
        let m = Matcher::new(["i̇x"], Options::default());
        let text = "İx";
        let hits = m.find(text);
        assert_eq!(hits.len(), 1);
        assert_eq!(&text[hits[0].range.clone()], "İx");
    }
}
