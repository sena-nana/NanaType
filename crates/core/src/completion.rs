//! Pure typing-completion domain: `@` / `/` / quick-phrase token extraction,
//! tag quoting, command metadata, argument validation, ranking, and window indexing.

use std::collections::HashSet;
use std::hash::Hash;
use std::ops::Range;

use nanatype_model::{
    ChatUser, Continuous, ContinuousKind, Emphasis, EntranceKind, Inline, Marker, Pace,
};

/// At most this many rows are shown before scrolling in the popup window model.
pub const MAX_ITEMS: usize = 8;
/// A token longer than this is prose, not something to complete.
const MAX_TOKEN: usize = 48;
/// What an inline object stands as in the rich editor's text.
const OBJECT: char = '\u{FFFC}';

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trigger {
    /// `@`: a chatter.
    Mention,
    /// `/`: a marker.
    Command,
    /// Typing the start of a quick phrase automatically offers completions.
    Phrase,
}

/// The `@…`, `/…`, or phrase prefix before the caret.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    pub trigger: Trigger,
    /// Byte range from the trigger character (or phrase start) to the caret.
    pub range: Range<usize>,
    /// What follows the trigger, or the typed phrase prefix.
    pub needle: String,
}

/// The `@` or `/` token the caret ends, if any. A trigger counts at the start
/// of a line or after a space or an object, so `a/b` and `me@host` stay prose.
/// A mention is one word; a command takes arguments (`/screenshake 8 400`).
pub fn token(text: &str, caret: usize) -> Option<Token> {
    let before = text.get(..caret)?;
    let mut spaced = false;
    for (i, c) in before.char_indices().rev() {
        if caret - i > MAX_TOKEN {
            return None;
        }
        let trigger = match c {
            '@' => Some(Trigger::Mention),
            '/' => Some(Trigger::Command),
            _ => None,
        };
        if let Some(trigger) = trigger {
            let starts = before[..i]
                .chars()
                .next_back()
                .is_none_or(|p| p.is_whitespace() || p == OBJECT);
            if starts {
                let needle = &before[i + c.len_utf8()..];
                if needle.starts_with(char::is_whitespace)
                    || (trigger == Trigger::Mention && spaced)
                {
                    return None;
                }
                return Some(Token {
                    trigger,
                    range: i..caret,
                    needle: needle.to_owned(),
                });
            }
            continue;
        }
        if c == '\n' || c == OBJECT {
            return None;
        }
        spaced |= c.is_whitespace();
    }
    None
}

/// Escape and quote a BBCode tag attribute value when it contains syntax characters.
pub fn quote_tag_value(v: &str) -> String {
    if v.chars()
        .any(|c| c.is_whitespace() || matches!(c, ']' | '"' | '[' | '\\'))
    {
        format!("\"{}\"", v.replace('\\', "\\\\").replace('"', "\\\""))
    } else {
        v.to_owned()
    }
}

/// Where `needle` is found in `hay`: 0 for a prefix, 1 inside, else none.
pub fn rank(hay: &str, needle: &str) -> Option<u8> {
    if needle.is_empty() {
        return Some(0);
    }
    let hay = hay.to_lowercase();
    match hay.find(needle) {
        Some(0) => Some(0),
        Some(_) => Some(1),
        None => None,
    }
}

/// Prefix matches first, preserving arrival order inside each tier.
pub fn finish_ranked<T>(mut ranked: Vec<(u8, T)>) -> Vec<T> {
    ranked.sort_by_key(|(r, _)| *r);
    ranked.into_iter().map(|(_, item)| item).collect()
}

/// Deduplicate and rank viewer mentions, prefix matches ahead of substring matches.
pub fn match_users<'a, P: Eq + Hash + Copy>(
    newest_first: impl Iterator<Item = (P, &'a ChatUser)>,
    needle: &str,
) -> Vec<(P, ChatUser)> {
    let needle = needle.to_lowercase();
    let mut seen: HashSet<(P, &str)> = HashSet::new();
    let mut ranked: Vec<(u8, (P, ChatUser))> = Vec::new();
    for (platform, user) in newest_first {
        if user.name.trim().is_empty() {
            continue;
        }
        let key = if user.uid.is_empty() {
            &user.name
        } else {
            &user.uid
        };
        if !seen.insert((platform, key.as_str())) {
            continue;
        }
        if let Some(r) = rank(&user.name, &needle) {
            ranked.push((r, (platform, user.clone())));
        }
    }
    finish_ranked(ranked)
}

/// A quick phrase candidate for completion matching.
#[derive(Debug, Clone, Copy)]
pub struct PhraseCandidate<'a> {
    pub index: usize,
    pub label: &'a str,
    pub markup: &'a str,
}

/// Match and rank quick phrases whose label or content starts with `needle`
/// (case-insensitive). Phrases with blank effective content or exact plain
/// equality to `needle` are skipped so typing a phrase to completion closes
/// the popup naturally.
/// Ranking: label prefix (0) < content / markup plain-text prefix (1).
pub fn match_phrase_prefixes<'a>(
    phrases: &[PhraseCandidate<'a>],
    needle: &str,
) -> Vec<usize> {
    if needle.is_empty() || needle.starts_with(char::is_whitespace) {
        return Vec::new();
    }
    let needle_lower = needle.to_lowercase();
    let mut ranked: Vec<(u8, usize)> = Vec::new();
    for p in phrases {
        let effective = if p.markup.is_empty() {
            p.label
        } else {
            p.markup
        };
        if effective.trim().is_empty() || effective == needle {
            continue;
        }
        let label = p.label.trim();
        let tier = if !label.is_empty() && label.to_lowercase().starts_with(&needle_lower) {
            Some(0)
        } else if effective.to_lowercase().starts_with(&needle_lower)
            || (effective.contains('[')
                && nanatype_markup::parse(effective)
                    .doc
                    .plain_text()
                    .to_lowercase()
                    .starts_with(&needle_lower))
        {
            Some(1)
        } else {
            None
        };
        if let Some(r) = tier {
            ranked.push((r, p.index));
        }
    }
    finish_ranked(ranked)
}

/// Find the longest word/line-start prefix before `caret` that matches at
/// least one quick phrase automatically without a special trigger character.
pub fn phrase_token<'a>(
    text: &str,
    caret: usize,
    phrases: &[PhraseCandidate<'a>],
) -> Option<(Token, Vec<usize>)> {
    if phrases.is_empty() || caret == 0 {
        return None;
    }
    let before = text.get(..caret)?;
    let mut starts = Vec::new();
    let mut hit_limit = false;
    let mut stopped_at_boundary = false;
    for (i, c) in before.char_indices().rev() {
        if caret - i > MAX_TOKEN {
            hit_limit = true;
            break;
        }
        if c == '\n' || c == OBJECT {
            let after = i + c.len_utf8();
            if after < caret && !before[after..].starts_with(char::is_whitespace) {
                starts.push(after);
            }
            stopped_at_boundary = true;
            break;
        }
        if c.is_whitespace() {
            let after = i + c.len_utf8();
            if after < caret && !before[after..].starts_with(char::is_whitespace) {
                starts.push(after);
            }
        }
    }
    if !hit_limit && !stopped_at_boundary && !before.starts_with(char::is_whitespace) {
        starts.push(0);
    }
    for start in starts.into_iter().rev() {
        let needle = &before[start..];
        let matched = match_phrase_prefixes(phrases, needle);
        if !matched.is_empty() {
            return Some((
                Token {
                    trigger: Trigger::Phrase,
                    range: start..caret,
                    needle: needle.to_owned(),
                },
                matched,
            ));
        }
    }
    None
}

/// A command's argument kind, for its syntax hint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arg {
    Ms,
    Amp,
    Speed,
    /// A rate or a fixed `Nms` per character.
    Rate,
    Name,
    Volume,
    Intensity,
    /// `on` or `off`.
    Active,
    Value,
}

impl Arg {
    /// Returns `(i18n_key, required)`.
    pub const fn key_and_required(self) -> (&'static str, bool) {
        match self {
            Self::Ms => ("complete-arg-ms", false),
            Self::Amp => ("complete-arg-amp", false),
            Self::Speed => ("complete-arg-speed", false),
            Self::Rate => ("complete-arg-rate", true),
            Self::Name => ("complete-arg-name", true),
            Self::Volume => ("complete-arg-volume", false),
            Self::Intensity => ("complete-arg-intensity", false),
            Self::Active => ("complete-arg-active", false),
            Self::Value => ("complete-arg-value", true),
        }
    }
}

/// A `/` command specification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CommandSpec {
    pub name: &'static str,
    pub about_key: &'static str,
    pub args: &'static [Arg],
}

const fn command(name: &'static str, about_key: &'static str, args: &'static [Arg]) -> CommandSpec {
    CommandSpec {
        name,
        about_key,
        args,
    }
}

const LOOP: &[Arg] = &[Arg::Amp, Arg::Speed];

pub const COMMANDS: &[CommandSpec] = &[
    command("wait", "cheat-wait", &[Arg::Ms]),
    command("pause", "cheat-pause", &[Arg::Ms]),
    command("page", "cheat-page", &[]),
    command("em", "complete-about-em", &[Arg::Ms]),
    command("speed", "complete-about-speed", &[Arg::Rate]),
    command("instant", "tb-speed-instant", &[]),
    command("shake", "tb-effect-shake", LOOP),
    command("wave", "tb-effect-wave", LOOP),
    command("jump", "tb-effect-jump", LOOP),
    command("rainbow", "tb-effect-rainbow", LOOP),
    command("pulse", "tb-effect-pulse", LOOP),
    command("flicker", "tb-effect-flicker", LOOP),
    command("fade", "tb-entrance-fade", &[Arg::Ms]),
    command("pop", "tb-entrance-pop", &[Arg::Ms]),
    command("slide", "tb-entrance-slide", &[Arg::Ms]),
    command("screenshake", "complete-about-shake", &[Arg::Amp, Arg::Ms]),
    command("se", "cheat-se", &[Arg::Name, Arg::Volume]),
    command("expr", "cheat-expr", &[Arg::Name, Arg::Intensity]),
    command("portrait", "complete-portrait", &[Arg::Name]),
    command("vts-hotkey", "complete-about-vts-hotkey", &[Arg::Name]),
    command(
        "vts-expr",
        "complete-about-vts-expr",
        &[Arg::Name, Arg::Active],
    ),
    command(
        "vts-param",
        "complete-about-vts-param",
        &[Arg::Name, Arg::Value, Arg::Ms],
    ),
];

const WAITS: [&str; 3] = ["250", "500", "1000"];
const SPEEDS: [&str; 3] = ["0.5", "2", "40ms"];

/// Domain span formatting payload decoupled from UI `Tool`.
#[derive(Debug, Clone, PartialEq)]
pub enum SpanTool {
    Effect(Continuous),
    Emphasis(Emphasis),
    Entrance(EntranceKind, Option<u16>),
    Pace(Pace),
}

/// Pure result of evaluating a completed `/` command.
#[derive(Debug, Clone, PartialEq)]
pub enum CommandAction {
    Inline(Inline),
    Text(String),
    Span(SpanTool),
}

/// External name catalogs supplied by the skin and VTS session.
#[derive(Debug, Clone, Copy, Default)]
pub struct CommandSources<'a> {
    pub screen_shake_px: f32,
    pub se_names: &'a [String],
    pub portrait_names: &'a [String],
    pub vts_hotkeys: &'a [String],
}

/// A matched top-level command before arguments are supplied.
#[derive(Debug, Clone, PartialEq)]
pub struct BareCommandMatch {
    pub spec: &'static CommandSpec,
    pub about: String,
    pub action: CommandAction,
}

/// A matched argument suggestion or parsed concrete invocation.
#[derive(Debug, Clone, PartialEq)]
pub struct ArgCommandMatch {
    pub label: String,
    pub spec: &'static CommandSpec,
    pub action: CommandAction,
}

/// Whether `name` is a span tag rather than a point marker.
pub fn is_span_command(name: &str) -> bool {
    matches!(name, "em" | "speed" | "instant" | "fade" | "pop" | "slide")
        || ContinuousKind::from_key(name).is_some()
}

impl CommandSpec {
    /// What the command does with no arguments; `None` when it requires an argument.
    pub fn default_action(&self, screen_shake_px: f32) -> Option<CommandAction> {
        let marker = |m| Some(CommandAction::Inline(Inline::Marker(m)));
        match self.name {
            "wait" => marker(Marker::Wait { ms: 500 }),
            "pause" => marker(Marker::Pause { auto_ms: None }),
            "page" => marker(Marker::Page),
            "screenshake" => marker(Marker::ScreenShake {
                amp: screen_shake_px,
                ms: 300,
            }),
            "em" => Some(CommandAction::Span(SpanTool::Emphasis(Emphasis::default()))),
            "instant" => Some(CommandAction::Span(SpanTool::Pace(Pace::Instant))),
            name => {
                if let Some(kind) = ContinuousKind::from_key(name) {
                    return Some(CommandAction::Span(SpanTool::Effect(Continuous::new(kind))));
                }
                let kind = EntranceKind::ALL
                    .into_iter()
                    .find(|k| *k != EntranceKind::None && k.key() == name)?;
                Some(CommandAction::Span(SpanTool::Entrance(kind, None)))
            }
        }
    }

    /// The tag these arguments make, as one would write it.
    pub fn tag(&self, args: &[&str]) -> Option<String> {
        Some(match (self.name, args) {
            ("screenshake", _) => format!("[screenshake={}]", args.join(",")),
            ("se", [name, vol]) => format!("[se={} vol={vol}]", quote_tag_value(name)),
            ("expr", [name, x]) => format!("[expr={} intensity={x}]", quote_tag_value(name)),
            ("vts-hotkey", [name]) => format!("[vts hotkey={}]", quote_tag_value(name)),
            ("vts-expr", [file]) => format!("[vts expr={}]", quote_tag_value(file)),
            ("vts-expr", [file, on]) => {
                format!("[vts expr={} active={on}]", quote_tag_value(file))
            }
            ("vts-param", [name, value]) => {
                format!("[vts param={} value={value}]", quote_tag_value(name))
            }
            ("vts-param", [name, value, ms]) => {
                format!(
                    "[vts param={} value={value} ms={ms}]",
                    quote_tag_value(name)
                )
            }
            ("vts-param", _) => return None,
            (name, [amp]) if ContinuousKind::from_key(name).is_some() => {
                format!("[{name} amp={amp}]x[/{name}]")
            }
            (name, [amp, speed]) if ContinuousKind::from_key(name).is_some() => {
                format!("[{name} amp={amp} speed={speed}]x[/{name}]")
            }
            (name, [value]) if is_span_command(name) => format!("[{name}={value}]x[/{name}]"),
            (name, [value]) => format!("[{name}={}]", quote_tag_value(value)),
            _ => return None,
        })
    }

    /// Validate and parse `args` through the markup parser so `/` matches tag syntax.
    pub fn insert_action(&self, args: &[&str], screen_shake_px: f32) -> Option<CommandAction> {
        if args.is_empty() {
            return self.default_action(screen_shake_px);
        }
        if args.len() > self.args.len()
            || args
                .iter()
                .any(|a| a.contains(['[', ']', '=', '"', '\\', ',']))
        {
            return None;
        }
        let parsed = nanatype_markup::parse(&self.tag(args)?);
        if !parsed.diagnostics.is_empty() {
            return None;
        }
        let [p] = parsed.doc.paragraphs.as_slice() else {
            return None;
        };
        match p.inlines.as_slice() {
            [Inline::Marker(m)] => Some(CommandAction::Inline(Inline::Marker(m.clone()))),
            [Inline::Text(run)] => {
                let tool = if let Some(effect) = run.effects.continuous.first() {
                    SpanTool::Effect(*effect)
                } else if let Some(em) = run.effects.emphasis {
                    SpanTool::Emphasis(em)
                } else if let Some(e) = run.effects.entrance {
                    SpanTool::Entrance(e.kind, Some(e.ms))
                } else if !run.pace.is_inherit() {
                    SpanTool::Pace(run.pace)
                } else {
                    return None;
                };
                Some(CommandAction::Span(tool))
            }
            _ => None,
        }
    }

    /// Offered candidate names for the first argument.
    pub fn names<'a>(&self, src: &'a CommandSources<'a>) -> &'a [String] {
        match self.name {
            "se" => src.se_names,
            "expr" | "portrait" => src.portrait_names,
            "vts-hotkey" => src.vts_hotkeys,
            _ => &[],
        }
    }

    /// Preset argument values offered before typing an argument.
    pub fn values(&self) -> &'static [&'static str] {
        match self.name {
            "wait" => &WAITS,
            "speed" => &SPEEDS,
            _ => &[],
        }
    }
}

/// Match top-level `/` commands when no argument separator has been typed yet.
pub fn match_bare_commands(
    screen_shake_px: f32,
    needle: &str,
    mut translate_about: impl FnMut(&'static str) -> String,
) -> Vec<BareCommandMatch> {
    let needle = needle.to_lowercase();
    let ranked = COMMANDS
        .iter()
        .filter_map(|c| {
            let about = translate_about(c.about_key);
            let r = rank(c.name, &needle).or_else(|| rank(&about, &needle).map(|_| 1))?;
            let action = c
                .default_action(screen_shake_px)
                .unwrap_or_else(|| CommandAction::Text(format!("/{} ", c.name)));
            Some((
                r,
                BareCommandMatch {
                    spec: c,
                    about,
                    action,
                },
            ))
        })
        .collect();
    finish_ranked(ranked)
}

/// Resolve argument completions or parsed concrete arguments for `head rest`.
pub fn resolve_command_args(
    src: &CommandSources<'_>,
    head: &str,
    rest: &str,
) -> Vec<ArgCommandMatch> {
    let head = head.to_lowercase();
    let Some(command) = COMMANDS.iter().find(|c| c.name == head) else {
        return Vec::new();
    };
    if command.args.is_empty() {
        return Vec::new();
    }
    let args: Vec<&str> = rest.split_whitespace().collect();
    let offered = command.names(src);
    if !offered.is_empty() && args.len() <= 1 {
        let typed = args.first().copied().unwrap_or("");
        let lower = typed.to_lowercase();
        let mut ranked: Vec<(u8, ArgCommandMatch)> = offered
            .iter()
            .filter_map(|n| {
                let r = rank(n, &lower)?;
                let action = command.insert_action(&[n.as_str()], src.screen_shake_px)?;
                Some((
                    r,
                    ArgCommandMatch {
                        label: n.clone(),
                        spec: command,
                        action,
                    },
                ))
            })
            .collect();
        if !typed.is_empty()
            && !offered.iter().any(|n| n == typed)
            && let Some(action) = command.insert_action(&[typed], src.screen_shake_px)
        {
            ranked.push((
                2,
                ArgCommandMatch {
                    label: typed.to_owned(),
                    spec: command,
                    action,
                },
            ));
        }
        return finish_ranked(ranked);
    }
    if args.is_empty() {
        let values = command.values();
        if values.is_empty() {
            return command
                .insert_action(&[], src.screen_shake_px)
                .map(|action| ArgCommandMatch {
                    label: command.name.to_owned(),
                    spec: command,
                    action,
                })
                .into_iter()
                .collect();
        }
        return values
            .iter()
            .filter_map(|v| {
                let action = command.insert_action(&[v], src.screen_shake_px)?;
                Some(ArgCommandMatch {
                    label: (*v).to_owned(),
                    spec: command,
                    action,
                })
            })
            .collect();
    }
    command
        .insert_action(&args, src.screen_shake_px)
        .map(|action| ArgCommandMatch {
            label: args.last().copied().unwrap_or(command.name).to_owned(),
            spec: command,
            action,
        })
        .into_iter()
        .collect()
}

/// Move `selected` by `delta` with wrap-around and slide `first` to keep it in view.
pub fn step_window(
    mut selected: usize,
    mut first: usize,
    len: usize,
    max_items: usize,
    delta: i32,
) -> (usize, usize) {
    let n = len as i64;
    if n > 0 {
        selected = (selected as i64 + i64::from(delta)).rem_euclid(n) as usize;
    }
    if selected < first {
        first = selected;
    } else if selected >= first + max_items {
        first = selected + 1 - max_items;
    }
    (selected, first)
}

/// Byte offset where the word currently being completed starts inside the editor text.
pub fn word_start(token: &Token) -> usize {
    if token.trigger == Trigger::Phrase {
        return token.range.start;
    }
    let word = token
        .needle
        .char_indices()
        .rfind(|(_, ch)| ch.is_whitespace())
        .map_or(0, |(i, ch)| i + ch.len_utf8());
    token.range.start + 1 + word
}

#[cfg(test)]
mod tests {
    use super::*;
    use nanatype_model::VtsAction;

    fn at(text: &str) -> Option<Token> {
        token(text, text.len())
    }

    fn user(uid: &str, name: &str) -> ChatUser {
        ChatUser {
            uid: uid.into(),
            name: name.into(),
            avatar: None,
        }
    }

    fn sources() -> (Vec<String>, Vec<String>) {
        (vec!["clap".into(), "laugh".into()], vec!["smile".into()])
    }

    fn resolve_one(src: &CommandSources<'_>, needle: &str) -> CommandAction {
        let (head, rest) = needle
            .split_once(char::is_whitespace)
            .unwrap_or((needle, ""));
        if needle.contains(char::is_whitespace) {
            let rows = resolve_command_args(src, head, rest);
            assert_eq!(rows.len(), 1, "{needle}: {rows:?}");
            rows.into_iter().next().unwrap().action
        } else {
            let rows = match_bare_commands(src.screen_shake_px, needle, str::to_owned);
            rows.into_iter()
                .find(|r| r.spec.name == needle)
                .expect(needle)
                .action
        }
    }

    fn marker(action: CommandAction) -> Marker {
        match action {
            CommandAction::Inline(Inline::Marker(m)) => m,
            other => panic!("not a marker: {other:?}"),
        }
    }

    fn span(action: CommandAction) -> SpanTool {
        match action {
            CommandAction::Span(s) => s,
            other => panic!("not a span: {other:?}"),
        }
    }

    #[test]
    fn a_trigger_counts_at_a_word_start_only() {
        assert_eq!(at("@").unwrap().needle, "");
        let t = at("hi @Nan").unwrap();
        assert_eq!(
            (t.trigger, t.range, t.needle.as_str()),
            (Trigger::Mention, 3..7, "Nan")
        );
        assert_eq!(at("x\u{FFFC}/wa").unwrap().trigger, Trigger::Command);
        assert!(at("me@host").is_none());
        assert!(at("a/b").is_none());
        assert!(at("\u{FFFC}wa").is_none());
        assert!(at("/wait\nnext").is_none());
        // The caret inside the token completes only what precedes it.
        assert_eq!(token("@abc", 2).unwrap().needle, "a");
    }

    #[test]
    fn a_command_takes_arguments_and_a_mention_none() {
        assert_eq!(at("/se la").unwrap().needle, "se la");
        assert_eq!(
            at("/screenshake 8 400").unwrap().needle,
            "screenshake 8 400"
        );
        assert!(at("@a b").is_none());
        assert!(at("/ wait").is_none());
        assert!(at(&format!("/{}", "x".repeat(50))).is_none());
    }

    #[test]
    fn chatters_are_listed_once_newest_first_prefix_matches_ahead() {
        let a = user("1", "Alice");
        let b = user("2", "Bob");
        let a2 = user("1", "Alice");
        let mal = user("3", "Malice");
        let blank = user("4", " ");
        let chat = [
            ("twitch", &mal),
            ("twitch", &a2),
            ("twitch", &b),
            ("twitch", &a),
            ("twitch", &blank),
        ];
        let all = match_users(chat.into_iter(), "");
        let names: Vec<_> = all.iter().map(|(_, u)| u.name.as_str()).collect();
        assert_eq!(names, ["Malice", "Alice", "Bob"]);
        let ali = match_users(chat.into_iter(), "ALI");
        let names: Vec<_> = ali.iter().map(|(_, u)| u.name.as_str()).collect();
        assert_eq!(names, ["Alice", "Malice"]);
        let other = [("twitch", &a), ("blivechat", &a2)];
        assert_eq!(match_users(other.into_iter(), "").len(), 2);
    }

    #[test]
    fn arguments_make_the_marker_the_tag_would() {
        let (se, portrait) = sources();
        let src = CommandSources {
            screen_shake_px: 6.0,
            se_names: &se,
            portrait_names: &portrait,
            vts_hotkeys: &[],
        };
        assert_eq!(
            marker(resolve_one(&src, "wait 800")),
            Marker::Wait { ms: 800 }
        );
        assert_eq!(
            marker(resolve_one(&src, "WAIT 1200ms")),
            Marker::Wait { ms: 1200 }
        );
        assert_eq!(
            marker(resolve_one(&src, "pause 2000")),
            Marker::Pause {
                auto_ms: Some(2000)
            }
        );
        assert_eq!(
            marker(resolve_one(&src, "pause ")),
            Marker::Pause { auto_ms: None }
        );
        assert_eq!(
            marker(resolve_one(&src, "screenshake 8")),
            Marker::ScreenShake { amp: 8.0, ms: 300 }
        );
        assert_eq!(
            marker(resolve_one(&src, "screenshake 8 450")),
            Marker::ScreenShake { amp: 8.0, ms: 450 }
        );
        assert_eq!(
            marker(resolve_one(&src, "se laugh 0.5")),
            Marker::Sound {
                sound: "laugh".into(),
                gain: 0.5
            }
        );
        assert_eq!(
            marker(resolve_one(&src, "expr smile 0.8")),
            Marker::Expression {
                name: "smile".into(),
                intensity: Some(0.8)
            }
        );
        let waits: Vec<_> = resolve_command_args(&src, "wait", "")
            .into_iter()
            .map(|r| r.label)
            .collect();
        assert_eq!(waits, ["250", "500", "1000"]);
        for (head, rest) in [
            ("wait", "x"),
            ("wait", "1 2"),
            ("screenshake", "a"),
            ("se", "laugh loud"),
            ("se", "a]b"),
            ("page", ""),
            ("nope", "1"),
        ] {
            assert!(
                resolve_command_args(&src, head, rest).is_empty(),
                "{head} {rest}"
            );
        }
    }

    #[test]
    fn a_name_lists_offered_then_what_was_typed() {
        let (se, portrait) = sources();
        let src = CommandSources {
            screen_shake_px: 6.0,
            se_names: &se,
            portrait_names: &portrait,
            vts_hotkeys: &[],
        };
        let labels = |head: &str, rest: &str| -> Vec<String> {
            resolve_command_args(&src, head, rest)
                .into_iter()
                .map(|r| r.label)
                .collect()
        };
        assert_eq!(labels("se", ""), ["clap", "laugh"]);
        assert_eq!(labels("se", "la"), ["laugh", "clap", "la"]);
        assert_eq!(labels("se", "laugh"), ["laugh"]);
        assert_eq!(labels("expr", "wink"), ["wink"]);
        assert_eq!(labels("portrait", "sm"), ["smile", "sm"]);
    }

    fn command_of(marker: &Marker) -> &'static str {
        match marker {
            Marker::Wait { .. } => "wait",
            Marker::Pause { .. } => "pause",
            Marker::Page => "page",
            Marker::Sound { .. } => "se",
            Marker::Expression { .. } => "expr",
            Marker::Portrait { .. } => "portrait",
            Marker::ScreenShake { .. } => "screenshake",
            Marker::Vts(VtsAction::Hotkey { .. }) => "vts-hotkey",
            Marker::Vts(VtsAction::Expression { .. }) => "vts-expr",
            Marker::Vts(VtsAction::Param { .. }) => "vts-param",
        }
    }

    #[test]
    fn every_performance_has_a_command() {
        let (se, portrait) = sources();
        let src = CommandSources {
            screen_shake_px: 6.0,
            se_names: &se,
            portrait_names: &portrait,
            vts_hotkeys: &[],
        };
        let has = |name: &str| COMMANDS.iter().any(|c| c.name == name);
        for kind in ContinuousKind::ALL {
            assert!(has(kind.key()), "{kind:?}");
        }
        for kind in EntranceKind::ALL {
            assert!(kind == EntranceKind::None || has(kind.key()), "{kind:?}");
        }
        for name in ["em", "speed", "instant"] {
            assert!(has(name), "{name}");
        }
        for needle in [
            "wait 800",
            "pause 2000",
            "screenshake 8",
            "se laugh",
            "expr smile",
            "portrait smile",
            "vts-hotkey Wave",
            "vts-expr Smile.exp3.json off",
            "vts-param MouthSmile 0.8 1500",
        ] {
            let m = marker(resolve_one(&src, needle));
            assert!(needle.starts_with(command_of(&m)), "{needle}: {m:?}");
        }
    }

    #[test]
    fn span_commands_set_the_effect_the_tag_would() {
        let (se, portrait) = sources();
        let src = CommandSources {
            screen_shake_px: 6.0,
            se_names: &se,
            portrait_names: &portrait,
            vts_hotkeys: &[],
        };
        let wave = Continuous::new(ContinuousKind::Wave);
        assert_eq!(
            resolve_one(&src, "wave"),
            CommandAction::Span(SpanTool::Effect(wave))
        );
        assert_eq!(
            span(resolve_one(&src, "wave 2 0.5")),
            SpanTool::Effect(Continuous {
                amp: 2.0,
                speed: 0.5,
                ..wave
            })
        );
        assert_eq!(
            resolve_one(&src, "em"),
            CommandAction::Span(SpanTool::Emphasis(Emphasis::default()))
        );
        assert_eq!(
            span(resolve_one(&src, "em 200")),
            SpanTool::Emphasis(Emphasis { ms: 200 })
        );
        assert_eq!(
            resolve_one(&src, "pop"),
            CommandAction::Span(SpanTool::Entrance(EntranceKind::Pop, None))
        );
        assert_eq!(
            span(resolve_one(&src, "slide 120")),
            SpanTool::Entrance(EntranceKind::SlideUp, Some(120))
        );
        assert_eq!(
            resolve_one(&src, "instant"),
            CommandAction::Span(SpanTool::Pace(Pace::Instant))
        );
        assert_eq!(
            resolve_one(&src, "speed"),
            CommandAction::Text("/speed ".into())
        );
        let speeds: Vec<_> = resolve_command_args(&src, "speed", "")
            .into_iter()
            .map(|r| r.label)
            .collect();
        assert_eq!(speeds, ["0.5", "2", "40ms"]);
        assert_eq!(
            span(resolve_one(&src, "speed 40ms")),
            SpanTool::Pace(Pace::FixedMs(40))
        );
        assert_eq!(
            span(resolve_one(&src, "speed 0.5")),
            SpanTool::Pace(Pace::Scale(0.5))
        );
        for (head, rest) in [
            ("wave", "x"),
            ("wave", "1 2 3"),
            ("em", "soon"),
            ("speed", "0"),
            ("instant", "1"),
            ("pop", "x"),
        ] {
            assert!(
                resolve_command_args(&src, head, rest).is_empty(),
                "{head} {rest}"
            );
        }
    }

    #[test]
    fn hotkeys_come_from_vts_and_quote_spaces() {
        let hotkeys = ["Wave hand".to_owned(), "Cry".to_owned()];
        let src = CommandSources {
            vts_hotkeys: &hotkeys,
            ..Default::default()
        };
        let rows = resolve_command_args(&src, "vts-hotkey", "wa");
        let labels: Vec<_> = rows.iter().map(|r| r.label.as_str()).collect();
        assert_eq!(labels, ["Wave hand", "wa"]);
        assert_eq!(
            marker(rows.into_iter().next().unwrap().action),
            Marker::Vts(VtsAction::Hotkey {
                hotkey: "Wave hand".into()
            })
        );
    }

    #[test]
    fn window_step_wraps_and_follows_selection() {
        assert_eq!(step_window(0, 0, 3, MAX_ITEMS, -1), (2, 0));
        assert_eq!(step_window(2, 0, 3, MAX_ITEMS, 2), (1, 0));
        assert_eq!(step_window(0, 0, 12, MAX_ITEMS, MAX_ITEMS as i32), (8, 1));
        assert_eq!(step_window(8, 1, 12, MAX_ITEMS, -2), (6, 1));
        assert_eq!(step_window(6, 1, 12, MAX_ITEMS, -7), (11, 4));
    }

    #[test]
    fn quoting_only_when_needed() {
        assert_eq!(quote_tag_value("cats/hi"), "cats/hi");
        assert_eq!(
            quote_tag_value("file:C:/My Pics/a.png"),
            "\"file:C:/My Pics/a.png\""
        );
    }

    #[test]
    fn phrase_completion_triggers_from_prefix_without_special_character() {
        assert!(at("#打").is_none());

        let candidates = [
            PhraseCandidate {
                index: 0,
                label: "   ",
                markup: "   ",
            },
            PhraseCandidate {
                index: 1,
                label: "打招呼",
                markup: "谢谢老板",
            },
            PhraseCandidate {
                index: 2,
                label: "开场",
                markup: "Good game!",
            },
            PhraseCandidate {
                index: 3,
                label: "hi",
                markup: "",
            },
            PhraseCandidate {
                index: 4,
                label: "问候",
                markup: "[b]大家好[/b]",
            },
            PhraseCandidate {
                index: 5,
                label: "纯文本",
                markup: "大家好",
            },
        ];

        let (tok, ids) = phrase_token("打", "打".len(), &candidates).unwrap();
        assert_eq!(tok.trigger, Trigger::Phrase);
        assert_eq!(tok.range, 0.."打".len());
        assert_eq!(word_start(&tok), 0);
        assert_eq!(ids, vec![1]);

        let text = "今天 打";
        let (tok, ids) = phrase_token(text, text.len(), &candidates).unwrap();
        assert_eq!(tok.range, 7..10);
        assert_eq!(word_start(&tok), 7);
        assert_eq!(ids, vec![1]);

        let newline = "前一句\n打";
        let (tok, _) = phrase_token(newline, newline.len(), &candidates).unwrap();
        assert_eq!(tok.range, 10..13);

        let obj = "x\u{FFFC}打";
        let (tok, _) = phrase_token(obj, obj.len(), &candidates).unwrap();
        assert_eq!(tok.range, 4..7);

        let multi_word = "good g";
        let (tok, ids) = phrase_token(multi_word, multi_word.len(), &candidates).unwrap();
        assert_eq!(tok.range, 0..multi_word.len());
        assert_eq!(ids, vec![2]);

        let long = format!("{} good", "x".repeat(60));
        let (tok, ids) = phrase_token(&long, long.len(), &candidates).unwrap();
        assert_eq!(tok.range, 61..long.len());
        assert_eq!(ids, vec![2]);

        let rich = "大家";
        let (_, ids) = phrase_token(rich, rich.len(), &candidates).unwrap();
        assert_eq!(ids, vec![4, 5]);

        // Exact plain match skips plain text item 5 while rich item 4 still differs from needle.
        let exact = "大家好";
        let (_, ids) = phrase_token(exact, exact.len(), &candidates).unwrap();
        assert_eq!(ids, vec![4]);

        let upper = "HI";
        assert_eq!(match_phrase_prefixes(&candidates, upper), vec![3]);

        // Substrings and trailing whitespace do not trigger.
        assert!(phrase_token("老板", "老板".len(), &candidates).is_none());
        assert!(phrase_token("今天   ", "今天   ".len(), &candidates).is_none());
        assert!(phrase_token("", 0, &candidates).is_none());
    }
}
