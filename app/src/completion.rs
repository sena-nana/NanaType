//! Thin UI localization adapter over [`nanatype_core::completion`].

use std::sync::Arc;

use crate::chat::Platform;
use crate::i18n::Locale;
use crate::msg::Tool;
use crate::ui::I18N;
use nanatype_core::completion::{
    self as core, Arg, CommandAction, CommandSources, SpanTool, step_window, word_start,
};
use nanatype_model::{ChatUser, Emphasis, Inline, Marker, Mention, Pace, VtsAction};

pub use nanatype_core::completion::{MAX_ITEMS, Token, Trigger, token};

/// What accepting a row does.
#[derive(Debug, Clone, PartialEq)]
pub enum Insert {
    /// Replace the token with a mention or a marker.
    Inline(Inline),
    /// Replace the token with text and go on completing: a command that
    /// needs an argument.
    Text(String),
    /// Remove the token and apply a span effect at the caret, as its
    /// toolbar button does: what is typed next carries it.
    Tool(Tool),
    /// Replace the token with quick phrase `index` (expanded into the editor).
    Phrase(usize),
}

/// One row of the list.
#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub label: String,
    /// The arguments a command takes, beside its name.
    pub note: String,
    pub detail: String,
    pub insert: Insert,
}

/// What completing can draw its names from besides the skin.
#[derive(Debug, Clone, Copy, Default)]
pub struct Names<'a> {
    /// The connected VTube Studio model's hotkeys.
    pub vts_hotkeys: &'a [String],
}

fn span_tool_to_ui(tool: SpanTool) -> Tool {
    match tool {
        SpanTool::Effect(e) => Tool::Effect(e),
        SpanTool::Emphasis(em) => Tool::Emphasis(em),
        SpanTool::Entrance(kind, ms) => Tool::Entrance(kind, ms),
        SpanTool::Pace(p) => Tool::Pace(p),
    }
}

fn action_to_insert(action: CommandAction) -> Insert {
    match action {
        CommandAction::Inline(inline) => Insert::Inline(inline),
        CommandAction::Text(text) => Insert::Text(text),
        CommandAction::Span(tool) => Insert::Tool(span_tool_to_ui(tool)),
    }
}

fn arg_hint(arg: Arg, locale: Locale) -> String {
    let (key, required) = arg.key_and_required();
    let name = I18N.t_in(locale, key);
    if required {
        format!("<{name}>")
    } else {
        format!("[{name}]")
    }
}

fn args_hint(args: &[Arg], locale: Locale) -> String {
    let hints: Vec<String> = args.iter().map(|a| arg_hint(*a, locale)).collect();
    hints.join(" ")
}

/// The chatters matching `needle`, from the newest message back, each once.
pub fn users<'a>(
    newest_first: impl Iterator<Item = (Platform, &'a ChatUser)>,
    needle: &str,
    locale: Locale,
) -> Vec<Item> {
    core::match_users(newest_first, needle)
        .into_iter()
        .map(|(platform, user)| Item {
            label: user.name.clone(),
            note: String::new(),
            detail: I18N.t_in(locale, platform.label_key()),
            insert: Insert::Inline(Inline::Mention(Mention::new(user))),
        })
        .collect()
}

fn phrase_item(phrases: &[nanatype_settings::QuickPhrase], index: usize, locale: Locale) -> Item {
    let p = &phrases[index];
    let preview = p.effective_markup().replace(['\r', '\n'], " ");
    let (label, detail) = if p.label.trim().is_empty() {
        (preview, I18N.t_in(locale, "tb-phrases"))
    } else {
        (p.label.trim().to_owned(), preview)
    };
    Item {
        label,
        note: String::new(),
        detail,
        insert: Insert::Phrase(index),
    }
}

/// The saved quick phrases whose label or content starts with `needle`
/// (or all non-empty phrases when `needle` is empty).
pub fn phrases(
    phrases: &[nanatype_settings::QuickPhrase],
    needle: &str,
    locale: Locale,
) -> Vec<Item> {
    if needle.is_empty() {
        return phrases
            .iter()
            .enumerate()
            .filter(|(_, p)| !p.effective_markup().trim().is_empty())
            .map(|(i, _)| phrase_item(phrases, i, locale))
            .collect();
    }
    let candidates: Vec<_> = phrases
        .iter()
        .enumerate()
        .map(|(index, p)| core::PhraseCandidate {
            index,
            label: &p.label,
            markup: &p.markup,
        })
        .collect();
    core::match_phrase_prefixes(&candidates, needle)
        .into_iter()
        .map(|index| phrase_item(phrases, index, locale))
        .collect()
}

/// Find automatic prefix-matched quick phrases ending at `caret`.
pub fn phrase_matches(
    phrases: &[nanatype_settings::QuickPhrase],
    text: &str,
    caret: usize,
    locale: Locale,
) -> Option<(Token, Vec<Item>)> {
    let candidates: Vec<_> = phrases
        .iter()
        .enumerate()
        .map(|(index, p)| core::PhraseCandidate {
            index,
            label: &p.label,
            markup: &p.markup,
        })
        .collect();
    let (token, indices) = core::phrase_token(text, caret, &candidates)?;
    let items = indices
        .into_iter()
        .map(|index| phrase_item(phrases, index, locale))
        .collect();
    Some((token, items))
}

/// What a marker does, in a few words.
fn meaning(marker: &Marker, locale: Locale) -> String {
    let t = |k: &str| I18N.t_in(locale, k);
    let tr = |k: &str, args: &[(&str, crate::i18n::Arg<'_>)]| I18N.tr_in(locale, k, args);
    match marker {
        Marker::Wait { ms } => tr("complete-wait", &[("ms", (*ms).into())]),
        Marker::Pause { auto_ms: None } => t("cheat-pause"),
        Marker::Pause { auto_ms: Some(ms) } => tr("complete-pause-auto", &[("ms", (*ms).into())]),
        Marker::Page => t("cheat-page"),
        Marker::ScreenShake { amp, ms } => tr(
            "complete-shake",
            &[("amp", f64::from(*amp).into()), ("ms", (*ms).into())],
        ),
        Marker::Sound { gain, .. } if *gain == 1.0 => t("cheat-se"),
        Marker::Sound { gain, .. } => tr("complete-volume", &[("vol", f64::from(*gain).into())]),
        Marker::Expression {
            intensity: Some(x), ..
        } => tr("complete-intensity", &[("x", f64::from(*x).into())]),
        Marker::Expression { .. } => t("cheat-expr"),
        Marker::Portrait { .. } => t("complete-portrait"),
        Marker::Vts(VtsAction::Hotkey { .. }) => t("complete-about-vts-hotkey"),
        Marker::Vts(VtsAction::Expression { active: true, .. }) => t("complete-about-vts-expr"),
        Marker::Vts(VtsAction::Expression { active: false, .. }) => t("complete-vts-expr-off"),
        Marker::Vts(VtsAction::Param { value, ms: 0, .. }) => {
            tr("complete-vts-param", &[("value", f64::from(*value).into())])
        }
        Marker::Vts(VtsAction::Param { value, ms, .. }) => tr(
            "complete-vts-param-hold",
            &[("value", f64::from(*value).into()), ("ms", (*ms).into())],
        ),
    }
}

/// What an effect at other than its usual values does; none at those,
/// where the command's own words say it.
fn effect_meaning(tool: &Tool, locale: Locale) -> Option<String> {
    let tr = |k: &str, args: &[(&str, crate::i18n::Arg<'_>)]| I18N.tr_in(locale, k, args);
    Some(match tool {
        Tool::Effect(e) if e.amp == 1.0 && e.speed == 1.0 => return None,
        Tool::Effect(e) => tr(
            "complete-effect",
            &[
                ("amp", f64::from(e.amp).into()),
                ("speed", f64::from(e.speed).into()),
            ],
        ),
        Tool::Emphasis(em) if *em == Emphasis::default() => return None,
        Tool::Emphasis(em) => tr("complete-em", &[("ms", em.ms.into())]),
        Tool::Entrance(_, Some(ms)) => tr("complete-entrance", &[("ms", (*ms).into())]),
        Tool::Pace(Pace::Scale(x)) => tr("complete-speed", &[("x", f64::from(*x).into())]),
        Tool::Pace(Pace::FixedMs(ms)) => tr("complete-speed-ms", &[("ms", (*ms).into())]),
        _ => return None,
    })
}

/// The commands matching `needle`. A bare name lists the commands (by tag or
/// by what they do); after a space come its arguments: the names on offer
/// for a sound, an expression or a hotkey, or what the typed values make.
pub fn commands(
    skin: &nanatype_skin::Skin,
    names: Names<'_>,
    needle: &str,
    locale: Locale,
) -> Vec<Item> {
    let Some((head, rest)) = needle.split_once(char::is_whitespace) else {
        return core::match_bare_commands(skin.effects.screen_shake_px, needle, |key| {
            I18N.t_in(locale, key)
        })
        .into_iter()
        .map(|m| Item {
            label: m.spec.name.to_owned(),
            note: args_hint(m.spec.args, locale),
            detail: m.about,
            insert: action_to_insert(m.action),
        })
        .collect();
    };
    let se_names: Vec<String> = skin.sounds.se.keys().cloned().collect();
    let portrait_names: Vec<String> = skin.dialogue.portrait.variants.keys().cloned().collect();
    let src = CommandSources {
        screen_shake_px: skin.effects.screen_shake_px,
        se_names: &se_names,
        portrait_names: &portrait_names,
        vts_hotkeys: names.vts_hotkeys,
    };
    core::resolve_command_args(&src, head, rest)
        .into_iter()
        .map(|m| {
            let insert = action_to_insert(m.action);
            let detail = match &insert {
                Insert::Inline(Inline::Marker(marker)) => meaning(marker, locale),
                Insert::Tool(tool) => effect_meaning(tool, locale)
                    .unwrap_or_else(|| I18N.t_in(locale, m.spec.about_key)),
                Insert::Inline(_) | Insert::Text(_) | Insert::Phrase(_) => {
                    I18N.t_in(locale, m.spec.about_key)
                }
            };
            Item {
                label: m.label,
                note: String::new(),
                detail,
                insert,
            }
        })
        .collect()
}

/// The open list: what it completes and which row is chosen.
#[derive(Debug, Clone, PartialEq)]
pub struct Completion {
    pub token: Token,
    pub items: Arc<[Item]>,
    pub selected: usize,
    /// The first row shown.
    pub first: usize,
    /// A row was chosen with the arrows: only then does Enter take a
    /// command, so a line ending in `/w` still sends.
    pub chosen: bool,
}

impl Completion {
    /// Move the choice by `delta` rows, wrapping around; the rows shown
    /// follow it.
    pub fn move_by(&mut self, delta: i32) {
        self.chosen = true;
        let (selected, first) = step_window(
            self.selected,
            self.first,
            self.items.len(),
            MAX_ITEMS,
            delta,
        );
        self.selected = selected;
        self.first = first;
    }
}

/// The app's completion state.
#[derive(Debug, Default)]
pub struct Completer {
    pub open: Option<Completion>,
    /// The rich editor's caret; none while a range is selected.
    pub caret: Option<usize>,
    /// Where the token starts that Esc or accepting closed the list on; it
    /// stays closed there until another token starts.
    pub dismissed: Option<usize>,
}

impl Completer {
    pub fn view(&self) -> Option<Arc<CompletionView>> {
        self.open.as_ref().map(|c| {
            Arc::new(CompletionView {
                trigger: c.token.trigger,
                start: word_start(&c.token),
                first: 0,
                items: c.items.clone(),
                selected: c.selected,
                chosen: c.chosen,
            })
        })
    }
}

/// What the popup shows.
#[derive(Debug, Clone, PartialEq)]
pub struct CompletionView {
    pub trigger: Trigger,
    /// Where the word being completed starts in the editor's text: the
    /// list hangs there, its labels under the word.
    pub start: usize,
    /// Where the rows shown start among those offered.
    pub first: usize,
    /// The rows shown.
    pub items: Arc<[Item]>,
    /// The chosen row among those offered.
    pub selected: usize,
    /// The row was chosen with the arrows (see [`Completion::chosen`]).
    pub chosen: bool,
}

impl CompletionView {
    /// Whether plain Enter fills in the chosen row rather than sending: a
    /// mention always, a command or quick phrase only once a row was chosen.
    pub fn enter_accepts(&self) -> bool {
        self.trigger == Trigger::Mention || self.chosen
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nanatype_model::{Continuous, ContinuousKind};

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

    fn skin() -> nanatype_skin::Skin {
        let mut skin = nanatype_skin::Skin::default();
        for name in ["laugh", "clap"] {
            skin.sounds.se.insert(name.into(), format!("{name}.ogg"));
        }
        skin.dialogue
            .portrait
            .variants
            .insert("smile".into(), "smile.png".into());
        skin
    }

    #[test]
    fn chatters_get_localized_platform_detail() {
        let a = user("1", "Alice");
        let b = user("2", "Bob");
        let chat = [(Platform::Twitch, &a), (Platform::Blivechat, &b)];
        let items = users(chat.into_iter(), "", Locale::EnUs);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].detail, I18N.t_in(Locale::EnUs, "settings-twitch"));
        assert_eq!(
            items[1].detail,
            I18N.t_in(Locale::EnUs, "settings-blivechat")
        );
    }

    #[test]
    fn commands_translate_notes_and_details() {
        let skin = skin();
        let wait = commands(&skin, Names::default(), "wa", Locale::EnUs);
        assert_eq!(wait[0].label, "wait");
        assert_eq!(wait[0].note, "[ms]");
        assert_eq!(wait[0].detail, I18N.t_in(Locale::EnUs, "cheat-wait"));

        let about: Vec<_> = commands(&skin, Names::default(), "", Locale::ZhCn)
            .into_iter()
            .map(|i| (i.label, i.detail))
            .collect();
        assert!(about.contains(&("se".into(), "播放音效".into())));
        assert!(about.contains(&("screenshake".into(), "震动整个对话框".into())));

        let rows = commands(&skin, Names::default(), "wait 800", Locale::ZhCn);
        assert_eq!(
            (rows[0].label.as_str(), rows[0].detail.as_str()),
            ("800", "停顿 800 毫秒后继续")
        );
        let rows = commands(&skin, Names::default(), "se laugh 0.5", Locale::ZhCn);
        assert_eq!(
            (rows[0].label.as_str(), rows[0].detail.as_str()),
            ("0.5", "以 0.5 的音量播放音效")
        );
        let page = commands(&skin, Names::default(), "翻", Locale::ZhCn);
        assert!(page.iter().any(|i| i.label == "page"));

        let se = commands(&skin, Names::default(), "se", Locale::EnUs);
        assert_eq!(se[0].insert, Insert::Text("/se ".into()));
        assert_eq!(se[0].note, "<name> [volume]");

        let speed_rows = commands(&skin, Names::default(), "speed 40ms", Locale::ZhCn);
        assert_eq!(speed_rows[0].detail, "每字 40 毫秒");
        assert_eq!(
            wait[0].insert,
            Insert::Inline(Inline::Marker(Marker::Wait { ms: 500 }))
        );
        let wave = commands(&skin, Names::default(), "wave", Locale::EnUs);
        let wave_item = wave.iter().find(|i| i.label == "wave").unwrap();
        assert_eq!(
            wave_item.insert,
            Insert::Tool(Tool::Effect(Continuous::new(ContinuousKind::Wave)))
        );
    }

    #[test]
    fn the_choice_wraps_and_view_tracks_window() {
        let skin = skin();
        let mut c = Completer {
            open: Some(Completion {
                token: at("/").unwrap(),
                items: commands(&skin, Names::default(), "", Locale::EnUs).into(),
                selected: 0,
                first: 0,
                chosen: false,
            }),
            ..Default::default()
        };
        let open = c.open.as_mut().unwrap();
        assert!(open.items.len() > MAX_ITEMS);
        open.move_by(MAX_ITEMS as i32);
        assert_eq!((open.selected, open.first), (MAX_ITEMS, 1));
        open.move_by(-2);
        assert_eq!(open.first, 1);
        open.move_by(-(open.selected as i32 + 1));
        let n = open.items.len();
        assert_eq!((open.selected, open.first), (n - 1, n - MAX_ITEMS));
        let view = c.view().unwrap();
        assert_eq!(view.items.len(), n);
        assert_eq!(view.items.last(), c.open.as_ref().unwrap().items.last());
    }

    #[test]
    fn phrases_match_prefixes_and_enter_waits_for_selection() {
        use nanatype_settings::QuickPhrase;
        let list = vec![
            QuickPhrase {
                label: "打招呼".into(),
                markup: "大家好\n我是{{speaker}}".into(),
                send: false,
                hotkey: None,
            },
            QuickPhrase {
                label: String::new(),
                markup: "欢迎光临".into(),
                send: true,
                hotkey: None,
            },
            QuickPhrase {
                label: "   ".into(),
                markup: String::new(),
                send: false,
                hotkey: None,
            },
        ];
        let items = phrases(&list, "", Locale::ZhCn);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].label, "打招呼");
        assert_eq!(items[0].detail, "大家好 我是{{speaker}}");
        assert_eq!(items[0].insert, Insert::Phrase(0));
        assert_eq!(items[1].label, "欢迎光临");
        assert_eq!(items[1].detail, I18N.t_in(Locale::ZhCn, "tb-phrases"));
        assert_eq!(items[1].insert, Insert::Phrase(1));

        let (tok, matched) =
            phrase_matches(&list, "今天 欢", "今天 欢".len(), Locale::ZhCn).unwrap();
        assert_eq!(tok.trigger, Trigger::Phrase);
        assert_eq!(tok.range, 7..10);
        assert_eq!(matched.len(), 1);
        assert_eq!(matched[0].insert, Insert::Phrase(1));

        let mut view = CompletionView {
            trigger: Trigger::Phrase,
            start: tok.range.start,
            first: 0,
            items: matched.into(),
            selected: 0,
            chosen: false,
        };
        assert!(!view.enter_accepts());
        view.chosen = true;
        assert!(view.enter_accepts());
    }
}
