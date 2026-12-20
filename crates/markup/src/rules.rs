//! Auto-match rules: regular expressions that dress the text they find.
//!
//! Each rule pairs a pattern with a look written as opening markup tags
//! (`[color=#e86a92][shake]`). When a line is sent, every stretch of its
//! text a pattern matches takes that look, as if the tags had been typed
//! around it. A rule can also ask the input box to point its matches out
//! while typing.
//!
//! - What the user typed wins: a rule only fills in attributes the text does
//!   not set itself, and an earlier rule wins over a later one.
//! - Patterns run over each paragraph's text. Pictures, mentions and ruby
//!   break the text in two; point markers (`[wait]`, `[se]`…) do not.
//! - Empty matches dress nothing.

use std::ops::Range;

use nanatype_model::{Document, Effects, Inline, Pace, Style, TextRun};
use regex::{Regex, RegexBuilder};

/// Compiled size the regex engine may use for one pattern.
const REGEX_SIZE_LIMIT: usize = 8 << 20;
/// Distinct matches [`Rules::alerts`] reports at most.
const MAX_ALERTS: usize = 32;
/// Stands for the matched text while a look is parsed: a private-use
/// character nobody types.
const PLACEHOLDER: char = '\u{E000}';

/// One rule as written, borrowed from settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuleSpec<'a> {
    /// A regular expression (Rust `regex` syntax). Blank makes the rule do
    /// nothing.
    pub pattern: &'a str,
    pub ignore_case: bool,
    /// Opening markup tags for the look; blank for none.
    pub look: &'a str,
    /// Point matches out in the input box while typing.
    pub alert: bool,
}

/// Why a rule cannot be used. The rule is skipped; the rest still run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RuleError {
    /// The pattern does not compile; the engine's own message.
    Pattern(String),
    /// The look has a tag the parser does not accept, as written.
    Tag(String),
    /// The look has text or point tags besides opening span tags.
    NotOnlyTags,
}

/// What a look puts on matched text: the attributes a run carries.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Look {
    pub style: Style,
    pub effects: Effects,
    pub pace: Pace,
}

impl Look {
    pub fn is_plain(&self) -> bool {
        self.style.is_plain() && self.effects.is_none() && self.pace.is_inherit()
    }

    /// Fill in what `run` leaves unset.
    fn dress(&self, run: &mut TextRun) {
        run.style = self.style.merged(&run.style);
        for effect in &self.effects.continuous {
            if !run.effects.has(effect.kind) {
                run.effects.continuous.push(*effect);
            }
        }
        run.effects.continuous.sort_by_key(|e| e.kind as u8);
        run.effects.entrance = run.effects.entrance.or(self.effects.entrance);
        run.effects.emphasis = run.effects.emphasis.or(self.effects.emphasis);
        if run.pace.is_inherit() {
            run.pace = self.pace;
        }
    }
}

/// Parse a look written as opening span tags, left open.
pub fn parse_look(markup: &str) -> Result<Look, RuleError> {
    if markup.trim().is_empty() {
        return Ok(Look::default());
    }
    let source = format!("{markup}{PLACEHOLDER}");
    let parsed = crate::parse(&source);
    if let Some(d) = parsed
        .diagnostics
        .iter()
        .find(|d| !matches!(d.kind, crate::DiagnosticKind::Unclosed(_)))
    {
        return Err(RuleError::Tag(source[d.range.clone()].to_owned()));
    }
    let mut look = None;
    for inline in parsed.doc.paragraphs.iter().flat_map(|p| &p.inlines) {
        match inline {
            Inline::Text(run) if run.text == PLACEHOLDER.to_string() && look.is_none() => {
                look = Some(Look {
                    style: run.style.clone(),
                    effects: run.effects.clone(),
                    pace: run.pace,
                });
            }
            _ => return Err(RuleError::NotOnlyTags),
        }
    }
    look.ok_or(RuleError::NotOnlyTags)
}

#[derive(Debug, Clone)]
struct Compiled {
    regex: Regex,
    look: Look,
    alert: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Source {
    pattern: String,
    ignore_case: bool,
    look: String,
    alert: bool,
}

/// A compiled rule list. Build it again when the rules change.
#[derive(Debug, Clone, Default)]
pub struct Rules {
    sources: Vec<Source>,
    /// By rule: the compiled rule, `None` for a blank pattern, or why it
    /// cannot run.
    compiled: Vec<Result<Option<Compiled>, RuleError>>,
}

impl PartialEq for Rules {
    fn eq(&self, other: &Self) -> bool {
        self.sources == other.sources
    }
}

impl Rules {
    pub fn new<'a>(specs: impl IntoIterator<Item = RuleSpec<'a>>) -> Self {
        let mut rules = Self::default();
        for spec in specs {
            rules.sources.push(Source {
                pattern: spec.pattern.to_owned(),
                ignore_case: spec.ignore_case,
                look: spec.look.to_owned(),
                alert: spec.alert,
            });
            rules.compiled.push(compile(spec));
        }
        rules
    }

    /// Why each rule cannot run, by rule index; `None` where it can (or
    /// where its pattern is blank).
    pub fn errors(&self) -> impl Iterator<Item = Option<&RuleError>> {
        self.compiled.iter().map(|c| c.as_ref().err())
    }

    fn usable(&self) -> impl Iterator<Item = &Compiled> {
        self.compiled
            .iter()
            .filter_map(|c| c.as_ref().ok().and_then(Option::as_ref))
    }

    /// Some rule dresses text.
    pub fn styles(&self) -> bool {
        self.usable().any(|c| !c.look.is_plain())
    }

    /// Some rule points matches out.
    pub fn alerts_any(&self) -> bool {
        self.usable().any(|c| c.alert)
    }

    /// The distinct texts alerting rules match in `text`, in the order they
    /// appear, at most a few dozen.
    pub fn alerts(&self, text: &str) -> Vec<String> {
        let mut found: Vec<(usize, &str)> = Vec::new();
        for rule in self.usable().filter(|c| c.alert) {
            found.extend(
                rule.regex
                    .find_iter(text)
                    .filter(|m| !m.is_empty())
                    .map(|m| (m.start(), m.as_str())),
            );
        }
        found.sort_by_key(|(at, _)| *at);
        let mut out: Vec<String> = Vec::new();
        for (_, hit) in found {
            if out.len() >= MAX_ALERTS {
                break;
            }
            if !out.iter().any(|seen| seen == hit) {
                out.push(hit.to_owned());
            }
        }
        out
    }

    /// `doc` with every match dressed in its rule's look. Unchanged (and not
    /// copied twice) when no rule dresses anything.
    pub fn apply(&self, doc: Document) -> Document {
        let looks: Vec<(&Regex, &Look)> = self
            .usable()
            .filter(|c| !c.look.is_plain())
            .map(|c| (&c.regex, &c.look))
            .collect();
        if looks.is_empty() {
            return doc;
        }
        let mut doc = doc;
        for paragraph in &mut doc.paragraphs {
            let inlines = std::mem::take(&mut paragraph.inlines);
            let mut out = Vec::with_capacity(inlines.len());
            let mut segment = Vec::new();
            for inline in inlines {
                match inline {
                    Inline::Text(_) | Inline::Marker(_) => segment.push(inline),
                    other => {
                        dress_segment(&looks, std::mem::take(&mut segment), &mut out);
                        out.push(other);
                    }
                }
            }
            dress_segment(&looks, segment, &mut out);
            paragraph.inlines = out;
        }
        doc.normalized()
    }
}

fn compile(spec: RuleSpec<'_>) -> Result<Option<Compiled>, RuleError> {
    let look = parse_look(spec.look)?;
    if spec.pattern.is_empty() {
        return Ok(None);
    }
    let regex = RegexBuilder::new(spec.pattern)
        .case_insensitive(spec.ignore_case)
        .size_limit(REGEX_SIZE_LIMIT)
        .dfa_size_limit(REGEX_SIZE_LIMIT)
        .build()
        .map_err(|e| RuleError::Pattern(e.to_string()))?;
    Ok(Some(Compiled {
        regex,
        look,
        alert: spec.alert,
    }))
}

/// Dress the matches in one stretch of text runs and markers, pushing the
/// result to `out`.
fn dress_segment(looks: &[(&Regex, &Look)], segment: Vec<Inline>, out: &mut Vec<Inline>) {
    let text: String = segment
        .iter()
        .filter_map(|inline| match inline {
            Inline::Text(run) => Some(run.text.as_str()),
            _ => None,
        })
        .collect();
    // By rule order, so an earlier rule dresses first and wins.
    let spans: Vec<(Range<usize>, &Look)> = looks
        .iter()
        .flat_map(|(regex, look)| {
            regex
                .find_iter(&text)
                .filter(|m| !m.is_empty())
                .map(move |m| (m.range(), *look))
        })
        .collect();
    if spans.is_empty() {
        out.extend(segment);
        return;
    }
    let mut at = 0;
    for inline in segment {
        let Inline::Text(run) = inline else {
            out.push(inline);
            continue;
        };
        let (start, end) = (at, at + run.text.len());
        at = end;
        let mut cuts: Vec<usize> = spans
            .iter()
            .flat_map(|(r, _)| [r.start, r.end])
            .filter(|&c| c > start && c < end)
            .chain([start, end])
            .collect();
        cuts.sort_unstable();
        cuts.dedup();
        for piece in cuts.windows(2) {
            let (a, b) = (piece[0], piece[1]);
            let mut part = TextRun {
                text: run.text[a - start..b - start].to_owned(),
                ..run.clone()
            };
            for (range, look) in &spans {
                if range.start <= a && b <= range.end {
                    look.dress(&mut part);
                }
            }
            out.push(Inline::Text(part));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{parse, serialize};

    fn spec<'a>(pattern: &'a str, look: &'a str) -> RuleSpec<'a> {
        RuleSpec {
            pattern,
            ignore_case: false,
            look,
            alert: false,
        }
    }

    fn run(rules: &[RuleSpec<'_>], markup: &str) -> String {
        let rules = Rules::new(rules.iter().copied());
        serialize(&rules.apply(parse(markup).doc))
    }

    #[test]
    fn matches_take_the_look() {
        assert_eq!(
            run(&[spec(r"\d+", "[color=#ff0000][shake]")], "第3回"),
            "第[color=#ff0000][shake]3[/shake][/color]回"
        );
    }

    #[test]
    fn matches_cross_runs_and_markers() {
        let out = run(&[spec("你好", "[u]")], "[b]你[/b][wait=100]好");
        assert_eq!(out, "[b][u]你[wait=100][/u][/b][u]好[/u]");
    }

    #[test]
    fn typed_attributes_win_and_earlier_rules_win() {
        let out = run(
            &[
                spec("a", "[color=#00ff00]"),
                spec("a", "[color=#0000ff][b]"),
            ],
            "[color=#ff0000]a[/color]a",
        );
        assert_eq!(
            out,
            "[b][color=#ff0000]a[/color][color=#00ff00]a[/color][/b]"
        );
    }

    #[test]
    fn pictures_split_the_text() {
        let out = run(&[spec("ab", "[i]")], "a[emote=wave]b ab");
        assert_eq!(out, "a[emote=skin:emotes/wave]b [i]ab[/i]");
    }

    #[test]
    fn case_can_be_ignored() {
        let rules = [RuleSpec {
            ignore_case: true,
            ..spec("nana", "[b]")
        }];
        assert_eq!(run(&rules, "NaNa!"), "[b]NaNa[/b]!");
    }

    #[test]
    fn bad_rules_report_and_are_skipped() {
        let rules = Rules::new([
            spec("(", "[b]"),
            spec("x", "[nope]"),
            spec("x", "text[b]"),
            spec("", "[b]"),
            spec("x", "[i]"),
        ]);
        let errors: Vec<_> = rules.errors().collect();
        assert!(matches!(errors[0], Some(RuleError::Pattern(_))));
        assert_eq!(errors[1], Some(&RuleError::Tag("[nope]".into())));
        assert_eq!(errors[2], Some(&RuleError::NotOnlyTags));
        assert_eq!(errors[3], None);
        assert_eq!(serialize(&rules.apply(parse("x").doc)), "[i]x[/i]");
    }

    #[test]
    fn empty_matches_and_plain_looks_change_nothing() {
        let doc = parse("[b]abc[/b]").doc;
        let rules = Rules::new([spec("b", "")]);
        assert!(!rules.styles());
        assert_eq!(rules.apply(doc.clone()), doc);
        let rules = Rules::new([spec("z*", "[i]")]);
        assert_eq!(rules.apply(doc.clone()), doc);
    }

    #[test]
    fn alerts_list_distinct_matches_in_order() {
        let rules = Rules::new([
            RuleSpec {
                alert: true,
                ..spec("坏|bad", "")
            },
            spec("好", "[b]"),
        ]);
        assert!(rules.alerts_any());
        assert_eq!(rules.alerts("bad 好 坏 bad 坏"), ["bad", "坏"]);
    }

    #[test]
    fn looks_parse_effects_and_refuse_text() {
        let look = parse_look("[pop=120][speed=0.5]").unwrap();
        assert!(look.effects.entrance.is_some());
        assert_eq!(look.pace, Pace::Scale(0.5));
        assert_eq!(parse_look("[b]x"), Err(RuleError::NotOnlyTags));
        assert_eq!(parse_look("[wait=100]"), Err(RuleError::NotOnlyTags));
        assert!(parse_look("  ").unwrap().is_plain());
    }
}
